"""One CLI consumer for both apphosts. Normalize only verified run-specific data."""
from __future__ import annotations

import hashlib
import json
from datetime import datetime, timedelta
from pathlib import Path

from audit_output import normalize_audit


def check(ok, reason):
    if not ok:
        raise ValueError(reason)


def same(left, right):
    """Python normally equates True and 1. Protocol equality must not."""
    return json.dumps(left, sort_keys=True, allow_nan=False) == json.dumps(right, sort_keys=True, allow_nan=False)


def timestamp(value):
    check(isinstance(value, str) and "T" in value and
          datetime.fromisoformat(value.replace("Z", "+00:00")).utcoffset() == timedelta(0), "invalid UTC timestamp")
    return "<utc>"


def decode(stdout: bytes, module: str, code: int, status: str, action: str, *,
           invocation_failed: bool = False) -> list[dict]:
    # A valid status query can describe a failed workflow.
    queried = action == "status" and not invocation_failed
    expected = 0 if queried else {"completed": 0, "blocked": 3, "failed": 2, "active": 0}[status]
    check(code == expected, f"{action}: exit {code}, expected {expected}")
    lines = stdout.decode("utf-8-sig").splitlines()
    tag, clock = ("ao_property" if module == "agent" else "so_property"), "timestampUtc"
    check(lines and len(lines) % 3 == 0, f"expected complete {tag} frames")
    frames = []
    for i in range(0, len(lines), 3):
        check((lines[i], lines[i + 2]) == (f"<{tag}>", f"</{tag}>"), "incorrect module envelope")
        frame = json.loads(lines[i + 1])
        check(list(frame) == ["type", clock, "payload"], "unexpected frame shape or key order")
        frame[clock] = timestamp(frame[clock])
        payload = frame["payload"]
        active = (module == "skill" and action in ("run", "resume") and frame["type"] == "progress"
                  and isinstance(payload, dict) and payload.get("status") == "active")
        check(isinstance(payload, dict) and (active or payload.get("status") == status), "status mismatch")
        if frame["type"] == "error":
            diagnostic = payload.get("diagnostic")
            check(isinstance(diagnostic, dict) and list(diagnostic) == ["code", "field", "expected", "actual"]
                  and isinstance(diagnostic["code"], str) and diagnostic["code"], "missing structured error")
        if frame["type"] == "boundary":
            check(isinstance(payload.get("required_inputs"), list) and
                  isinstance(payload.get("current_step_kind"), str) and payload["current_step_kind"][:1].isupper() and
                  isinstance(payload.get("context_fields"), list), "missing handoff or invalid field type")
            if module == "skill":
                check(isinstance(payload.get("projection_contract"), dict)
                      and isinstance(payload.get("skill_hint"), str)
                      and payload.get("can_resume") is True
                      and payload.get("fresh_instance_required") is False, "invalid SO boundary")
        frames.append(frame)
    kinds = {"active": ["progress"], "blocked": ["boundary"], "completed": ["result"], "failed": ["error"]}[status]
    if module == "skill":
        if queried:
            kinds = ["status"]
        elif status == "completed":
            kinds = ["progress", "result"]
    prefix = len(frames) - len(kinds)
    check(prefix >= 0 and (prefix == 0 or module == "skill" and action in ("run", "resume"))
          and all(f["type"] == "progress" and f["payload"]["status"] == "active"
                              for f in frames[:prefix]) and
          [f["type"] for f in frames[prefix:]] == kinds and frames[-1]["payload"]["status"] == status,
          f"expected {kinds} in order")
    return frames


def check_replay(original: bytes, replay: bytes):
    check(original == replay, "replay changed stdout")


def cancellations(signals, ids, state):
    check(len(signals) == len(state.get("fanoutCancellationSignals", [])), "missing cancellation")
    for signal, persisted in zip(signals, state.get("fanoutCancellationSignals", [])):
        tid = signal["transitionId"]
        wait = ids[tid]
        check(signal["waitId"] == wait == persisted["waitId"] and signal["instanceId"] == state["instanceId"]
              and signal["signalId"] == f"{state['instanceId']}:{wait}", "unrelated cancellation")
        check(signal["cancellationRequested"] is persisted.get("cancellationRequested", persisted.get("cancelRequested"))
              and signal["lateResultsIgnored"] is True and signal["reason"] == persisted["reason"],
              "invalid cancellation semantics")
        signal["requestedAtUtc"] = timestamp(signal["requestedAtUtc"])
        signal["waitId"] = f"<wait:{tid}>"
        signal["signalId"] = f"<signal:{tid}>"


def validate_feedback(payload, path, runtime, version):
    feedback = payload["compile_feedback"]
    check(feedback["runtime"] == runtime + "-so" and feedback["runtime_version"] == version and
          feedback["runtime_identity"] == {"rust": "Techne.Loom.ScriptEngine",
                                           "dotnet": "Techne.Loom.SkillOrchestrator"}[runtime],
          "wrong compiler identity")
    for field in ("workflow", "candidate"):
        check(feedback[field + "_path"] == str(path) and
              feedback[field + "_hash"] == hashlib.sha256(path.read_bytes()).hexdigest(), "wrong input fingerprint")
        feedback[field + "_path"] = "<workflow>"
        feedback[field + "_hash"] = "<sha256>"
    for field in ("runtime", "runtime_version", "runtime_identity"):
        feedback[field] = "<host>"


def verify_pending_waits(payload, state):
    """Verify host projections against persisted waits, then hide only host wait IDs."""
    groups = state.get("activeWaitGroups", [])
    check(isinstance(groups, list), "persisted activeWaitGroups is not an array")
    expected = []
    for group in groups:
        check(isinstance(group, dict), "persisted active wait group is not an object")
        if group.get("completed") or group.get("timedOut"):
            continue
        entries = group.get("entries", [])
        check(isinstance(entries, list), "persisted active wait entries is not an array")
        for entry in entries:
            check(isinstance(entry, dict), "persisted active wait entry is not an object")
            completed = entry.get("completed", False)
            check(type(completed) is bool, "persisted wait completion flag is not boolean")
            if completed:
                continue
            transition_id = entry.get("transitionId") or group.get("transitionId")
            wait_id = entry.get("waitId")
            check(isinstance(transition_id, str) and transition_id and isinstance(wait_id, str) and wait_id,
                  "persisted pending wait is missing its transition or wait ID")
            expected.append({"transition_id": transition_id, "wait_id": wait_id})
    observed = payload.get("pending_waits")
    check(isinstance(observed, list) and len(observed) == len(expected),
          "CLI pending_waits does not match persisted active waits")
    for item, persisted in zip(observed, expected):
        check(isinstance(item, dict) and list(item) == ["transition_id", "wait_id"] and same(item, persisted),
              "CLI pending wait identity differs from persisted workflow")
    first = expected[0] if expected else None
    check("transition_id" in payload and "wait_id" in payload and
          payload.get("transition_id") == (first["transition_id"] if first else None) and
          payload.get("wait_id") == (first["wait_id"] if first else None),
          "CLI primary wait identity differs from persisted pending waits")
    for item in observed:
        item["wait_id"] = f"<wait:{item['transition_id']}>"
    if first:
        payload["wait_id"] = f"<wait:{first['transition_id']}>"
    return observed


def normalize_output(process, module, action, path: Path, state, ids, runtime, version):
    status = "failed" if action == "compile" else {"succeeded": "completed", "waitingExternal": "blocked"}[state["status"]]
    check(process.stderr == b"", f"unexpected stderr {process.stderr[:240]!r}")
    frames = decode(process.stdout, module, process.returncode, status, action)
    for frame in frames:
        p = frame["payload"]
        expected_node = state["currentNodeId"]
        if p["status"] == "active":
            expected_node = p["next_node_id"]
            check(expected_node in state["nodes"] and p["audit_artifacts"]["action"] == "progress",
                  "invalid active progress")
        check(p["workflow_file"] == str(path) and p["event_log_file"] == str(path) + ".events.jsonl"
              and p["instance_id"] == state["instanceId"] and p["current_node_id"] == expected_node,
              "unrelated workflow or event log")
        p["workflow_file"], p["event_log_file"] = "<workflow>", "<events>"
        cancellations(p["fanout_cancellation_signals"], ids, state)
        if action != "compile":
            # Progress precedes the final boundary and has no pending work yet.
            verify_pending_waits(p, {} if frame["type"] == "progress" else state)
        if module == "agent":
            summary = p["summary"]
            check(summary["historyCount"] == len(state["history"])
                  and summary["version"] == state["version"], "stale AO summary")
            summary["lastActivityUtc"] = timestamp(summary["lastActivityUtc"])
            summary["contextKeys"].sort()
        else:
            if action != "status":
                normalize_audit(p, path)
            if action == "compile":
                validate_feedback(p, path, runtime, version)
                p["workflow_location_summary"] = p["workflow_location_summary"].replace(str(path), "<workflow>")
    return {"exit": process.returncode, "frames": frames,
            "payload_order": [list(frame["payload"]) for frame in frames]}
