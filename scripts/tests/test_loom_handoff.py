from __future__ import annotations

import unittest
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import LoomHandoff


def scenario(*, multiple: bool = False, output_owner: str = "agent") -> tuple[list[dict], dict, dict]:
    transition = {
        "id": "resume.first",
        "stepKind": "subagentCall",
        "outputPath": "out",
        "command": {"parameters": {
            "requiredInputs": ["result", "request", "enabled"],
            "resumeOutputKey": "result",
            "projectionMode": "canonical",
            "outputBindings": {"flag": "$payload:enabled", "copy": "$context:existing"},
        }},
    }
    waits = [{"transitionId": "resume.first", "waitId": "wait-1", "completed": False}]
    if multiple:
        waits.append({"transitionId": "resume.second", "waitId": "wait-2", "completed": False})
    workflow = {
        "instanceId": "wf-1", "caseId": "case-1", "runId": "run-1",
        "status": "waitingExternal", "currentNodeId": "state.wait",
        "context": {"existing": "from-context"},
        "activeWaitGroups": [{"completed": False, "timedOut": False, "entries": waits}],
        "nodes": {"resume.first": transition}, "fanoutCancellationSignals": [],
    }
    projection = {
        "required_inputs": ["result", "request", "enabled"],
        "resume_output_key": "result", "output_path": "out", "projection_mode": "canonical",
    }
    boundary = {
        "status": "blocked", "can_resume": True, "fresh_instance_required": False,
        "instance_id": "wf-1", "case_id": "case-1", "run_id": "run-1",
        "required_inputs": ["result", "request", "enabled"], "projection_contract": projection,
        "context_fields": [
            {"path": "out", "type": "object", "nullable": False, "owner": output_owner},
            {"path": "flag", "type": "boolean", "nullable": False, "owner": "agent"},
            {"path": "copy", "type": "string", "nullable": False, "owner": "agent"},
            {"path": "request", "type": "string", "nullable": False, "owner": "caller"},
            {"path": "enabled", "type": "boolean", "nullable": False, "owner": "caller"},
        ],
    }
    frames = [{"type": "boundary", "payload": boundary}]
    submission = {
        "case_id": "case-1", "run_id": "run-1", "transition_id": "resume.first",
        "payload": {"result": {"artifact": "out.json"}, "request": "translate", "enabled": False},
    }
    return frames, workflow, submission


class LoomHandoffTests(unittest.TestCase):
    def test_valid_minimal_payload_preserves_false_and_allows_serial_wait_without_wait_id(self) -> None:
        frames, workflow, submission = scenario()
        frames.insert(0, {"type": "progress", "payload": {"status": "active"}})
        result = LoomHandoff.preflight(frames, 3, workflow, submission)
        self.assertEqual(result, {
            "transition_id": "resume.first",
            "payload": {"result": {"artifact": "out.json"}, "request": "translate", "enabled": False},
        })

    def test_parallel_wait_requires_exact_wait_id_and_returns_it(self) -> None:
        frames, workflow, submission = scenario(multiple=True)
        with self.assertRaisesRegex(ValueError, "wait_id is required"):
            LoomHandoff.preflight(frames, 3, workflow, submission)
        submission["wait_id"] = "wait-1"
        result = LoomHandoff.preflight(frames, 3, workflow, submission)
        self.assertEqual(result["wait_id"], "wait-1")

    def test_rejects_wrong_or_stale_identity_and_replayed_wait(self) -> None:
        frames, workflow, submission = scenario()
        frames[-1]["payload"]["run_id"] = "old-run"
        with self.assertRaisesRegex(ValueError, "identity"):
            LoomHandoff.preflight(frames, 3, workflow, submission)
        frames, workflow, submission = scenario()
        workflow["activeWaitGroups"][0]["entries"][0]["completed"] = True
        with self.assertRaisesRegex(ValueError, "no active wait"):
            LoomHandoff.preflight(frames, 3, workflow, submission)

    def test_rejects_stale_wait_and_cancelled_wait(self) -> None:
        frames, workflow, submission = scenario()
        submission["wait_id"] = "old-wait"
        with self.assertRaisesRegex(ValueError, "stale"):
            LoomHandoff.preflight(frames, 3, workflow, submission)
        submission["wait_id"] = "wait-1"
        workflow["fanoutCancellationSignals"] = [{"waitId": "wait-1", "cancellationRequested": True}]
        with self.assertRaisesRegex(ValueError, "cancelled"):
            LoomHandoff.preflight(frames, 3, workflow, submission)

    def test_rejects_error_result_and_exit_code_mismatch(self) -> None:
        frames, workflow, submission = scenario()
        for kind, code in (("error", 2), ("result", 0)):
            with self.subTest(kind=kind), self.assertRaisesRegex(ValueError, "not a resumable boundary"):
                LoomHandoff.preflight([{"type": kind, "payload": {"status": "failed"}}], code, workflow, submission)
        with self.assertRaisesRegex(ValueError, "exit code"):
            LoomHandoff.preflight(frames, 0, workflow, submission)

    def test_rejects_missing_required_extra_and_wrong_typed_values(self) -> None:
        frames, workflow, submission = scenario()
        del submission["payload"]["request"]
        with self.assertRaisesRegex(ValueError, "required payload input 'request'"):
            LoomHandoff.preflight(frames, 3, workflow, submission)
        submission["payload"]["request"] = "translate"
        submission["payload"]["surprise"] = True
        with self.assertRaisesRegex(ValueError, "undeclared top-level"):
            LoomHandoff.preflight(frames, 3, workflow, submission)
        del submission["payload"]["surprise"]
        submission["payload"]["enabled"] = 1
        with self.assertRaisesRegex(ValueError, "expects JSON type 'boolean'"):
            LoomHandoff.preflight(frames, 3, workflow, submission)

    def test_rejects_runtime_owned_projection_and_nonnullable_null(self) -> None:
        frames, workflow, submission = scenario(output_owner="runtime")
        with self.assertRaisesRegex(ValueError, "runtime-owned"):
            LoomHandoff.preflight(frames, 3, workflow, submission)
        frames, workflow, submission = scenario()
        submission["payload"]["result"] = None
        with self.assertRaisesRegex(ValueError, "not nullable"):
            LoomHandoff.preflight(frames, 3, workflow, submission)

    def test_rejects_boundary_projection_stale_against_current_workflow(self) -> None:
        frames, workflow, submission = scenario()
        frames[-1]["payload"]["projection_contract"]["output_path"] = "old.path"
        with self.assertRaisesRegex(ValueError, "projection contract is stale"):
            LoomHandoff.preflight(frames, 3, workflow, submission)


if __name__ == "__main__":
    unittest.main()
