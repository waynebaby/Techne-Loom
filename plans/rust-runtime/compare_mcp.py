"""Replay X04/X05 against two executables. Fail on drift of the common MCP surface."""
import argparse
import json
import os
import subprocess
import tempfile
from pathlib import Path

from cli_output import verify_pending_waits


def protocol(app, module, prefix):
    """Run the same bad calls twice in fresh processes and require a usable session afterward."""
    messages = [
        ("tools/list", {}),
        ("initialize", {"protocolVersion": "2025-06-18", "capabilities": {},
                        "clientInfo": {"name": "conformance", "version": "1"}}),
        ("notifications/initialized", {}),
        ("tools/call", {"name": prefix + "_unknown", "arguments": {}}),
        ("tools/call", {"name": prefix + "_run_workflow",
                        "arguments": {"workflow_file": '{"untrusted":true}', "operation_id": "invalid"}}),
        ("invalid", {}),
        ("tools/list", {}),
    ]
    payload = "".join(json.dumps({"jsonrpc": "2.0", "method": method, "params": params,
                                  **({} if index == 2 else {"id": index})}) + "\n"
                      for index, (method, params) in enumerate(messages))
    runs = []
    with tempfile.TemporaryDirectory() as root:
        for _ in range(2):
            process = subprocess.run([app.resolve(), module, "mcp", "stdio"], cwd=root,
                                     input=payload, text=True, capture_output=True, check=True, timeout=30)
            if process.stderr or list(Path(root).iterdir()):
                raise ValueError(f"{module} MCP invalid call caused unexpected side effects")
            frames = [json.loads(line) for line in process.stdout.splitlines()]
            if [frame["id"] for frame in frames] != [0, 1, 3, 4, 5, 6] or any(
                    frame["jsonrpc"] != "2.0" for frame in frames):
                raise ValueError("unexpected frame sequence")
            if [frames[i]["error"]["code"] for i in (0, 2, 4)] != [-32002, -32602, -32601]:
                raise ValueError("unexpected MCP error codes")
            if frames[3]["result"]["isError"] is not True or not frames[5]["result"]["tools"]:
                raise ValueError("invalid payload accepted or session unusable")
            frames[1]["result"] = {k: frames[1]["result"][k] for k in ("capabilities", "protocolVersion")}
            frames[5]["result"] = sorted(t["name"] for t in frames[5]["result"]["tools"])
            runs.append(frames)
    if runs[0] != runs[1]:
        raise ValueError(f"{module} MCP restarted with different behavior")
    return runs[0]


def capture(app, case):
    folder = Path(__file__).parent / "cases" / case
    operation, = json.loads((folder / "case.json").read_text())["execution"]["operations"]
    process = subprocess.run([app, *operation["argv"][1:]], env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"}, timeout=30, check=True,
                             input=(folder / operation["stdin_file"]).read_bytes(), capture_output=True)
    if process.stderr:
        raise ValueError(process.stderr.decode())
    hello, listing = map(json.loads, process.stdout.splitlines())
    if (hello["id"], listing["id"], hello["jsonrpc"], listing["jsonrpc"]) != (1, 2, "2.0", "2.0"):
        raise ValueError("invalid MCP response framing")
    server = hello["result"].pop("serverInfo")
    identity = "so" if case == "X04" else "ao"
    if not server["version"] or server["name"] != f"loom-{identity}-{server['version']}":
        raise ValueError(f"invalid server identity {server}")
    tools = listing["result"]["tools"]
    definitions = {tool["name"]: {key: tool[key] for key in ("description", "inputSchema")}
                   for tool in tools}
    if len(tools) != len(definitions) or len(tools) != 8:
        raise ValueError("expected eight distinct tools")
    return hello, definitions, server


def compare(case, dotnet, rust):
    a, expected, source = capture(dotnet, case)
    b, actual, target = capture(rust, case)
    if a != b or expected.keys() != actual.keys():
        raise ValueError(f"{case} initialize or tool names differ")
    mismatches = {name: {"dotnet": expected[name], "rust": actual[name]}
                  for name in expected if expected[name] != actual[name]}
    if mismatches:
        raise ValueError(f"{case} common tool definitions differ: {mismatches}")
    return {"dotnet": source, "rust": target, "tool_names": sorted(expected),
            "common_tool_definitions": "exact"}



def successful_workflow_pair(dotnet, rust, module):
    """Compare MCP run and result-file resume on one paired workflow shape."""
    # Local import keeps the workflow comparator and MCP comparator decoupled at import time.
    from compare_workflows import make_transition, make_workflow

    version_by_app = {}
    for app in (dotnet, rust):
        initialize = {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": {"name": "mcp-pair-compare", "version": "1"}}}
        process = subprocess.run([str(app.resolve()), module, "mcp", "stdio"],
                                 input=json.dumps(initialize) + "\n", capture_output=True,
                                 text=True, check=True, timeout=15)
        if process.stderr:
            raise ValueError(f"{module} MCP version probe wrote stderr: {process.stderr}")
        version_by_app[app] = json.loads(process.stdout.splitlines()[0])["result"]["serverInfo"]["version"]

    def tool_call(app, folder, workflow_file, operation_id, tool_name, extra=None):
        arguments = {"operation_id": operation_id, "workflow_file": str(workflow_file)}
        if extra:
            arguments.update(extra)
        frames = [
            {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
                "protocolVersion": "2025-06-18", "capabilities": {},
                "clientInfo": {"name": "mcp-pair-compare", "version": "1"}}},
            {"jsonrpc": "2.0", "method": "notifications/initialized"},
            {"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {
                "name": tool_name, "arguments": arguments}},
        ]
        process = subprocess.run([str(app.resolve()), module, "mcp", "stdio"], cwd=folder,
                                 input="".join(json.dumps(frame) + "\n" for frame in frames),
                                 capture_output=True, text=True, check=True, timeout=45)
        if process.stderr:
            raise ValueError(f"{module} MCP wrote stderr: {process.stderr}")
        response = json.loads(process.stdout.splitlines()[-1])
        if response.get("id") != 2 or "error" in response:
            raise ValueError(f"{module} MCP request failed: {response}")
        result = response["result"]
        if result.get("isError"):
            raise ValueError(f"{module} MCP tool failed on {app}: {result}")
        text_content = [item["text"] for item in result.get("content", [])
                        if item.get("type") == "text"]
        if len(text_content) != 1:
            raise ValueError(f"{module} MCP result did not return one JSON text block: {result}")
        semantic = json.loads(text_content[0])
        return {"semantic": semantic,
                "structured_content_present": "structuredContent" in result,
                "structured_content": result.get("structuredContent")}

    outputs = {}
    with tempfile.TemporaryDirectory(prefix=f"mcp-pair-{module}-") as temporary:
        root = Path(temporary)
        contract_source = Path(__file__).parent / "fixtures" / "workflow_context_contract.json"
        prefix = "ao" if module == "agent" else "so"
        for runtime, app in (("dotnet", dotnet), ("rust", rust)):
            folder = root / runtime
            folder.mkdir()
            (folder / contract_source.name).write_bytes(contract_source.read_bytes())
            transitions = [make_transition(runtime, "go", "result.output.value", step_kind="waitResume")]
            workflow = make_workflow(runtime, module, "MCP", "firstPass", transitions,
                                     version=version_by_app[app], contract_root=folder)
            workflow_file = folder / "workflow.json"
            workflow_file.write_text(json.dumps(workflow), encoding="utf-8")
            results = [tool_call(app, folder, workflow_file, "mcp-run", f"{prefix}_run_workflow")]
            persisted = json.loads(workflow_file.read_text(encoding="utf-8"))
            verify_pending_waits(results[-1]["semantic"], persisted)
            if isinstance(results[-1]["structured_content"], dict):
                verify_pending_waits(results[-1]["structured_content"], persisted)
            for ordinal in (1,):
                persisted = json.loads(workflow_file.read_text(encoding="utf-8"))
                pending_pair = next(((group, entry) for group in persisted.get("activeWaitGroups", [])
                                     for entry in group.get("entries", [])
                                     if not group.get("completed") and not entry.get("completed")), None)
                if pending_pair is None:
                    raise ValueError(f"{module}/{runtime} MCP run/resume lost a pending result")
                pending_group, pending = pending_pair
                transition_id = pending.get("transitionId") or pending_group.get("transitionId")
                if not transition_id:
                    raise ValueError(f"{module}/{runtime} pending entry has no transition id: {pending_pair}")
                envelope = folder / f"result-{ordinal}.json"
                envelope.write_text(json.dumps({
                    "transition_id": transition_id,
                    "wait_id": pending["waitId"],
                    "correlation_key": None,
                    "result_id": f"mcp-result-{ordinal}",
                    "payload": {"value": f"paired-{ordinal}"},
                }), encoding="utf-8")
                results.append(tool_call(app, folder, workflow_file, f"mcp-resume-{ordinal}",
                                         f"{prefix}_resume_workflow", {"result_file": str(envelope)}))
                persisted = json.loads(workflow_file.read_text(encoding="utf-8"))
                verify_pending_waits(results[-1]["semantic"], persisted)
                if isinstance(results[-1]["structured_content"], dict):
                    verify_pending_waits(results[-1]["structured_content"], persisted)
            if json.loads(workflow_file.read_text(encoding="utf-8"))["status"] != "succeeded":
                raise ValueError(f"{module}/{runtime} paired MCP workflow did not complete")
            outputs[runtime] = results
        def normalize(value):
            if isinstance(value, dict):
                return {key: normalize(item) for key, item in value.items()}
            if isinstance(value, list):
                return [normalize(item) for item in value]
            if isinstance(value, str):
                return value.replace(str(root / "dotnet"), "$WORKFLOW").replace(str(root / "rust"), "$WORKFLOW")
            return value
        left, right = normalize(outputs["dotnet"]), normalize(outputs["rust"])
        if left != right:
            raise ValueError(f"{module} MCP successful run/resume DTO drift: .NET={left} Rust={right}")
        return {"matched_calls": ["run", "resume"],
                "structured_content_presence": [item["structured_content_present"] for item in left],
                "final_status": left[-1]["semantic"].get("status")}

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("dotnet", "rust", "report"):
        parser.add_argument("--" + arg, required=True, type=Path)
    args = parser.parse_args()
    report = {case: compare(case, args.dotnet, args.rust) for case in ("X04", "X05")}
    if any(item["common_tool_definitions"] != "exact" for item in report.values()):
        raise SystemExit("MCP common tool definitions differ across hosts")
    report["X02"] = {}
    for module, prefix in (("agent", "ao"), ("skill", "so")):
        baseline = protocol(args.dotnet, module, prefix)
        candidate = protocol(args.rust, module, prefix)
        if baseline != candidate:
            raise ValueError(f"{module} MCP frames differ: {baseline} / {candidate}")
        report["X02"][module] = {"matched_frames": baseline, "processes_per_host": 2}
    report["successful_execution"] = {
        module: successful_workflow_pair(args.dotnet, args.rust, module)
        for module in ("agent", "skill")
    }
    args.report.parent.mkdir(exist_ok=True, parents=True)
    args.report.write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report))
