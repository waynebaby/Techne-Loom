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
    def test_duplicate_wait_ids_cannot_disambiguate_a_resume(self):
        for same_transition in (True, False):
            frames, workflow, submission = scenario(multiple=True)
            entries = workflow["activeWaitGroups"][0]["entries"]
            entries[1]["waitId"] = entries[0]["waitId"]
            if same_transition:
                entries[1]["transitionId"] = entries[0]["transitionId"]
            submission["wait_id"] = "wait-1"
            with self.subTest(same_transition=same_transition), self.assertRaisesRegex(ValueError, "duplicate"):
                LoomHandoff.preflight(frames, 3, workflow, submission)

    def test_malformed_wait_is_not_silently_dropped_to_make_a_serial_wait(self):
        for damaged in (None, 1, {"completed": "false"}, {"timedOut": 1}):
            frames, workflow, submission = scenario(multiple=True)
            entries = workflow["activeWaitGroups"][0]["entries"]
            if isinstance(damaged, dict):
                entries[1].update(damaged)
            else:
                entries[1] = damaged
            submission["wait_id"] = "wait-1"
            with self.subTest(damaged=damaged), self.assertRaisesRegex(ValueError, "invalid"):
                LoomHandoff.preflight(frames, 3, workflow, submission)

    def test_identity_claims_must_agree_in_both_spellings(self):
        for key in ("caseId", "runId", "case_id", "run_id"):
            frames, workflow, submission = scenario()
            submission[key] = None if "_" in key else "other"
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, "identity"):
                LoomHandoff.preflight(frames, 3, workflow, submission)

    def test_unambiguous_aliases_and_closed_waits_remain_compatible(self):
        frames, workflow, submission = scenario(multiple=True)
        submission.update(caseId="case-1", runId="run-1")
        workflow["activeWaitGroups"][0]["entries"][1]["timedOut"] = True
        self.assertNotIn("wait_id", LoomHandoff.preflight(frames, 3, workflow, submission))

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
        with self.assertRaisesRegex(ValueError, "missing from payload and workflow context"):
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

    def test_accepts_nonempty_array_of_objects_output(self) -> None:
        frames, workflow, submission = scenario()
        declaration = frames[-1]["payload"]["context_fields"][0]
        declaration["type"] = "array"
        declaration["itemType"] = "object"
        submission["payload"]["result"] = [{"id": "one"}, {"id": "two"}]
        self.assertEqual(LoomHandoff.preflight(frames, 3, workflow, submission)["payload"], submission["payload"])

    def test_rejects_non_object_item_in_array_object_output(self) -> None:
        frames, workflow, submission = scenario()
        declaration = frames[-1]["payload"]["context_fields"][0]
        declaration["type"] = "array"
        declaration["itemType"] = "object"
        submission["payload"]["result"] = [{"id": "one"}, "wrong"]
        with self.assertRaisesRegex(ValueError, "outside JSON type 'object'"):
            LoomHandoff.preflight(frames, 3, workflow, submission)

    def test_context_binding_reads_same_step_output_path_projection(self) -> None:
        frames, workflow, submission = scenario()
        transition = workflow["nodes"]["resume.first"]
        transition["command"]["parameters"]["outputBindings"] = {
            "copyRoot": "$context:out",
            "copyItems": "$context:out.items",
        }
        submission["payload"]["result"] = {"items": [{"id": "one"}]}
        declarations = frames[-1]["payload"]["context_fields"]
        declarations.extend([
            {"path": "out.items", "type": "array", "itemType": "object", "nullable": False, "owner": "agent"},
            {"path": "copyRoot", "type": "object", "nullable": False, "owner": "agent"},
            {"path": "copyItems", "type": "array", "itemType": "object", "nullable": False, "owner": "agent"},
        ])
        original_context = {"existing": "from-context"}
        result = LoomHandoff.preflight(frames, 3, workflow, submission)
        self.assertEqual(result["payload"], submission["payload"])
        self.assertEqual(workflow["context"], original_context)

    def test_required_inputs_accept_present_non_null_context_values(self) -> None:
        cases = [("", "string", None), ([], "array", "object"), ({}, "object", None)]
        for value, json_type, item_type in cases:
            frames, workflow, submission = scenario()
            workflow["nodes"]["resume.first"]["command"]["parameters"]["requiredInputs"].append("existing")
            frames[-1]["payload"]["required_inputs"].append("existing")
            frames[-1]["payload"]["projection_contract"]["required_inputs"].append("existing")
            declaration = {"path": "existing", "type": json_type, "nullable": False, "owner": "runtime"}
            if item_type is not None:
                declaration["itemType"] = item_type
            frames[-1]["payload"]["context_fields"].append(declaration)
            workflow["context"]["existing"] = value
            workflow["nodes"]["resume.first"]["command"]["parameters"]["outputBindings"]["copy"] = "$payload:request"
            with self.subTest(value=value):
                self.assertEqual(LoomHandoff.preflight(frames, 3, workflow, submission)["transition_id"], "resume.first")

    def test_required_inputs_reject_null_or_missing_context_values(self) -> None:
        frames, workflow, submission = scenario()
        workflow["nodes"]["resume.first"]["command"]["parameters"]["requiredInputs"].append("existing")
        frames[-1]["payload"]["required_inputs"].append("existing")
        frames[-1]["payload"]["projection_contract"]["required_inputs"].append("existing")
        frames[-1]["payload"]["context_fields"].append({
            "path": "existing", "type": "string", "nullable": True, "owner": "runtime",
        })
        workflow["context"]["existing"] = None
        with self.assertRaisesRegex(ValueError, "missing from payload and workflow context"):
            LoomHandoff.preflight(frames, 3, workflow, submission)
        frames, workflow, submission = scenario()
        workflow["nodes"]["resume.first"]["command"]["parameters"]["requiredInputs"].append("missing_context")
        frames[-1]["payload"]["required_inputs"].append("missing_context")
        frames[-1]["payload"]["projection_contract"]["required_inputs"].append("missing_context")
        with self.assertRaisesRegex(ValueError, "missing from payload and workflow context"):
            LoomHandoff.preflight(frames, 3, workflow, submission)

    def test_resume_output_key_is_required_even_when_other_inputs_are_in_context(self) -> None:
        frames, workflow, submission = scenario()
        del submission["payload"]["result"]
        for fields in (workflow["nodes"]["resume.first"]["command"]["parameters"],
                       frames[-1]["payload"], frames[-1]["payload"]["projection_contract"]):
            key = "requiredInputs" if "requiredInputs" in fields else "required_inputs"
            fields[key].remove("result")
        with self.assertRaisesRegex(ValueError, "resumeOutputKey 'result' is missing"):
            LoomHandoff.preflight(frames, 3, workflow, submission)

    def test_nested_result_preserves_missing_versus_null(self) -> None:
        frames, workflow, submission = scenario()
        parameters = workflow["nodes"]["resume.first"]["command"]["parameters"]
        boundary = frames[-1]["payload"]
        parameters["resumeOutputKey"] = boundary["projection_contract"]["resume_output_key"] = "answer.review"
        for required in (parameters["requiredInputs"], boundary["required_inputs"],
                         boundary["projection_contract"]["required_inputs"]):
            required[0] = "answer"
        payload = submission["payload"]
        payload["answer"] = {"review": payload.pop("result")}
        self.assertEqual(LoomHandoff.preflight(frames, 3, workflow, submission)["payload"], payload)
        payload["answer"]["review"] = None
        with self.assertRaisesRegex(ValueError, "null"):
            LoomHandoff.preflight(frames, 3, workflow, submission)
        boundary["context_fields"][0]["nullable"] = True
        self.assertEqual(LoomHandoff.preflight(frames, 3, workflow, submission)["payload"], payload)
        del payload["answer"]["review"]
        with self.assertRaisesRegex(ValueError, "is missing"):
            LoomHandoff.preflight(frames, 3, workflow, submission)

    def test_result_binding_without_resume_output_key_uses_full_payload(self) -> None:
        frames, workflow, submission = scenario()
        transition = workflow["nodes"]["resume.first"]
        transition["command"]["parameters"]["resumeOutputKey"] = None
        frames[-1]["payload"]["projection_contract"]["resume_output_key"] = None
        transition["command"]["parameters"]["outputBindings"]["fullPayload"] = "$result"
        frames[-1]["payload"]["context_fields"].append({
            "path": "fullPayload", "type": "object", "nullable": False, "owner": "agent",
        })
        self.assertEqual(LoomHandoff.preflight(frames, 3, workflow, submission)["transition_id"], "resume.first")

    def test_runtime_owned_context_passthrough_binding_is_not_a_write(self) -> None:
        frames, workflow, submission = scenario()
        workflow["context"]["runtime_copy"] = "keep"
        frames[-1]["payload"]["context_fields"].append({
            "path": "runtime_copy", "type": "string", "nullable": False, "owner": "runtime",
        })
        transition = workflow["nodes"]["resume.first"]
        transition["command"]["parameters"]["outputBindings"]["runtime_copy"] = "$context:runtime_copy"
        self.assertEqual(LoomHandoff.preflight(frames, 3, workflow, submission)["transition_id"], "resume.first")

    def test_runtime_owned_context_redirect_remains_rejected(self) -> None:
        frames, workflow, submission = scenario()
        frames[-1]["payload"]["context_fields"].append({
            "path": "runtime_copy", "type": "string", "nullable": False, "owner": "runtime",
        })
        transition = workflow["nodes"]["resume.first"]
        transition["command"]["parameters"]["outputBindings"]["runtime_copy"] = "$context:existing"
        with self.assertRaisesRegex(ValueError, "runtime-owned"):
            LoomHandoff.preflight(frames, 3, workflow, submission)

    def test_wait_resume_can_project_explicit_runtime_owned_targets_only(self) -> None:
        frames, workflow, submission = scenario(output_owner="runtime")
        transition = workflow["nodes"]["resume.first"]
        transition["stepKind"] = "waitResume"
        frames[-1]["payload"]["context_fields"].append({
            "path": "runtime_copy", "type": "string", "nullable": False, "owner": "runtime",
        })
        frames[-1]["payload"]["context_fields"].append({
            "path": "caller_attached", "type": "string", "nullable": False, "owner": "runtime",
        })
        transition["command"]["parameters"]["outputBindings"]["runtime_copy"] = "$context:existing"
        transition["command"]["parameters"]["outputBindings"]["caller_attached"] = "$payload:caller_attached"
        submission["payload"]["caller_attached"] = "caller-result"
        self.assertEqual(LoomHandoff.preflight(frames, 3, workflow, submission)["transition_id"], "resume.first")

    def test_wait_resume_still_rejects_unrelated_runtime_owned_payload(self) -> None:
        frames, workflow, submission = scenario()
        transition = workflow["nodes"]["resume.first"]
        transition["stepKind"] = "waitResume"
        frames[-1]["payload"]["context_fields"].append({
            "path": "runtime_secret", "type": "string", "nullable": False, "owner": "runtime",
        })
        transition["command"]["parameters"]["outputBindings"]["copy"] = "$payload:runtime_secret"
        submission["payload"]["runtime_secret"] = "unrelated"
        with self.assertRaisesRegex(ValueError, "runtime-owned"):
            LoomHandoff.preflight(frames, 3, workflow, submission)

    def test_rejects_boundary_projection_stale_against_current_workflow(self) -> None:
        frames, workflow, submission = scenario()
        frames[-1]["payload"]["projection_contract"]["output_path"] = "old.path"
        with self.assertRaisesRegex(ValueError, "projection contract is stale"):
            LoomHandoff.preflight(frames, 3, workflow, submission)


if __name__ == "__main__":
    unittest.main()
