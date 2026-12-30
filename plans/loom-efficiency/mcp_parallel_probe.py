"""Exercise a real parallel SO wait group and cancellation through MCP stdio."""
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
sys.path.insert(0, str(ROOT / "tests" / "rust"))

from LoomMcpSession import McpSession  # noqa: E402
import fanout_smoke  # noqa: E402


def semantic(response: Any) -> dict[str, Any]:
    if response.error or response.result is None or response.result.get("isError") is True:
        raise ValueError(f"MCP tool returned an error: {response.error or response.result}")
    structured = response.result.get("structuredContent")
    if isinstance(structured, dict):
        return structured
    text_items = [item.get("text") for item in response.result.get("content", [])
                  if isinstance(item, dict) and item.get("type") == "text"]
    if len(text_items) != 1:
        raise ValueError("MCP tool response did not contain one JSON text item")
    value = json.loads(text_items[0])
    if not isinstance(value, dict):
        raise ValueError("MCP tool response JSON is not an object")
    return value


def tool(session: McpSession, name: str, operation_id: str, **arguments: Any) -> tuple[dict[str, Any], dict[str, Any]]:
    response = session.call_tool(f"so_{name}", {"operation_id": operation_id, **arguments})
    measurement = {"request_id": response.request_id, "latency_ms": response.latency_ms,
                   "response_bytes": session.measurements[-1]["result_bytes"]}
    if response.error or response.result is None or response.result.get("isError") is True:
        return {"isError": True, "error": response.error or response.result}, measurement
    return semantic(response), measurement


def active_entries(path: Path, expected_count: int = 2) -> tuple[str, list[dict[str, Any]]]:
    state = json.loads(path.read_text(encoding="utf-8"))
    if state.get("status") != "waitingExternal":
        raise ValueError(f"workflow is not waiting: {state.get('status')}")
    groups = [group for group in state.get("activeWaitGroups", [])
              if not group.get("completed") and not group.get("timedOut")]
    if len(groups) != 1:
        raise ValueError(f"expected one active wait group, found {len(groups)}")
    entries = [entry for entry in groups[0].get("entries", [])
               if not entry.get("completed") and not entry.get("timedOut")]
    if len(entries) != expected_count or len({entry.get("waitId") for entry in entries}) != expected_count:
        raise ValueError(f"expected {expected_count} independent waits with distinct wait IDs")
    group_id = groups[0].get("concurrencyGroupId")
    if not isinstance(group_id, str) or not group_id:
        raise ValueError("active wait group has no concurrencyGroupId")
    return group_id, entries


def connect(apphost: Path, folder: Path) -> McpSession:
    session = McpSession.start(apphost, "skill", cwd=folder)
    initialize = session.initialize()
    tools = session.discover()
    names = {item.get("name") for item in tools}
    if not {"so_run_workflow", "so_resume_workflow", "so_inspect_workflow_fragment",
            "so_get_workflow_status"}.issubset(names):
        session.close()
        raise ValueError("Rust MCP tool discovery missed an existing workflow tool")
    if not isinstance(initialize.get("serverInfo", {}).get("version"), str):
        session.close()
        raise ValueError("MCP initialize omitted server version")
    return session


def inspect_and_check(session: McpSession, path: Path, group_id: str, expected: set[str], operation: str) -> dict[str, Any]:
    result = session.inspect_workflow_fragment("so", path, operation, "/activeWaitGroups")
    groups = result if isinstance(result, list) else result.get("activeWaitGroups", result)
    if not isinstance(groups, list):
        raise ValueError("active wait fragment is not an array")
    observed = set()
    matching_group = None
    for group in groups:
        if not isinstance(group, dict):
            continue
        if group.get("concurrencyGroupId") == group_id:
            matching_group = group
            observed.update(entry.get("waitId") for entry in group.get("entries", [])
                            if not entry.get("completed") and not entry.get("timedOut"))
    observed.discard(None)
    if observed != expected or matching_group is None:
        raise ValueError(f"MCP fragment wait IDs differ: expected {expected}, observed {observed}")
    return {"wait_ids": sorted(observed), "concurrency_group_id": group_id,
            "request": session.measurements[-1]}


def run_resume_group(apphost: Path, root: Path, version: str, strategy: str) -> dict[str, Any]:
    folder = root / strategy
    folder.mkdir()
    branch_passes = ("return (true) == true", "return (true) == true") if strategy == "whenAllPass" else ("return (false) == true", "return (true) == true")
    workflow = fanout_smoke.build(apphost, folder, version, strategy=strategy,
                                  passes=branch_passes, cancel=True)
    transition_calls = []
    first_session = connect(apphost, folder)
    try:
        initial, measure = tool(first_session, "run_workflow", f"{strategy}-run", workflow_file=str(workflow))
        if initial.get("status") not in ("blocked", "waiting", "waitingExternal"):
            raise ValueError(f"run tool did not reach the external wait: {initial}")
        group_id, entries = active_entries(workflow)
        transition_calls.append({"kind": "run", **measure, "tool_status": initial.get("status")})
        active = inspect_and_check(first_session, workflow, group_id,
                                   {entry["waitId"] for entry in entries}, f"{strategy}-inspect-run")
        transition_calls.append({"kind": "read_two_waits", **active["request"]})
    finally:
        first_session.close()

    # Reconnect and prove the same two waits still belong to the same authoritative file.
    session = connect(apphost, folder)
    try:
        state_group, current_entries = active_entries(workflow)
        if state_group != group_id or [entry["waitId"] for entry in current_entries] != [entry["waitId"] for entry in entries]:
            raise ValueError("wait group changed between MCP processes")
        status, measure = tool(session, "get_workflow_status", f"{strategy}-status-reconnected", workflow_file=str(workflow))
        if status.get("status") not in ("blocked", "waiting", "waitingExternal"):
            raise ValueError(f"reconnected status no longer reports a blocked workflow: {status}")
        transition_calls.append({"kind": "reconnected_status", **measure, "tool_status": status.get("status")})
        active = inspect_and_check(session, workflow, group_id,
                                   {entry["waitId"] for entry in current_entries}, f"{strategy}-inspect-reconnect")
        transition_calls.append({"kind": "reconnected_wait_read", **active["request"]})

        submitted_entry = current_entries[0]
        result_file = folder / "result-first.json"
        envelope = {"transition_id": submitted_entry["transitionId"], "wait_id": submitted_entry["waitId"],
                    "payload": {"ok": strategy != "whenAnyResponse"}}
        result_file.write_text(json.dumps(envelope), encoding="utf-8")
        before_submit = workflow.read_bytes()
        result, measure = tool(session, "resume_workflow", f"{strategy}-submit-first",
                               workflow_file=str(workflow), result_file=str(result_file))
        if result.get("isError"):
            raise ValueError(f"valid first parallel result was rejected: {result}")
        transition_calls.append({"kind": "submit_first", **measure, "tool_status": result.get("status")})
        after_first = json.loads(workflow.read_text(encoding="utf-8"))
        if strategy == "whenAllPass":
            group, remaining = active_entries(workflow, expected_count=1)
            if group != group_id or len(remaining) != 1 or remaining[0]["waitId"] != current_entries[1]["waitId"]:
                raise ValueError("first independent result changed or cancelled the sibling wait")
            # Reconnect between independent single-item writes and confirm that the wait remains current.
            session.close()
            session = connect(apphost, folder)
            refreshed_group, refreshed_entries = active_entries(workflow, expected_count=1)
            if refreshed_group != group_id or [row["waitId"] for row in refreshed_entries] != [current_entries[1]["waitId"]]:
                raise ValueError("reconnected workflow did not preserve the remaining wait")
            second = refreshed_entries[0]
            second_file = folder / "result-second.json"
            second_file.write_text(json.dumps({"transition_id": second["transitionId"], "wait_id": second["waitId"],
                                               "payload": {"ok": True}}), encoding="utf-8")
            result, measure = tool(session, "resume_workflow", f"{strategy}-submit-second",
                                   workflow_file=str(workflow), result_file=str(second_file))
            if result.get("isError"):
                raise ValueError(f"second independent result was rejected: {result}")
            second_response = result
            transition_calls.append({"kind": "submit_second", **measure, "tool_status": result.get("status")})
            final_state = json.loads(workflow.read_text(encoding="utf-8"))
            if final_state.get("status") != "succeeded":
                raise ValueError("whenAllPass wait group did not complete after both results")
            before_replay = workflow.read_bytes()
            replay, measure = tool(session, "resume_workflow", f"{strategy}-submit-second",
                                   workflow_file=str(workflow), result_file=str(second_file))
            if replay.get("isError") or replay != second_response or workflow.read_bytes() != before_replay:
                raise ValueError("same-ID result replay changed the completed workflow")
            transition_calls.append({"kind": "same_id_replay", **measure, "tool_status": replay.get("status")})
            return {"strategy": strategy, "group_id": group_id,
                    "wait_ids": [entry["waitId"] for entry in entries], "calls": transition_calls,
                    "status": final_state["status"], "same_id_replay_unchanged": True,
                    "first_submit_snapshot_bytes": len(before_submit), "after_first_state_bytes": len(json.dumps(after_first).encode())}

        # whenAnyResponse completes on the first returned item and records cancellation for its sibling.
        if after_first.get("status") != "succeeded":
            raise ValueError("whenAnyResponse did not complete after the first response")
        signals = after_first.get("fanoutCancellationSignals", [])
        sibling = current_entries[1]
        if not any(signal.get("waitId") == sibling["waitId"]
                   and signal.get("cancellationRequested", signal.get("cancelRequested")) is True
                   for signal in signals):
            raise ValueError("winner did not record cancellation for the sibling wait")
        before_replay = workflow.read_bytes()
        replay, measure = tool(session, "resume_workflow", f"{strategy}-submit-first",
                               workflow_file=str(workflow), result_file=str(result_file))
        if replay.get("isError") or replay != result or workflow.read_bytes() != before_replay:
            raise ValueError("same-ID result replay changed the workflow")
        transition_calls.append({"kind": "same_id_replay", **measure, "tool_status": replay.get("status")})
        stale_file = folder / "result-cancelled-sibling.json"
        stale_file.write_text(json.dumps({"transition_id": sibling["transitionId"], "wait_id": sibling["waitId"],
                                          "payload": {"ok": True}}), encoding="utf-8")
        before_stale = workflow.read_bytes()
        late, measure = tool(session, "resume_workflow", f"{strategy}-submit-cancelled-sibling",
                             workflow_file=str(workflow), result_file=str(stale_file))
        unchanged = workflow.read_bytes() == before_stale
        if not unchanged:
            raise ValueError(f"cancelled sibling result mutated the workflow: {late}")
        transition_calls.append({"kind": "cancelled_sibling_no_effect", **measure,
                                 "terminal_noop_status": late.get("status"),
                                 "workflow_unchanged": unchanged,
                                 "explicit_error_response": late.get("isError") is True})
        return {"strategy": strategy, "group_id": group_id,
                "wait_ids": [entry["waitId"] for entry in entries], "calls": transition_calls,
                "status": after_first["status"], "same_id_replay_unchanged": True,
                "cancelled_wait_no_effect": True}
    finally:
        session.close()


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--apphost", type=Path, required=True)
    parser.add_argument("--artifacts", type=Path, required=True)
    args = parser.parse_args()
    apphost = args.apphost.resolve(strict=True)
    version_info = subprocess.run([str(apphost), "--version"], env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"}, capture_output=True, text=True,
                                  timeout=15, check=True)
    identity = json.loads(version_info.stdout)
    if identity.get("implementation") != "rust":
        parser.error("fanout parallel probe currently requires the Rust apphost")
    artifacts = args.artifacts.resolve()
    artifacts.mkdir(parents=True, exist_ok=False)
    report = {"implementation": "rust", "version": identity["version"], "apphost": str(apphost),
              "scenarios": [run_resume_group(apphost, artifacts, identity["version"], strategy)
                            for strategy in ("whenAllPass", "whenAnyResponse")],
              "concurrency": "two independent waits; existing single-item MCP tool calls only",
              "batch_atomicity": False}
    (artifacts / "report.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(report, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
