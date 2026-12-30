#!/usr/bin/env python3
"""Smoke-test native MCP stdio framing using a built Loom apphost path."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

import runtime_smoke


def request(binary: Path, module: str, expected_tools: list[str], version: str) -> None:
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        missing_workflow = str(root / "missing-workflow.json")
        context_file = root / "context.json"
        context_file.write_text(json.dumps({"mcp_input": "context-loaded"}), encoding="utf-8")
        audit_output = root / "compile-artifacts"
        workflow_file = runtime_smoke.build_workflow(
            binary, module, root, version, "return (true) == true", "return (true) == true"
        )
        contract_file = root / "contract.json"
        contract_file.write_text(json.dumps({
            "context_fields": {
                "schemaVersion": "loom.context-fields.v1",
                "fields": [{
                    "path": "mcp_input",
                    "type": "string",
                    "nullable": True,
                    "owner": "caller",
                    "description": "Context supplied by the MCP smoke test.",
                }, {
                    "path": "answer", "type": "object", "owner": "runtime", "nullable": False,
                    "description": "Output of the go transition.",
                }, {
                    "path": "answer.ok", "type": "boolean", "owner": "runtime", "nullable": False,
                    "description": "Result admitted below the declared output.",
                }],
            },
        }), encoding="utf-8")
        workflow = json.loads(workflow_file.read_text(encoding="utf-8"))
        workflow["contractBinding"] = {"path": "contract.json", "assetRootPath": str(root)}
        workflow_file.write_text(json.dumps(workflow), encoding="utf-8")
        invalid_workflow = root / "invalid-workflow.json"
        invalid_definition = dict(workflow)
        invalid_definition["runtimeBinding"] = "wrong-runtime"
        invalid_workflow.write_text(json.dumps(invalid_definition), encoding="utf-8")
        failed_audit_output = root / "failed-compile-artifacts"
        frames = [
            {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "rust-mcp-smoke", "version": "1"}}},
            {"jsonrpc": "2.0", "method": "notifications/initialized"},
            {"jsonrpc": "2.0", "id": 2, "method": "tools/list"},
            # A malformed frame must not be dispatched and must not terminate the session.
            None,
            {"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": expected_tools[0], "arguments": {"operation_id": "smoke-1", "workflow_file": missing_workflow}}},
            {"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": expected_tools[1], "arguments": {"operation_id": "smoke-run-1", "workflow_file": str(workflow_file), "context_file": str(context_file)}}},
            {"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": expected_tools[0], "arguments": {"operation_id": "smoke-compile-1", "workflow_file": str(workflow_file), "audit_output": str(audit_output)}}},
            {"jsonrpc": "2.0", "id": 6, "method": "tools/call", "params": {"name": expected_tools[0], "arguments": {"operation_id": "smoke-compile-1", "workflow_file": str(workflow_file), "audit_output": str(audit_output)}}},
        ]
        prefix = "ao" if module == "agent" else "so"
        def tool(number, suffix, **options):
            args = {"operation_id": f"request-{number}", "workflow_file": str(workflow_file), **options}
            return {"jsonrpc": "2.0", "id": number, "method": "tools/call",
                    "params": {"name": f"{prefix}_{suffix}", "arguments": args}}

        frames.extend([
            tool(7, "inspect_workflow_fragment", json_pointer="/status"),
            tool(8, "inspect_workflow_events", max_events=1),
            tool(9, "list_workflow_artifacts"),
            tool(10, "unknown"),
            tool(11, "inspect_workflow_fragment", max_depth=0),
            tool(12, "run_workflow", workflow_file='{"untrusted":true}'),
            tool(13, "run_workflow", context_file='{"untrusted":true}'),
            tool(14, "compile_workflow", audit_output='{"untrusted":true}'),
            tool(15, "compile_workflow", workflow_file=str(invalid_workflow), audit_output=str(failed_audit_output)),
            tool(16, "resume_workflow"),
            tool(17, "resume_workflow", result_file=str(context_file), ask_id="receipt-smoke"),
            tool(18, "resume_workflow", result_file=str(context_file), wait_timeout_seconds=0),
            tool(19, "resume_workflow", wait_for_ask=True),
            tool(20, "resume_workflow", ask_id="receipt-smoke", wait_for_ask="true"),
            tool(21, "resume_workflow", ask_id="missing-receipt", wait_for_ask=False),
            tool(22, "resume_workflow", offline_submission_file=" "),
            tool(23, "resume_workflow", offline_submission_file=str(context_file), ask_id="id"),
            tool(24, "resume_workflow", offline_submission_file=str(context_file)),
        ])
        input_lines = [json.dumps(frame, separators=(",", ":")) if frame is not None else '{"jsonrpc":'
                       for frame in frames]
        completed = subprocess.run(
            [str(binary), module, "mcp", "stdio"],
            input="\n".join(input_lines) + "\n",
            text=True,
            capture_output=True,
            check=False,
            timeout=15,
        )
        if completed.returncode != 0:
            raise AssertionError(f"{module} MCP exited {completed.returncode}: {completed.stderr}")
        if completed.stderr:
            raise AssertionError(f"Unexpected {module} MCP stderr: {completed.stderr}")
        responses = [json.loads(line) for line in completed.stdout.splitlines()]
        if len(responses) != 25:
            raise AssertionError(f"Expected twenty-five response frames, received {len(responses)}")
        def value(response):
            return json.loads(response["result"]["content"][0]["text"])

        if value(responses[7]) != "waitingExternal" or len(value(responses[8])["events"]) != 1:
            raise AssertionError("Unexpected workflow fragment or history")
        if value(responses[9])["events_pointer"] != "/history":
            raise AssertionError("Missing history artifact")
        if not responses[6]["result"].get("isError"):
            raise AssertionError("compile feedback collision unexpectedly overwrote its existing artifact")
        if responses[10].get("error", {}).get("code") != -32602:
            raise AssertionError("unknown MCP tool did not return invalid params")
        if not all(r["result"].get("isError") for r in responses[11:15]):
            raise AssertionError("Unsupported tool or invalid arguments accepted")
        failed_compile = value(responses[15])
        failed_feedback_file = failed_compile.get("artifact_manifest", {}).get("compile_feedback_file")
        if failed_compile.get("status") != "failed" or not failed_feedback_file or not Path(failed_feedback_file).is_file():
            raise AssertionError(f"failed compile did not return structured feedback: {failed_compile}")
        if not failed_compile.get("compile_feedback", {}).get("diagnostics"):
            raise AssertionError("failed compile feedback omitted diagnostics")
        if not all(response["result"].get("isError") for response in responses[16:]):
            raise AssertionError("invalid AskUser resume inputs were accepted")
        persisted_workflow = json.loads(workflow_file.read_text(encoding="utf-8"))
        if persisted_workflow["status"] != "waitingExternal":
            raise AssertionError("invalid AskUser resume changed the workflow status")
        if persisted_workflow["context"].get("mcp_input") != "context-loaded":
            raise AssertionError("run_workflow did not apply context_file")
        pending = persisted_workflow["activeWaitGroups"][0]["entries"][0]
        result_file = root / "mcp-resume-envelope.json"
        result_file.write_text(json.dumps({
            "transition_id": pending["transitionId"],
            "wait_id": pending["waitId"],
            "correlation_key": None,
            "result_id": "mcp-smoke-resume-1",
            "payload": {"ok": True},
        }), encoding="utf-8")
        resume = {"jsonrpc": "2.0", "id": 25, "method": "tools/call", "params": {
            "name": ("ao" if module == "agent" else "so") + "_resume_workflow",
            "arguments": {"operation_id": "mcp-resume-1", "workflow_file": str(workflow_file),
                          "result_file": str(result_file)}}}
        handshake = [
            {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "resume-smoke", "version": "1"}}},
            {"jsonrpc": "2.0", "method": "notifications/initialized"},
            resume,
        ]
        resume_input = "\n".join(json.dumps(frame, separators=(",", ":")) for frame in handshake) + "\n"
        resumed = subprocess.run([str(binary), module, "mcp", "stdio"], input=resume_input,
                                 text=True, capture_output=True, check=True, timeout=15)
        if resumed.stderr:
            raise AssertionError(f"Unexpected {module} resume stderr: {resumed.stderr}")
        resume_response = json.loads(resumed.stdout.splitlines()[-1])
        resumed_result = json.loads(resume_response["result"]["content"][0]["text"])
        if resumed_result.get("status") != "completed" or resumed_result.get("operation_id") != "mcp-resume-1":
            raise AssertionError(f"MCP resume did not return the completed execution projection: {resumed_result}")
        if json.loads(workflow_file.read_text(encoding="utf-8"))["status"] != "succeeded":
            raise AssertionError("Successful MCP resume did not persist workflow completion")
        compile_result = value(responses[5])
        feedback_file = compile_result.get("artifact_manifest", {}).get("compile_feedback_file")
        if compile_result.get("status") != "completed" or not feedback_file or not Path(feedback_file).is_file():
            raise AssertionError(f"compile_workflow did not write audit feedback: {compile_result}")
        feedback = json.loads(Path(feedback_file).read_text(encoding="utf-8"))
        product = "agent-orchestrator" if module == "agent" else "skill-orchestrator"
        if feedback.get("product") != product or feedback.get("runtime") != ("rust-ao" if module == "agent" else "rust-so"):
            raise AssertionError(f"Unexpected compile feedback identity: {feedback}")
        persisted = workflow_file.read_bytes()
        replay = subprocess.run([str(binary), module, "mcp", "stdio"], text=True, capture_output=True,
                                check=True, timeout=15, input="\n".join([*input_lines[:2], input_lines[5]]) + "\n")
        if replay.stderr or json.loads(replay.stdout.splitlines()[-1]) != responses[4] or workflow_file.read_bytes() != persisted:
            raise AssertionError("MCP operation replay changed state or response")
        initialize = responses[0]
        if initialize.get("id") != 1 or initialize["result"]["protocolVersion"] != "2025-06-18":
            raise AssertionError(f"Unexpected initialize response: {initialize}")
        product = "ao" if module == "agent" else "so"
        if initialize["result"]["serverInfo"]["name"] != f"loom-{product}-{version}":
            raise AssertionError(f"Unexpected server identity: {initialize}")
        listed = responses[1]
        tools = listed["result"]["tools"]
        names = [tool["name"] for tool in tools]
        expected_names = [f"{product}_{suffix}" for suffix in ("capture_guide", "inspect_workflow_fragment", "inspect_workflow_events", "list_workflow_artifacts", "run_workflow", "resume_workflow", "get_workflow_status", "compile_workflow")]
        if names != expected_names:
            raise AssertionError(f"Unexpected native workflow tools: {names}")
        parse_error = responses[2]
        if parse_error.get("error", {}).get("code") != -32700:
            raise AssertionError(f"Malformed frame was not rejected: {parse_error}")
        failed_call = responses[3]
        if failed_call.get("id") != 3 or failed_call.get("result", {}).get("isError") is not True:
            raise AssertionError(f"Invalid path was not rejected as a tool error: {failed_call}")
        successful_call = responses[4]
        if successful_call.get("id") != 4:
            raise AssertionError(f"Successful run response is missing: {successful_call}")
        result_text = successful_call.get("result", {}).get("content", [{}])[0].get("text", "")
        result = json.loads(result_text)
        if result.get("status") != "blocked":
            raise AssertionError(f"MCP run did not reach its expected external result boundary: {result}")


def main() -> int:
    if len(sys.argv) != 2:
        raise SystemExit("Usage: mcp_smoke.py /absolute/path/to/loom")
    binary = Path(sys.argv[1])
    if not binary.is_file():
        raise SystemExit(f"Loom apphost not found: {binary}")
    version_output = subprocess.run([str(binary), "--version"], env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"}, text=True, capture_output=True, check=True, timeout=15)
    version = json.loads(version_output.stdout)["version"]
    request(binary, "skill", [
        "so_compile_workflow",
        "so_run_workflow",
        "so_resume_workflow",
        "so_get_workflow_status",
    ], version)
    request(binary, "agent", [
        "ao_compile_workflow",
        "ao_run_workflow",
        "ao_resume_workflow",
        "ao_get_workflow_status",
    ], version)
    print("Rust MCP stdio framing, context_file, compile audit_output, replay, and path-boundary smoke passed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
