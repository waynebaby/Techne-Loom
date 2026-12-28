"""Replay X04/X05 against two executables. Fail on drift of the common MCP surface."""
import argparse
import json
import subprocess
import tempfile
from pathlib import Path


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
    process = subprocess.run([app, *operation["argv"][1:]], timeout=30, check=True,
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
    schemas = {tool["name"]: tool["inputSchema"] for tool in tools}
    if len(tools) != len(schemas) or len(tools) != 8:
        raise ValueError("expected eight distinct tools")
    return hello, schemas, server


def compare(case, dotnet, rust):
    a, expected, source = capture(dotnet, case)
    b, actual, target = capture(rust, case)
    if a != b or expected.keys() != actual.keys():
        raise ValueError(f"{case} initialize or tool names differ")
    differences = {}
    for name, schema in expected.items():
        candidate = actual[name]
        if any(schema[k] != candidate[k] for k in ("additionalProperties", "type")):
            raise ValueError(f"{name} invalid schema")
        common = schema["properties"]
        for key, spec in candidate["properties"].items():
            if any(spec.get(k) != common[key].get(k) for k in ("type", "minimum")):
                raise ValueError(f"{name}.{key} parameter constraints differ")
        missing = sorted(common.keys() - candidate["properties"].keys())
        required = sorted(set(candidate["required"]) - set(schema["required"]))
        if set(schema["required"]) - set(candidate["required"]):
            raise ValueError(f"{name} dropped a required argument")
        if missing or required:
            differences[name] = {"missing_options": missing, "additional_required": required}
    return {"dotnet": source, "rust": target, "tool_names": sorted(expected),
            "parameter_differences": differences}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("dotnet", "rust", "report"):
        parser.add_argument("--" + arg, required=True, type=Path)
    args = parser.parse_args()
    report = {case: compare(case, args.dotnet, args.rust) for case in ("X04", "X05")}
    if any(item["parameter_differences"] for item in report.values()):
        raise SystemExit("MCP parameter inventory differs across hosts")
    report["X02"] = {}
    for module, prefix in (("agent", "ao"), ("skill", "so")):
        baseline = protocol(args.dotnet, module, prefix)
        candidate = protocol(args.rust, module, prefix)
        if baseline != candidate:
            raise ValueError(f"{module} MCP frames differ: {baseline} / {candidate}")
        report["X02"][module] = {"matched_frames": baseline, "processes_per_host": 2}
    args.report.parent.mkdir(exist_ok=True, parents=True)
    args.report.write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report))
