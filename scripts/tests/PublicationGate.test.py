"""Offline NuGet registration, package signing and interruption tests."""
import base64
import hashlib
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest
import zipfile

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from PublicationGate import observe, prior_attempts


def package(body=b"candidate", signed=False):
    data = io.BytesIO()
    with zipfile.ZipFile(data, "w") as archive:
        archive.writestr("tools/loom", body)
        if signed:
            archive.writestr(".signature.p7s", b"fixture-only")
    return data.getvalue()


class GateTests(unittest.TestCase):
    def setUp(self):
        root = tempfile.TemporaryDirectory()
        self.addCleanup(root.cleanup)
        self.local = Path(root.name) / "test.nupkg"
        self.local.write_bytes(package())
        self.row = dict(package_id="test", version="0.1.0-beta", candidate_size_bytes=self.local.stat().st_size)

    def probe(self, data=None, attempted=False, wrong_hash=False):
        def fetch(url, limit):
            if data is None:
                return None
            if url.endswith(".nupkg"):
                return data
            entry = {"id": "test", "version": self.row["version"], "packageHashAlgorithm": "SHA512",
                     "packageHash": "invalid" if wrong_hash else base64.b64encode(hashlib.sha512(data).digest()).decode()}
            return json.dumps({"catalogEntry": entry}).encode()
        return observe(self.row, self.local, attempted, fetch)["state"]

    def test_two_absences_allow_only_never_attempted_uploads(self):
        self.assertEqual(self.probe(), "confirmed_missing")
        self.assertEqual(self.probe(attempted=True), "pending")

    def test_nuget_signing_preserves_candidate_content(self):
        self.assertEqual(self.probe(package(signed=True)), "accepted")
        self.assertEqual(self.probe(package(b"other", signed=True)), "conflict")
        self.assertEqual(self.probe(package(signed=True), wrong_hash=True), "conflict")

    def test_missing_attempt_evidence_blocks_uncertain_writes_and_drift(self):
        manifest = {"packages": [{"candidate_file": n} for n in ("first", "second")],
                    "candidate_manifest_sha256": "same"}
        root = self.local.parent
        self.assertEqual(prior_attempts(root, 1, manifest), set())
        self.assertEqual(prior_attempts(root, 2, manifest), {"first", "second"})
        attempt = root / "beta-attempt-1"
        (attempt / "preflight").mkdir(parents=True)
        (attempt / "preflight/decision.json").write_text(json.dumps(manifest))
        (attempt / "attempted.txt").write_text("first\n")
        self.assertEqual(prior_attempts(root, 2, manifest), {"first"})
        manifest["candidate_manifest_sha256"] = "different"
        with self.assertRaises(ValueError):
            prior_attempts(root, 2, manifest)

    def test_registration_lag_blocks(self):
        observation = observe(self.row, self.local, False, lambda url, limit: package() if url.endswith(".nupkg") else None)
        self.assertEqual(observation["state"], "pending")


if __name__ == "__main__":
    unittest.main()
