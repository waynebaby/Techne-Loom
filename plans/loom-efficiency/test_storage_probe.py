from __future__ import annotations

import hashlib
import json
import tempfile
import unittest
import zipfile
from pathlib import Path

import storage_probe


def make_archive(path: Path) -> None:
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED) as archive:
        for runtime in ("dotnet", "rust"):
            root = f"subtitle/{runtime}/valid/"
            for step in range(2):
                directory = f"{root}audit/wf-run/step-{step:04d}-boundary/"
                archive.writestr(directory + "workflow.analysis.json", b'{"analysis":true}\n')
                archive.writestr(directory + "workflow.dataflow.json", b'{"dataflow":true}\n')
            archive.writestr(root + "run.json", b'{"status":"waitingExternal","version":2}\n')
            archive.writestr(root + "run.json.events.jsonl", b'{"event":"wait"}\n')
            archive.writestr(root + "run.json.operations.jsonl", b'{"op":"start"}\n')


class StorageProbeTests(unittest.TestCase):
    def test_historical_groups_and_synthetic_reuse_are_reported_separately(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            archive = root / "artifact.zip"
            make_archive(archive)
            original_digest = hashlib.sha256(archive.read_bytes()).hexdigest()
            report = storage_probe.probe(archive, scales=(1, 10))
            self.assertEqual(report["source_sha256"], original_digest)
            self.assertTrue(report["original_state_immutable"])
            for runtime in ("dotnet", "rust"):
                groups = report["historical_real_run"][runtime]["groups"]
                self.assertEqual(groups["audit/workflow.analysis.json"]["file_count"], 2)
                self.assertEqual(groups["audit/workflow.analysis.json"]["unique_content_count"], 1)
                self.assertEqual(groups["operation_ledger"]["file_count"], 1)
                analysis = report["synthetic_replay_experiment"][runtime]["workflow.analysis.json"]
                self.assertEqual([row["repetitions"] for row in analysis], [1, 10])
                for row in analysis:
                    direct = row["direct_copy"]
                    reuse = row["digest_reuse_experiment"]
                    self.assertTrue(direct["paths_visible_before_recovery"])
                    self.assertFalse(reuse["paths_visible_before_recovery"])
                    self.assertTrue(reuse["paths_visible_after_recovery"])
                    self.assertTrue(reuse["ordinary_files_without_aliases"])
                    self.assertTrue(reuse["readback_digest_valid"])
            self.assertEqual(hashlib.sha256(archive.read_bytes()).hexdigest(), original_digest)

    def test_rejects_unsafe_artifact_path(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            archive = Path(temporary) / "unsafe.zip"
            with zipfile.ZipFile(archive, "w") as output:
                output.writestr("../escape", b"no")
            with self.assertRaisesRegex(ValueError, "unsafe artifact path"):
                storage_probe.probe(archive, scales=(1,))

    def test_reference_replay_requires_json_sample(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            with self.assertRaises(json.JSONDecodeError):
                storage_probe.replay_experiment(b"not-json", 1, Path(temporary))


if __name__ == "__main__":
    unittest.main()
