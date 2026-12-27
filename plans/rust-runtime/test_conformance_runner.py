import json
import tempfile
import unittest
from pathlib import Path

from conformance_runner import CaseError, run_case

class RunnerTests(unittest.TestCase):
    def test_runs_real_apphost_and_saves_state_and_streams(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            workspace = root / "workspace"
            case_dir = root / "case"
            artifacts = root / "artifacts"
            workspace.mkdir()
            case_dir.mkdir()
            apphost = root / "loom"
            apphost.write_text(
                "#!/usr/bin/env python3\n"
                "import pathlib, sys\n"
                "pathlib.Path(sys.argv[1]).write_text('updated', encoding='utf-8')\n"
                "print('apphost ran')\n"
                "print('diagnostic', file=sys.stderr)\n",
                encoding="utf-8",
            )
            apphost.chmod(0o755)
            case = {
                "schema_version": "loom-conformance-case.v1",
                "id": "T-01",
                "status": "executable",
                "execution": {
                    "observe_paths": ["state.json"],
                    "operations": [{"argv": ["{apphost}", "{workspace}/state.json"], "expected": {"exit_code": 0, "stdout": "apphost ran\n", "stderr": "diagnostic\n"}}],
                },
            }
            case_path = case_dir / "case.json"
            case_path.write_text(json.dumps(case), encoding="utf-8")
            evidence_path = run_case(case_path, workspace, artifacts, apphost)
            evidence = json.loads(evidence_path.read_text(encoding="utf-8"))
            op = evidence["operations"][0]
            self.assertEqual(op["exit_code"], 0)
            self.assertIsNone(op["state_before"]["state.json"]["sha256"])
            self.assertIsNotNone(op["state_after"]["state.json"]["sha256"])
            self.assertEqual((evidence_path.parent / op["stdout_file"]).read_text(), "apphost ran\n")
            self.assertEqual((evidence_path.parent / op["stderr_file"]).read_text(), "diagnostic\n")
            with self.assertRaises(CaseError):
                run_case(case_path, workspace, artifacts, apphost)

    def test_refuses_inventory_only_case(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            case_path = root / "case.json"
            case_path.write_text(json.dumps({"schema_version":"loom-conformance-case.v1","id":"D01","status":"inventory-only"}), encoding="utf-8")
            apphost = root / "loom"
            apphost.write_text("#!/bin/sh\nexit 0\n", encoding="utf-8")
            apphost.chmod(0o755)
            with self.assertRaisesRegex(CaseError, "inventory-only"):
                run_case(case_path, root / "workspace", root / "artifacts", apphost)

    def test_expected_mismatch_is_recorded_and_fails(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            workspace = root / "workspace"
            case_dir = root / "case"
            workspace.mkdir(); case_dir.mkdir()
            apphost = root / "loom"
            apphost.write_text("#!/bin/sh\nprintf actual\n", encoding="utf-8")
            apphost.chmod(0o755)
            case_path = case_dir / "case.json"
            case_path.write_text(json.dumps({"schema_version":"loom-conformance-case.v1","id":"T-02","status":"executable","execution":{"operations":[{"argv":["{apphost}"],"expected":{"exit_code":0,"stdout":"expected\n","stderr":""}}]}}), encoding="utf-8")
            with self.assertRaisesRegex(CaseError, "differs from pinned baseline"):
                run_case(case_path, workspace, root / "artifacts", apphost)
            evidence = json.loads((root / "artifacts/T-02/evidence.json").read_text(encoding="utf-8"))
            self.assertEqual(evidence["operations"][0]["mismatches"], ["stdout"])

if __name__ == "__main__":
    unittest.main()
