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
from unittest.mock import patch
from urllib.error import HTTPError
from PublicationGate import observe, observe_all, prior_attempts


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

    def test_stable_recovery_uses_only_stable_attempts(self):
        manifest = {"version": "1.2.3", "packages": [{"candidate_file": "a"}, {"candidate_file": "b"}],
                    "candidate_manifest_sha256": "frozen"}
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            for channel, sent in (("beta", "a"), ("stable", "b")):
                folder = root / f"{channel}-attempt-1"
                (folder / "preflight").mkdir(parents=True)
                (folder / "preflight/decision.json").write_text(json.dumps(manifest))
                (folder / "attempted.txt").write_text(sent)
                expected = {"a", "b"} if channel == "beta" else {"b"}
                self.assertEqual(prior_attempts(root, 2, manifest), expected)

    def test_missing_attempt_evidence_blocks_uncertain_writes_and_drift(self):
        manifest = {"version": "0.1.0-beta", "packages": [{"candidate_file": n} for n in ("first", "second")],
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

    def test_exact_download_precedes_registration(self):
        visited = []
        observe(self.row, self.local, True, lambda url, limit: visited.append(url))
        self.assertTrue(visited[0].endswith("/test/0.1.0-beta/test.0.1.0-beta.nupkg"))
        self.assertIn("registration5", visited[1])

    @patch("time.sleep")
    def test_delayed_catalog_does_not_redownload_or_recheck_ready_rows(self, sleep):
        rows = [dict(self.row, package_id=name, candidate_file=name + ".nupkg") for name in ("late", "ready")]
        data = package(signed=True)
        for row in rows:
            (self.local.parent / row["candidate_file"]).write_bytes(self.local.read_bytes())
        seen = []
        def fetch(url, limit):
            seen.append(url)
            if url.endswith(".nupkg"):
                return data
            name = "late" if "/late/" in url else "ready"
            catalog = dict(id=name, version=self.row["version"], packageHashAlgorithm="SHA512",
                           packageHash=base64.b64encode(hashlib.sha512(data).digest()).decode())
            if name == "ready":
                return json.dumps(dict(catalogEntry=catalog)).encode()
            if "/catalog0/" in url:
                return None if seen.count(url) == 1 else json.dumps(catalog).encode()
            return None if seen.count(url) == 1 else b'{"catalogEntry":"https://api.nuget.org/v3/catalog0/late/a.json"}'
        result = observe_all(rows, self.local.parent, set(), True, 60, fetch=fetch)
        self.assertEqual([(r["package_id"], r["state"]) for r in result], [("late", "accepted"), ("ready", "accepted")])
        self.assertEqual(sum(url.endswith(".nupkg") for url in seen), 2)
        self.assertEqual(sum("/ready/" in url for url in seen), 2)
        self.assertEqual(sleep.call_count, 2)

    def test_incomplete_probes_never_authorize_repush(self):
        row = dict(self.row, candidate_file=self.local.name)
        for failure in (None, TimeoutError(), HTTPError("url", 503, "pending", {}, None)):
            with self.subTest(failure=failure):
                def fetch(url, limit):
                    if failure:
                        raise failure
                    return None
                result = observe_all([row], self.local.parent, {self.local.name}, False, 0, fetch=fetch)
                self.assertEqual(result[0]["state"], "pending")

    def test_denied_or_redirected_download_stops(self):
        row = dict(self.row, candidate_file=self.local.name)
        for code in (302, 403, 429):
            with self.subTest(code=code), self.assertRaises(HTTPError):
                def fetch(url, limit):
                    raise HTTPError(url, code, "refused", {}, None)
                observe_all([row], self.local.parent, set(), True, 60, fetch=fetch)

    def test_registration_lag_blocks(self):
        observation = observe(self.row, self.local, False, lambda url, limit: package() if url.endswith(".nupkg") else None)
        self.assertEqual(observation["state"], "pending")


if __name__ == "__main__":
    unittest.main()
