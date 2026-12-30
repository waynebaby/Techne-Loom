from __future__ import annotations

import json
import sys
import tempfile
import unittest
import uuid
from pathlib import Path
from typing import Any

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from LoomMcpSession import BatchItem, McpResponse, McpSession, submit_independent_batch, validate_independent_batch


def scenario(count: int) -> tuple[list[dict[str, Any]], dict[str, Any]]:
    transitions = []
    entries = []
    declarations = []
    for index in range(count):
        tid, wait_id, path = f"transition.{index}", f"wait.{index}", f"out.{index}"
        transitions.append((tid, {"id": tid, "outputPath": path,
                                   "command": {"parameters": {"requiredInputs": ["result"],
                                                               "resumeOutputKey": "result", "projectionMode": "canonical",
                                                               "outputBindings": {}}}}))
        entries.append({"transitionId": tid, "waitId": wait_id, "completed": False})
        declarations.append({"path": path, "type": "object", "nullable": False, "owner": "agent"})
    workflow = {"instanceId": "wf", "caseId": "case", "runId": "run", "status": "waitingExternal",
                "context": {}, "activeWaitGroups": [{"concurrencyGroupId": "group.1", "completed": False, "entries": entries}],
                "fanoutCancellationSignals": [], "nodes": dict(transitions)}
    cases = []
    for index, (transition_id, _) in enumerate(transitions):
        projection = {"required_inputs": ["result"], "resume_output_key": "result",
                      "projection_mode": "canonical", "output_path": f"out.{index}"}
        boundary = {"status": "blocked", "can_resume": True, "fresh_instance_required": False,
                    "instance_id": "wf", "case_id": "case", "run_id": "run",
                    "workflow_file": "/tmp/wf.json",
                    "required_inputs": ["result"], "projection_contract": projection,
                    "context_field_warnings": [], "context_fields": [declarations[index]]}
        submission = {"transition_id": transition_id, "wait_id": f"wait.{index}",
                      "payload": {"result": {"index": index}}}
        cases.append(([{"type": "boundary", "payload": boundary}], 3, workflow, submission))
    return cases, workflow


class FakeSession:
    def __init__(self, fail_at: int | None = None, *, error_result_at: int | None = None,
                 replay_at: int | None = None, semantic_error_at: int | None = None):
        self.calls: list[tuple[str, dict[str, Any]]] = []
        self.fail_at = fail_at
        self.error_result_at = error_result_at
        self.replay_at = replay_at
        self.semantic_error_at = semantic_error_at

    def call_tool(self, name: str, arguments: dict[str, Any]) -> McpResponse:
        index = len(self.calls)
        if self.fail_at == index:
            raise TimeoutError("synthetic unknown dispatch outcome")
        self.calls.append((name, arguments))
        result = {"isError": self.error_result_at == index, "content": [],
                  "structuredContent": {"status": "waitingExternal"}}
        if self.replay_at == index:
            result["structuredContent"] = {"status": "replayed"}
        if self.semantic_error_at == index:
            result["structuredContent"] = {"status": "failed"}
        return McpResponse(index + 1, "tools/call", result, None, 0.1)


def items_for(count: int, cases: list[tuple[list[dict[str, Any]], int, dict, dict]], *, bad_at: int | None = None) -> list[BatchItem]:
    items = []
    workflow_file = Path(tempfile.gettempdir()) / f"loom-mcp-workflow-{uuid.uuid4().hex}.json"
    workflow_file.write_text(json.dumps(cases[0][2]), encoding="utf-8")
    for index in range(count):
        frames, exit_code, workflow, submission = cases[index]
        frames[-1]["payload"]["workflow_file"] = str(workflow_file)
        if index == bad_at:
            submission = dict(submission)
            submission["wait_id"] = "expired.wait"
        result_file = Path(tempfile.gettempdir()) / f"loom-mcp-test-{uuid.uuid4().hex}-{index}.json"
        def make_arguments(envelope: dict[str, Any], i: int = index, result_path: Path = result_file) -> dict[str, Any]:
            result_path.write_text(json.dumps(envelope), encoding="utf-8")
            return {"operation_id": f"op.{i}", "workflow_file": str(workflow_file),
                    "result_file": str(result_path), **envelope}
        items.append(BatchItem("group.1", str(workflow_file), f"op.{index}", submission["transition_id"],
                               f"wait.{index}", str(result_file), 64,
                               lambda f=frames, e=exit_code, w=workflow, s=submission: (f, e, w, s),
                               "so_resume_workflow", make_arguments, write_targets=(f"out.{index}",)))
    return items


class LoomMcpBatchTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        previous = tempfile.tempdir
        self.addCleanup(setattr, tempfile, "tempdir", previous)
        tempfile.tempdir = directory.name

    def test_argument_callback_cannot_change_the_admitted_envelope(self):
        for key, changed in (("wait_id", "other"), ("transition_id", "different"), ("payload", {"result": False})):
            cases, _ = scenario(2)
            items = items_for(2, cases)
            original = items[0].arguments
            def mutate(envelope):
                envelope[key] = changed
                return original(envelope)
            items[0].arguments = mutate
            session = FakeSession()
            records = submit_independent_batch(session, items, module_prefix="so")
            with self.subTest(key=key):
                self.assertEqual([r["status"] for r in records], ["invalidated", "not_processed"])
                self.assertFalse(session.calls)

    def test_batch_counts_serialized_file_bytes_across_items(self):
        for padding, limit, expected in [(2200, 4000, 1), (3900, 4000, 0), (2200, 6500, 2)]:
            cases, _ = scenario(2)
            items = items_for(2, cases)
            for item in items:
                def padded(envelope, original=item.arguments):
                    args = original(envelope)
                    with Path(args["result_file"]).open("ab") as stream:
                        stream.write(b" " * padding)
                    return args
                item.arguments = padded
            session = FakeSession()
            records = submit_independent_batch(session, items, module_prefix="so", max_bytes=limit)
            with self.subTest(padding=padding, limit=limit):
                self.assertEqual(len(session.calls), expected)
                if expected < 2:
                    self.assertEqual(records[expected]["status"], "invalidated")

    def test_malformed_receipts_stop_without_losing_the_earlier_success(self):
        for bad in ({"content": None}, {"isError": "false", "status": "completed"},
                    {"structuredContent": {"status": "completed"}, "status": "failed"},
                    {"status": "completed", "content": [{"type": "text", "text": '{"status":"cancelled"}'}]}):
            class MixedSession(FakeSession):
                def call_tool(self, name, arguments):
                    response = super().call_tool(name, arguments)
                    if len(self.calls) == 2:
                        response.result = bad
                    return response
            cases, _ = scenario(3)
            session = MixedSession()
            with self.subTest(bad=bad):
                records = submit_independent_batch(session, items_for(3, cases), module_prefix="so")
                self.assertEqual([r["status"] for r in records], ["succeeded", "uncertain", "not_processed"])
                self.assertEqual(len(session.calls), 2)

    def test_non_integer_limits_cannot_enable_dispatch(self):
        for key in ("max_items", "max_bytes", "cancel_after_success"):
            for value in (True, 1.5, float("nan")):
                cases, _ = scenario(1)
                session = FakeSession()
                with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                    submit_independent_batch(session, items_for(1, cases), module_prefix="so", **{key: value})
                self.assertFalse(session.calls)

    def test_malformed_jsonrpc_response_cannot_authorize_a_second_request(self):
        from unittest.mock import Mock
        import queue
        for changes in ({"id": True}, {"id": 1.0}, {"id": "1"}, {"jsonrpc": "1.0"},
                        {"error": {"code": -1}}, {"result": None}):
            session = object.__new__(McpSession)
            session._next_id = 0
            session.timeout = 5
            session.measurements = []
            session._send = Mock()
            session._lines = queue.Queue()
            session._lines.put(json.dumps({"jsonrpc": "2.0", "id": 1, "result": {}, **changes}))
            with self.subTest(changes=changes), self.assertRaises(ValueError):
                session.request("tools/call", {})
            self.assertFalse(session.measurements)

    def test_invalid_stdio_documents_fail_closed(self):
        import queue
        from unittest.mock import Mock
        for line in ("{", "null", "[]", "true"):
            session = object.__new__(McpSession)
            session._next_id = 0
            session.timeout = 5
            session.measurements = []
            session._send = Mock()
            session._lines = queue.Queue()
            session._lines.put(line)
            with self.subTest(line=line), self.assertRaises(ValueError):
                session.request("tools/call", {})

    def test_equal_and_text_only_receipts_remain_usable(self):
        text = {"type": "text", "text": '{"status":"completed"}'}
        for result in ({"content": [text]}, {"status": "completed", "content": [text]},
                       {"structuredContent": {"status": "completed"}, "content": [text]}):
            class NormalSession(FakeSession):
                def call_tool(self, name, arguments):
                    return McpResponse(1, "tools/call", result, None, 0.1)
            cases, _ = scenario(1)
            records = submit_independent_batch(NormalSession(), items_for(1, cases), module_prefix="so")
            self.assertEqual(records[0]["status"], "succeeded")

    def test_unrecognized_receipt_stops_without_claiming_success(self):
        class UnclearSession(FakeSession):
            def call_tool(self, name, arguments):
                self.calls.append((name, arguments))
                return McpResponse(1, "tools/call", {"content": []}, None, 0.2)
        cases, _ = scenario(2)
        session = UnclearSession()
        records = submit_independent_batch(session, items_for(2, cases), module_prefix="so")
        self.assertEqual([r["status"] for r in records], ["uncertain", "not_processed"])
        self.assertEqual(len(session.calls), 1)

    def test_batch_refuses_result_aliases_and_unbounded_iterators(self):
        cases, _ = scenario(2)
        items = items_for(2, cases)
        items[0].result_file = items[0].workflow_file
        with self.assertRaisesRegex(ValueError, "workflow alias"):
            validate_independent_batch(items, max_items=2, max_bytes=1024)
        def excessive():
            yield from items
            yield items[0]
            self.fail("read past batch bound")
        with self.assertRaisesRegex(ValueError, "count"):
            validate_independent_batch(excessive(), max_items=2, max_bytes=1024)

    def test_stdio_session_measures_startup_handshake_discovery_and_reuse(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            apphost = Path(temporary) / "fake-loom"
            apphost.write_text("""#!/usr/bin/env python3
import json, sys
for line in sys.stdin:
    request = json.loads(line)
    method = request.get('method')
    if method == 'exit':
        break
    if 'id' not in request:
        continue
    result = ({'protocolVersion': '2025-06-18', 'serverInfo': {'name': 'fake', 'version': '1'}, 'capabilities': {}}
              if method == 'initialize' else {'tools': [{'name': 'so_resume_workflow'}]} if method == 'tools/list'
              else {'content': [{'type': 'text', 'text': json.dumps([{'waitId': 'wait-1'}])}]}
              if method == 'tools/call' else {})
    print(json.dumps({'jsonrpc': '2.0', 'id': request['id'], 'result': result}), flush=True)
""", encoding="utf-8")
            apphost.chmod(0o755)
            with McpSession.start(apphost, "skill") as session:
                session.initialize()
                tools = session.discover()
                self.assertEqual(tools[0]["name"], "so_resume_workflow")
                response = session.request("ping", {})
                self.assertIsNone(response.error)
                fragment = session.inspect_workflow_fragment("so", Path("/tmp/workflow.json"), "read-1", "/activeWaitGroups")
                self.assertEqual(fragment[0]["waitId"], "wait-1")
                self.assertEqual([row["method"] for row in session.measurements],
                                 ["initialize", "tools/list", "ping", "tools/call"])
                self.assertGreaterEqual(session.startup_ms, 0)

    def test_synthetic_b04c_10_and_100_independent_waits(self) -> None:
        for count in (10, 100):
            cases, _ = scenario(count)
            items = validate_independent_batch(items_for(count, cases), max_items=100, max_bytes=1024 * 1024)
            session = FakeSession()
            records = submit_independent_batch(session, items, module_prefix="so", max_items=100)
            self.assertEqual(len(session.calls), count)
            self.assertEqual([item[1]["operation_id"] for item in session.calls], [f"op.{i}" for i in range(count)])
            self.assertTrue(all(row["status"] == "succeeded" for row in records))
            self.assertEqual(len({item[1]["result_file"] for item in session.calls}), count)

    def test_b07_invalid_middle_wait_stops_without_later_submission(self) -> None:
        cases, _ = scenario(10)
        session = FakeSession()
        records = submit_independent_batch(session, items_for(10, cases, bad_at=4), module_prefix="so")
        self.assertEqual(len(session.calls), 4)
        self.assertEqual(records[4]["status"], "invalidated")
        self.assertTrue(all(row["status"] == "not_processed" for row in records[5:]))

    def test_b07_uncertain_dispatch_is_not_retried_and_cancels_remaining(self) -> None:
        cases, _ = scenario(10)
        session = FakeSession(fail_at=2)
        records = submit_independent_batch(session, items_for(10, cases), module_prefix="so")
        self.assertEqual(len(session.calls), 2)
        self.assertEqual([row["status"] for row in records[:3]], ["succeeded", "succeeded", "uncertain"])
        self.assertEqual(records[3]["status"], "not_processed")

    def test_b07_first_success_cancellation_and_tool_error_are_bounded(self) -> None:
        cases, _ = scenario(10)
        session = FakeSession()
        records = submit_independent_batch(session, items_for(10, cases), module_prefix="so", cancel_after_success=1)
        self.assertEqual(len(session.calls), 1)
        self.assertEqual(records[1]["status"], "not_processed")
        failing = FakeSession(error_result_at=0)
        failed = submit_independent_batch(failing, items_for(10, cases), module_prefix="so")
        self.assertEqual(len(failing.calls), 1)
        self.assertEqual(failed[0]["status"], "failed")
        semantic_failed = FakeSession(semantic_error_at=0)
        semantic_records = submit_independent_batch(semantic_failed, items_for(10, cases), module_prefix="so")
        self.assertEqual(len(semantic_failed.calls), 1)
        self.assertEqual(semantic_records[0]["status"], "failed")

    def test_replay_is_reported_without_automatic_retry(self) -> None:
        cases, _ = scenario(2)
        session = FakeSession(replay_at=0)
        records = submit_independent_batch(session, items_for(2, cases), module_prefix="so")
        self.assertEqual(len(session.calls), 2)
        self.assertEqual(records[0]["status"], "replayed")

    def test_batch_rejects_duplicate_ids_shared_writes_and_cross_module(self) -> None:
        cases, _ = scenario(2)
        items = items_for(2, cases)
        items[1].operation_id = items[0].operation_id
        with self.assertRaisesRegex(ValueError, "duplicate operation"):
            validate_independent_batch(items, max_items=10, max_bytes=1000)
        cases, _ = scenario(2)
        items = items_for(2, cases)
        items[0].write_targets = ("result.output",)
        items[1].write_targets = ("result.output.value",)
        with self.assertRaisesRegex(ValueError, "parent/child output"):
            validate_independent_batch(items, max_items=10, max_bytes=1000)
        cases, _ = scenario(2)
        items = items_for(2, cases)
        items[0].tool_name = "ao_resume_workflow"
        records = submit_independent_batch(FakeSession(), items, module_prefix="so")
        self.assertEqual(records[0]["status"], "invalidated")
        cases, _ = scenario(2)
        with self.assertRaisesRegex(ValueError, "AO batches"):
            submit_independent_batch(FakeSession(), items_for(2, cases), module_prefix="ao")

    def test_batch_invalidates_changed_file_group_and_strict_json_values(self) -> None:
        cases, _ = scenario(10)
        items = items_for(10, cases)
        original_prepare = items[2].prepare
        def wrong_boundary_path():
            frames, exit_code, workflow, submission = original_prepare()
            frames[-1]["payload"]["workflow_file"] = "/tmp/another-workflow.json"
            return frames, exit_code, workflow, submission
        items[2].prepare = wrong_boundary_path
        records = submit_independent_batch(FakeSession(), items, module_prefix="so")
        self.assertEqual(records[2]["status"], "invalidated")
        self.assertEqual(records[2]["submitted"], False)

        cases, _ = scenario(10)
        items = items_for(10, cases)
        original_prepare = items[3].prepare
        def wrong_group():
            frames, exit_code, workflow, submission = original_prepare()
            workflow["activeWaitGroups"][0]["concurrencyGroupId"] = "other-group"
            Path(items[3].workflow_file).write_text(json.dumps(workflow), encoding="utf-8")
            return frames, exit_code, workflow, submission
        items[3].prepare = wrong_group
        records = submit_independent_batch(FakeSession(), items, module_prefix="so")
        self.assertEqual(records[3]["status"], "invalidated")
        self.assertIn("active in its declared current independent group", records[3]["error"])

        cases, _ = scenario(2)
        items = items_for(2, cases)
        original_prepare = items[1].prepare
        def stale_workflow_copy():
            frames, exit_code, workflow, submission = original_prepare()
            stale = dict(workflow)
            stale["context"] = {"stale": True}
            return frames, exit_code, stale, submission
        items[1].prepare = stale_workflow_copy
        records = submit_independent_batch(FakeSession(), items, module_prefix="so")
        self.assertEqual(records[1]["status"], "invalidated")
        self.assertIn("latest persisted authoritative copy", records[1]["error"])

        cases, _ = scenario(1)
        items = items_for(1, cases)
        original_arguments = items[0].arguments
        def wrong_type_file(envelope: dict[str, Any]) -> dict[str, Any]:
            arguments = original_arguments(envelope)
            arguments_path = Path(arguments["result_file"])
            arguments_path.write_text('{"transition_id":"transition.0","wait_id":"wait.0","payload":{"result":{"index":false}}}', encoding="utf-8")
            return arguments
        items[0].arguments = wrong_type_file
        records = submit_independent_batch(FakeSession(), items, module_prefix="so")
        self.assertEqual(records[0]["status"], "invalidated")
        self.assertIn("does not exactly match", records[0]["error"])


if __name__ == "__main__":
    unittest.main()
