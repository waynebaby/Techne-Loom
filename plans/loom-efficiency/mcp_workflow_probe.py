"""Disposable end-to-end MCP run/resume probe for one AO or SO workflow."""
from __future__ import annotations

import argparse
import json
from pathlib import Path
import os
import subprocess
import sys
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
sys.path.insert(0, str(ROOT / "plans" / "rust-runtime"))

from LoomMcpSession import McpSession  # noqa: E402
from compare_workflows import make_transition, make_workflow  # noqa: E402

CONTRACT = ROOT / "plans" / "rust-runtime" / "fixtures" / "workflow_context_contract.json"


def semantic(response: Any) -> dict[str, Any]:
    if response.error or response.result is None or response.result.get("isError") is True:
        raise ValueError(f"MCP workflow tool failed: {response.error or response.result}")
    structured = response.result.get("structuredContent")
    if isinstance(structured, dict):
        return structured
    content = response.result.get("content", [])
    texts = [item.get("text") for item in content if isinstance(item, dict) and item.get("type") == "text"]
    if len(texts) != 1 or not isinstance(texts[0], str):
        raise ValueError("MCP tool did not return one JSON text result")
    value = json.loads(texts[0])
    if not isinstance(value, dict):
        raise ValueError("MCP tool JSON result is not an object")
    return value


def pending(state: dict[str, Any]) -> tuple[str, str]:
    found = []
    for group in state.get("activeWaitGroups", []):
        if group.get("completed") or group.get("timedOut"):
            continue
        for entry in group.get("entries", []):
            if entry.get("completed") or entry.get("timedOut"):
                continue
            transition = entry.get("transitionId") or group.get("transitionId")
            wait = entry.get("waitId")
            if transition and wait:
                found.append((transition, wait))
    if len(found) != 1:
        raise ValueError(f"disposable probe expected one pending wait, found {len(found)}")
    return found[0]


def wait_ids(value: Any) -> list[str]:
    found: list[str] = []
    if isinstance(value, dict):
        if isinstance(value.get("waitId"), str):
            found.append(value["waitId"])
        for child in value.values():
            found.extend(wait_ids(child))
    elif isinstance(value, list):
        for child in value:
            found.extend(wait_ids(child))
    return found


def call(session: McpSession, prefix: str, operation_id: str, name: str,
         arguments: dict[str, Any]) -> tuple[dict[str, Any], dict[str, Any]]:
    response = session.call_tool(f"{prefix}_{name}", {"operation_id": operation_id, **arguments})
    return semantic(response), {"request_id": response.request_id, "latency_ms": response.latency_ms,
                                "result_bytes": session.measurements[-1]["result_bytes"]}


def run_probe(apphost: Path, module: str, artifacts: Path) -> dict[str, Any]:
    prefix = "so" if module == "skill" else "ao"
    case = f"MCP-{module.upper()}-DISPOSABLE"
    folder = artifacts / module
    folder.mkdir(parents=True)
    (folder / CONTRACT.name).write_bytes(CONTRACT.read_bytes())
    calls: list[dict[str, Any]] = []
    sessions: list[dict[str, Any]] = []
    with McpSession.start(apphost, module, cwd=folder) as session:
        init = session.initialize()
        tools = session.discover()
        sessions.append({"phase": "run", "process_start_ms": session.startup_ms,
                         "initialize_ms": session.measurements[0]["latency_ms"],
                         "discovery_ms": session.measurements[1]["latency_ms"]})
        server = init.get("serverInfo", {})
        version_probe = subprocess.run([str(apphost), "--version"], env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"}, capture_output=True, text=True,
                                       timeout=15, check=True)
        implementation = json.loads(version_probe.stdout).get("implementation")
        runtime = implementation if implementation in ("rust", "dotnet") else None
        if runtime is None:
            raise ValueError("apphost --version did not identify the runtime implementation")
        version = server.get("version")
        if not isinstance(version, str) or not version:
            raise ValueError(f"MCP initialize omitted server version: {server}")
        if json.loads(version_probe.stdout).get("version") != version:
            raise ValueError("MCP initialize and apphost version probes disagree")
        transitions = [make_transition(runtime, "only", "result.output.value")]
        workflow = make_workflow(runtime, module, case, "firstPass", transitions,
                                 version=version, contract_root=folder)
        workflow_file = folder / "workflow.json"
        workflow_file.write_text(json.dumps(workflow, indent=2) + "\n", encoding="utf-8")
        expected_tools = {f"{prefix}_run_workflow", f"{prefix}_get_workflow_status",
                          f"{prefix}_inspect_workflow_fragment", f"{prefix}_resume_workflow"}
        discovered = {item.get("name") for item in tools}
        if not expected_tools.issubset(discovered):
            raise ValueError(f"MCP tool discovery missing required workflow tools: {expected_tools - discovered}")
        run_result, measurement = call(session, prefix, f"probe-{module}-run", "run_workflow",
                                       {"workflow_file": str(workflow_file)})
        if run_result.get("status") not in ("blocked", "waiting"):
            raise ValueError(f"MCP run tool did not report a wait: {run_result}")
        calls.append({"operation": "run", **measurement, "semantic_status": run_result.get("status")})
        state = json.loads(workflow_file.read_text(encoding="utf-8"))
        if state.get("status") != "waitingExternal":
            raise ValueError(f"MCP run did not persist a wait: {state.get('status')}")
        transition_id, wait_id = pending(state)
        status, measurement = call(session, prefix, f"probe-{module}-status-before", "get_workflow_status",
                                   {"workflow_file": str(workflow_file)})
        calls.append({"operation": "status_before", **measurement, "semantic_status": status.get("status")})
        fragment = session.inspect_workflow_fragment(prefix, workflow_file, f"probe-{module}-wait-fragment", "/activeWaitGroups")
        calls.append({"operation": "inspect_wait_group", **session.measurements[-1]})
        if wait_id not in wait_ids(fragment):
            raise ValueError("bounded MCP fragment did not return the authoritative active wait id")
        if session.process.poll() is not None:
            raise ValueError("MCP process exited before run-to-resume handoff")
        # The session ends here; the resume uses a fresh MCP process and re-reads the same disk copy.
    with McpSession.start(apphost, module, cwd=folder) as resumed_session:
        resumed_session.initialize()
        resumed_session.discover()
        sessions.append({"phase": "resume", "process_start_ms": resumed_session.startup_ms,
                         "initialize_ms": resumed_session.measurements[0]["latency_ms"],
                         "discovery_ms": resumed_session.measurements[1]["latency_ms"]})
        current = json.loads(workflow_file.read_text(encoding="utf-8"))
        current_transition, current_wait = pending(current)
        if (current_transition, current_wait) != (transition_id, wait_id):
            raise ValueError("reconnected MCP host observed a different pending wait")
        status, measurement = call(resumed_session, prefix, f"probe-{module}-status-reconnected", "get_workflow_status",
                                  {"workflow_file": str(workflow_file)})
        if status.get("status") not in ("blocked", "waiting", "waitingExternal"):
            raise ValueError(f"reconnected status did not preserve wait: {status}")
        calls.append({"operation": "status_reconnected", **measurement, "semantic_status": status.get("status")})
        fragment = resumed_session.inspect_workflow_fragment(prefix, workflow_file,
                                                             f"probe-{module}-wait-reconnected", "/activeWaitGroups")
        if current_wait not in wait_ids(fragment):
            raise ValueError("reconnected MCP fragment no longer exposes the authoritative wait id")
        calls.append({"operation": "inspect_wait_reconnected", **resumed_session.measurements[-1]})
        transition = current["nodes"][current_transition]
        required = transition["command"]["parameters"].get("requiredInputs", [])
        output_path = transition.get("outputPath")
        fields = json.loads((folder / CONTRACT.name).read_text(encoding="utf-8"))["context_fields"]["fields"]
        declared = next((field for field in fields if field.get("path") == output_path), None)
        if required != ["value"] or output_path != "result.output.value" or declared is None \
                or declared.get("type") != "string" or declared.get("owner") == "runtime":
            raise ValueError("disposable payload does not match current required inputs and context catalog")
        envelope = {"transition_id": current_transition, "wait_id": current_wait,
                    "payload": {"value": "mcp-disposable-success"}}
        result_file = folder / "result.json"
        result_file.write_text(json.dumps(envelope), encoding="utf-8")
        resumed, measurement = call(resumed_session, prefix, f"probe-{module}-resume", "resume_workflow",
                                    {"workflow_file": str(workflow_file), "result_file": str(result_file)})
        if resumed.get("status") not in ("completed", "succeeded"):
            raise ValueError(f"MCP resume tool did not report terminal success: {resumed}")
        calls.append({"operation": "resume", **measurement, "semantic_status": resumed.get("status")})
        if resumed_session.process.poll() is not None:
            raise ValueError("reconnected MCP process exited before result verification")
    final = json.loads(workflow_file.read_text(encoding="utf-8"))
    if final.get("status") != "succeeded" or final.get("context", {}).get("result", {}).get("output", {}).get("value") != "mcp-disposable-success":
        raise ValueError("MCP resume did not persist expected terminal result")
    with McpSession.start(apphost, module, cwd=folder) as verify_session:
        verify_session.initialize()
        verify_session.discover()
        sessions.append({"phase": "final_verification", "process_start_ms": verify_session.startup_ms,
                         "initialize_ms": verify_session.measurements[0]["latency_ms"],
                         "discovery_ms": verify_session.measurements[1]["latency_ms"]})
        final_status, measurement = call(verify_session, prefix, f"probe-{module}-status-final", "get_workflow_status",
                                         {"workflow_file": str(workflow_file)})
        calls.append({"operation": "status_final_reconnected", **measurement,
                      "semantic_status": final_status.get("status")})
        if final_status.get("status") not in ("completed", "succeeded"):
            raise ValueError(f"MCP final status tool disagrees with disk state: {final_status}")
    return {"module": module, "apphost": str(apphost), "version": version, "tool_count": len(tools),
            "workflow_file": str(workflow_file), "result_file": str(result_file),
            "transition_id": transition_id, "wait_id": wait_id, "final_status": final["status"],
            "final_value": final["context"]["result"]["output"]["value"], "calls": calls, "sessions": sessions,
            "reconnected_before_resume": True, "reconnected_after_completion": True,
            "workflow_copy_disposable": True}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--apphost", type=Path, required=True)
    parser.add_argument("--module", choices=("skill", "agent", "both"), default="both")
    parser.add_argument("--artifacts", type=Path, required=True)
    args = parser.parse_args()
    apphost = args.apphost.resolve(strict=True)
    artifacts = args.artifacts.resolve()
    artifacts.mkdir(parents=True, exist_ok=False)
    modules = ("skill", "agent") if args.module == "both" else (args.module,)
    report = {module: run_probe(apphost, module, artifacts) for module in modules}
    (artifacts / "report.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(report, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
