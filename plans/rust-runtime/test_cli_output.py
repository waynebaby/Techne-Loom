"""Negative controls for the observable CLI comparison."""
import json
import os
import tempfile
import unittest
from pathlib import Path

from audit_output import _file_under, _local_path, _resolved
from cli_output import cancellations, check_replay, decode, same, verify_pending_waits


class CliOutputTests(unittest.TestCase):
    def test_verbatim_drive_and_file_url_must_resolve_inside_same_audit_step(self):
        with tempfile.TemporaryDirectory(prefix="loom pair ") as folder:
            parent = Path(folder).resolve(strict=True)
            step = parent / "step"
            step.mkdir()
            inside = step / "workflow.mermaid.md"
            outside = parent / inside.name
            for path in (inside, outside):
                path.write_bytes(b"same content")
            root = _resolved(Path("\\\\?\\" + str(step)) if os.name == "nt" else step)

            def aliases(path):
                uri = path.as_uri()
                yield str(path)
                yield uri
                yield uri.replace("file:///", "file://localhost/")
                yield uri.replace("file:///", "file://LOCALHOST/")
                if os.name == "nt":
                    yield "\\\\?\\" + str(path)

            for value in aliases(inside):
                with self.subTest(inside=value):
                    self.assertEqual(_file_under(value, root, "mermaid")[0], inside)
            for value in aliases(outside):
                with self.subTest(outside=value), self.assertRaises(AssertionError):
                    _file_under(value, root, "mermaid")

    def test_local_audit_paths_preserve_native_paths_and_decode_file_urls_once(self):
        native = Path.cwd() / "workflow %20 + 反馈" / "audit.json"
        uri = native.as_uri()
        for value in (str(native), uri, uri.replace("file:///", "file://localhost/"), uri.replace("file:", "FILE:")):
            self.assertEqual(_local_path(value, "test"), native)
        for value in ("file://remote/audit.json", "https://example.org/audit.json",
                      "file://localhost@remote/audit.json", "file://localhost:90/audit.json"):
            with self.assertRaises(AssertionError):
                _local_path(value, "test")

    def test_windows_drive_letters_are_not_uri_schemes(self):
        for value in (r"C:\Loom Pair\结果 %20 #1.md", r"\\?\C:\Loom Pair\结果 %20 #1.md",
                      "d:/Loom/pair+1.md", "e:/Loom/标签/100%25.md"):
            with self.subTest(value=value):
                self.assertEqual(_local_path(value, "mermaid"), Path(value))

    def test_audit_urls_round_trip_reserved_characters_without_double_decoding(self):
        with tempfile.TemporaryDirectory(prefix="loom pair ") as folder:
            root = Path(folder).resolve(strict=True)
            for name in ("进度 + #1 %2F.md", "literal%20space.md", "%23not-a-fragment.md", "100%25.md"):
                report = root / name
                report.write_bytes(name.encode("utf-8"))
                uri = report.as_uri()
                for value in (str(report), uri, uri.replace("file:///", "file://localhost/")):
                    with self.subTest(value=value):
                        self.assertEqual(_file_under(value, root, "html"), (report, name.encode("utf-8")))

    def test_remote_devices_and_ambiguous_audit_urls_are_rejected_before_open(self):
        for value in (r"\\server\share\x", r"\\?\UNC\server\share\x", "//server/share/x",
                      "file:////server/share/x", "file://remote/report", "file:relative",
                      "file:///report?alt=1", "file:///report#preview",
                      "file://localhost/report?alt=1", "file://localhost/report#preview"):
            with self.subTest(value=value), self.assertRaises(AssertionError):
                _local_path(value, "analysis")

    def test_step_containment_rejects_encoded_parent_and_same_prefix_sibling(self):
        with tempfile.TemporaryDirectory(prefix="loom pair ") as folder:
            root = Path(folder).resolve(strict=True)
            step = root / "step-0001-run"
            sibling = root / "step-0001-run-copy"
            step.mkdir()
            sibling.mkdir()
            outside = sibling / "workflow.json"
            outside.write_bytes(b"{}")
            escaped = f"{step.as_uri()}/%2e%2e/{sibling.name}/{outside.name}"
            for value in (str(outside), outside.as_uri(), escaped, escaped.replace("%2e", "%2E"),
                          step.as_uri(), str(step / "missing.json")):
                with self.subTest(value=value), self.assertRaises(AssertionError):
                    _file_under(value, step, "workflow")

    def setUp(self):
        self.payload = dict(status="blocked", can_resume=True, fresh_instance_required=False,
                            current_step_kind="WaitResume", skill_hint="Review",
                            required_inputs=["answer"], context_fields=[], projection_contract={})

    def wire(self):
        event = json.dumps(dict(type="boundary", timestampUtc="2026-01-01T00:00:00Z", payload=self.payload))
        return f"<so_property>\n{event}\n</so_property>\n".encode()

    def test_module_envelope_and_exit(self):
        wire = self.wire()
        self.assertEqual(decode(wire, "skill", 3, "blocked", "run")[0]["payload"], self.payload)
        for mutated, code in [(wire, 0), (wire, 2), (wire.replace(b"so_property", b"ao_property"), 3),
                              (wire + wire, 3), (wire.splitlines()[1], 3)]:
            with self.assertRaises(ValueError):
                decode(mutated, "skill", code, "blocked", "run")

    def test_status_is_successful_even_when_agent_is_waiting(self):
        wire = self.wire().replace(b"so_property", b"ao_property")
        decode(wire, "agent", 0, "blocked", "status")
        for changed, code in [(wire, 3), (wire.replace(b"timestampUtc", b"ts"), 0),
                              (wire.replace(b"WaitResume", b"waitResume"), 0)]:
            with self.assertRaises(ValueError):
                decode(changed, "agent", code, "blocked", "status")

    def test_failed_workflow_is_distinct_from_failed_query(self):
        self.payload = dict(status="failed", diagnostic=dict(code="COMMAND_FAILED", field=None,
                                                             expected=None, actual=None))
        error = self.wire().replace(b'"boundary"', b'"error"')
        status = error.replace(b'"error"', b'"status"')
        decode(status, "skill", 0, "failed", "status")
        decode(error, "skill", 2, "failed", "status", invocation_failed=True)
        agent = error.replace(b"so_property", b"ao_property")
        decode(agent, "agent", 0, "failed", "status")
        with self.assertRaises(ValueError):
            decode(agent, "agent", 2, "failed", "status")
        with self.assertRaises(ValueError):
            decode(error, "skill", 0, "failed", "status", invocation_failed=True)
        with self.assertRaises(ValueError):
            decode(status, "skill", 2, "failed", "status")

    def test_error_must_have_ordered_diagnostic_with_explicit_nulls(self):
        self.payload = dict(status="failed", diagnostic=dict(code="COMMAND_FAILED", field=None,
                                                             expected=None, actual=None))
        def error():
            return self.wire().replace(b'"boundary"', b'"error"')
        decode(error(), "skill", 2, "failed", "resume")
        del self.payload["diagnostic"]["actual"]
        with self.assertRaises(ValueError):
            decode(error(), "skill", 2, "failed", "resume")

    def test_active_events_must_precede_the_boundary(self):
        active = self.wire().replace(b'"boundary"', b'"progress"').replace(b'"blocked"', b'"active"')
        value = decode(active * 4 + self.wire(), "skill", 3, "blocked", "resume")
        self.assertEqual(len(value), 5)
        with self.assertRaises(ValueError):
            decode(self.wire() + active, "skill", 3, "blocked", "resume")

    def test_missing_keys_and_types(self):
        for key in list(self.payload):
            original = self.payload.pop(key)
            with self.subTest(key=key), self.assertRaises(ValueError):
                decode(self.wire(), "skill", 3, "blocked", "run")
            self.payload[key] = original
        self.payload["can_resume"] = 1
        with self.assertRaises(ValueError):
            decode(self.wire(), "skill", 3, "blocked", "run")
        self.assertFalse(same({"field": True}, {"field": 1}))
        self.assertFalse(same({"reason": None}, {}))

    def test_replay_must_not_regenerate(self):
        with self.assertRaises(ValueError):
            check_replay(self.wire(), self.wire().replace(b"00:00:00", b"00:00:01"))

    def test_cancellation_is_bound_to_wait_and_instance(self):
        signal = dict(instanceId="wf", transitionId="second", signalId="wf:w", waitId="w",
                      requestedAtUtc="2026-01-01T00:00:00Z", cancellationRequested=True,
                      lateResultsIgnored=True, reason="fanout_completed")
        state = dict(instanceId="wf", fanoutCancellationSignals=[signal])
        cancellations([signal.copy()], {"second": "w"}, state)
        for changed in ({"signalId": "other:w"}, {"waitId": "other"}, {"lateResultsIgnored": False},
                        {"reason": "other"}, {"cancellationRequested": False}):
            with self.subTest(changed=changed), self.assertRaises(ValueError):
                cancellations([{**signal, **changed}], {"second": "w"}, state)


    def test_pending_waits_are_checked_against_disk_before_normalization(self):
        state = {"activeWaitGroups": [
            {"transitionId": "first", "entries": [{"waitId": "host-a", "completed": False}]},
            {"transitionId": "second", "entries": [{"waitId": "host-b", "completed": False}]},
        ]}
        payload = {"transition_id": "first", "wait_id": "host-a", "pending_waits": [
            {"transition_id": "first", "wait_id": "host-a"},
            {"transition_id": "second", "wait_id": "host-b"},
        ]}
        verify_pending_waits(payload, state)
        self.assertEqual(payload["wait_id"], "<wait:first>")
        self.assertEqual(payload["pending_waits"], [
            {"transition_id": "first", "wait_id": "<wait:first>"},
            {"transition_id": "second", "wait_id": "<wait:second>"},
        ])
        self.assertEqual(payload["transition_id"], "first")

    def test_pending_wait_validation_rejects_drift_before_normalization(self):
        state = {"activeWaitGroups": [{"transitionId": "first", "entries": [
            {"waitId": "persisted", "completed": False}]}]}
        good = {"transition_id": "first", "wait_id": "persisted", "pending_waits": [
            {"transition_id": "first", "wait_id": "persisted"}]}
        variants = [
            {**good, "wait_id": "other"},
            {**good, "transition_id": "other"},
            {**good, "pending_waits": []},
            {**good, "pending_waits": [{"transition_id": "first", "wait_id": "other"}]},
            {**good, "pending_waits": [{"transition_id": "first", "wait_id": "persisted", "extra": 1}]},
        ]
        for payload in variants:
            with self.subTest(payload=payload), self.assertRaises(ValueError):
                verify_pending_waits(payload, state)

    def test_no_pending_wait_is_explicitly_null_and_empty(self):
        payload = {"transition_id": None, "wait_id": None, "pending_waits": []}
        verify_pending_waits(payload, {"activeWaitGroups": [
            {"transitionId": "done", "entries": [{"waitId": "old", "completed": True}]}]})
        with self.assertRaises(ValueError):
            verify_pending_waits({**payload, "wait_id": "old"}, {"activeWaitGroups": []})


if __name__ == "__main__":
    unittest.main()
