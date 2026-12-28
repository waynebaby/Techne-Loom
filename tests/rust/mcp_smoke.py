#!/usr/bin/env python3
"""Smoke-test native MCP stdio framing using a built Loom apphost path."""

from __future__ import annotations

import json
import subprocess
import sys
import tempfile
from pathlib import Path

import runtime_smoke


def request(binary: Path, module: str, expected_tools: list[str], version: str) -> None:
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        missing_workflow = str(root / "missing-workflow.json")
        workflow_file = runtime_smoke.build_workflow(
            binary, module, root, version, "return true", "return true"
        )
        frames = [
            {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "rust-mcp-smoke", "version": "1"}}},
            {"jsonrpc": "2.0", "method": "notifications/initialized"},
            {"jsonrpc": "2.0", "id": 2, "method": "tools/list"},
            # A malformed frame must not be dispatched and must not terminate the session.
            None,
            {"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": expected_tools[0], "arguments": {"operation_id": "smoke-1", "workflow_file": missing_workflow}}},
            {"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": expected_tools[1], "arguments": {"operation_id": "smoke-run-1", "workflow_file": str(workflow_file)}}},
        ]
        prefix = "ao" if module == "agent" else "so"
        def tool(number, suffix, **options):
            args = {"operation_id": f"request-{number}", "workflow_file": str(workflow_file), **options}
            return {"jsonrpc": "2.0", "id": number, "method": "tools/call",
                    "params": {"name": f"{prefix}_{suffix}", "arguments": args}}

        frames.extend([
            tool(5, "inspect_workflow_fragment", json_pointer="/status"),
            tool(6, "inspect_workflow_events", max_events=1),
            tool(7, "list_workflow_artifacts"),
            tool(8, "unknown"),
            tool(9, "inspect_workflow_fragment", max_depth=0),
            tool(10, "run_workflow", workflow_file='{"untrusted":true}'),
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
        if len(responses) != 11:
            raise AssertionError(f"Expected eleven response frames, received {len(responses)}")
        def value(response):
            return json.loads(response["result"]["content"][0]["text"])

        if value(responses[5]) != "waitingExternal" or len(value(responses[6])["events"]) != 1:
            raise AssertionError("Unexpected workflow fragment or history")
        if value(responses[7])["events_pointer"] != "/history":
            raise AssertionError("Missing history artifact")
        if not all(r["result"].get("isError") for r in responses[8:]):
            raise AssertionError("Unsupported tool or invalid arguments accepted")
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
        if names != [f"{product}_{suffix}" for suffix in ("capture_guide", "inspect_workflow_fragment", "inspect_workflow_events", "list_workflow_artifacts")] + expected_tools:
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
        if result.get("status") != "waitingExternal":
            raise AssertionError(f"MCP run did not reach its expected external result boundary: {result}")


def main() -> int:
    if len(sys.argv) != 2:
        raise SystemExit("Usage: mcp_smoke.py /absolute/path/to/loom")
    binary = Path(sys.argv[1])
    if not binary.is_file():
        raise SystemExit(f"Loom apphost not found: {binary}")
    version_output = subprocess.run([str(binary), "--version"], text=True, capture_output=True, check=True, timeout=15)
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
    print("Rust MCP stdio initialize, tools/list, malformed-frame rejection, and path-boundary smoke passed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
