from __future__ import annotations

import hashlib
import json
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path
from unittest.mock import patch
from xml.etree import ElementTree

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import PublicationResume


def write_package(path: Path, package_id: str, version: str, license_kind: str, root_license: bytes) -> None:
    rid = None
    if package_id.startswith("Techne.Loom.Runtime.Rust."):
        rid = package_id.removeprefix("Techne.Loom.Runtime.Rust.")
    if license_kind == "file":
        nuspec = PublicationResume.RustCandidate.nuspec(package_id, version, "fixture")
        files = {"LICENSE": root_license, f"tools/{rid}/LICENSE": root_license}
    else:
        root = ElementTree.Element("package")
        metadata = ElementTree.SubElement(root, "metadata")
        for name, value in (("id", package_id), ("version", version), ("licenseUrl", "https://licenses.nuget.org/MIT")):
            ElementTree.SubElement(metadata, name).text = value
        node = ElementTree.SubElement(metadata, "license", {"type": "expression"})
        node.text = "MIT"
        nuspec = ElementTree.tostring(root, encoding="utf-8", xml_declaration=True)
        files = {"lib/net9.0/Techne.Loom.Abstractions.dll": b"sdk"} if package_id == "Techne.Loom.Abstractions" else {}
    path.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED) as archive:
        archive.writestr("[Content_Types].xml", PublicationResume.RustCandidate.content_types(package_id, files))
        archive.writestr("_rels/.rels", PublicationResume.RustCandidate.root_relationships(package_id))
        archive.writestr(f"{package_id}.nuspec", nuspec)
        for name, data in files.items():
            archive.writestr(name, data)
    path.with_name(path.name + ".sha512").write_text(
        PublicationResume.RustCandidate.sha512_sidecar(path.read_bytes()), encoding="ascii")


def rewrite_package(path: Path, files: dict[str, bytes], package_id: str, nuspec: bytes) -> None:
    files = {key: data for key, data in files.items()
             if key not in ("[Content_Types].xml", "_rels/.rels", f"{package_id}.nuspec")}
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED) as archive:
        archive.writestr("[Content_Types].xml", PublicationResume.RustCandidate.content_types(package_id, files))
        archive.writestr("_rels/.rels", PublicationResume.RustCandidate.root_relationships(package_id))
        archive.writestr(f"{package_id}.nuspec", nuspec)
        for name, data in files.items():
            archive.writestr(name, data)
    path.with_name(path.name + ".sha512").write_text(
        PublicationResume.RustCandidate.sha512_sidecar(path.read_bytes()), encoding="ascii")


class PublicationResumeTests(unittest.TestCase):
    def setUp(self) -> None:
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        (self.root / "LICENSE").write_bytes(b"MIT License fixture\n")
        self.original_root = PublicationResume.RustCandidate.REPOSITORY_ROOT
        PublicationResume.RustCandidate.REPOSITORY_ROOT = self.root
        self.packages = self.root / "packages"
        self.version = "0.5.16-beta"
        ids = (*PublicationResume.RustCandidate.ACTIVE_RUNTIME_IDS,
               *PublicationResume.RustCandidate.RUST_RUNTIME_IDS,
               PublicationResume.RustCandidate.LIBRARY_ID)
        paths = []
        for package_id in ids:
            kind = "file" if package_id in PublicationResume.RustCandidate.RUST_RUNTIME_IDS else "expression"
            path = self.packages / f"{package_id}.{self.version}.nupkg"
            write_package(path, package_id, self.version, kind, (self.root / "LICENSE").read_bytes())
            paths.append(path)
        self.paths = paths
        self.validate_patch = patch.object(PublicationResume.RustCandidate, "validate", return_value=paths)
        self.validate_patch.start()
        self.addCleanup(self.validate_patch.stop)
        self.addCleanup(self._restore_root)

    def _restore_root(self) -> None:
        PublicationResume.RustCandidate.REPOSITORY_ROOT = self.original_root
        self.temp.cleanup()

    def test_gate_preserves_original_manifest_on_mixed_upload(self):
        import PublicationGate
        manifest = self.candidate()
        source = self.root / "frozen.json"
        PublicationResume.write_manifest(source, manifest)
        evidence = self.root / "proof"
        accepted = manifest["packages"][0]["candidate_file"]
        def provider(row, local, attempted, staged_fetch):
            def fetch(url, limit):
                if local.name != accepted:
                    return None
                if url.endswith(".nupkg"):
                    return local.read_bytes()
                return json.dumps({"catalogEntry": {"id": row["package_id"], "version": row["version"],
                    "packageHashAlgorithm": "SHA512", "packageHash": row["candidate_sha512"]}}).encode()
            return observe(row, local, attempted, fetch)
        observe = PublicationGate.observe
        argv = ["PublicationGate", "--manifest", str(source), "--packages", str(self.packages),
                "--commit", "a" * 40, "--version", self.version, "--evidence", str(evidence)]
        with patch.object(PublicationGate, "observe", side_effect=provider), patch.object(sys, "argv", argv):
            PublicationGate.main()
        missing = (evidence / "missing.txt").read_text().splitlines()
        self.assertEqual(len(missing), 16)
        self.assertNotIn(accepted, missing)

    def candidate(self) -> dict:
        return PublicationResume.create_candidate_manifest(self.packages, self.version, "a" * 40)

    def observations(self, candidate: dict, states: dict[str, str] | None = None) -> list[dict]:
        states = states or {}
        output = []
        evidence_root = self.root / "evidence"
        evidence_root.mkdir(exist_ok=True)
        for record in candidate["packages"]:
            package_id = record["package_id"]
            state = states.get(package_id, "accepted")
            proof = {"package_id": package_id, "version": self.version, "state": state,
                     "provider": "nuget"}
            observation = {"package_id": package_id, "version": self.version, "state": state,
                           "provider": "nuget", "observed_at": "2026-12-29T01:00:00Z"}
            if state == "accepted":
                proof.update(package_hash=record["candidate_sha512"],
                             download_sha512=record["candidate_sha512"], content_matches_candidate=True)
                observation.update(package_hash=record["candidate_sha512"],
                                   download_sha512=record["candidate_sha512"], content_matches_candidate=True)
            elif state == "confirmed_missing":
                proof.update(registration_status=404, package_status=404, attempt_state="never_submitted")
                observation.update(registration_status=404, package_status=404, attempt_state="never_submitted")
            else:
                observation["reason"] = f"fixture {state}"
            proof_file = evidence_root / f"{package_id}.json"
            proof_file.write_text(json.dumps(proof, sort_keys=True), encoding="utf-8")
            observation["evidence_file"] = proof_file.name
            observation["evidence_sha256"] = hashlib.sha256(proof_file.read_bytes()).hexdigest()
            output.append(observation)
        return output

    def test_candidate_freezes_exact_17_identities_and_license_metadata(self) -> None:
        candidate = self.candidate()
        self.assertEqual(candidate["package_count"], 17)
        self.assertEqual(len(candidate["packages"]), 17)
        self.assertEqual(len(candidate["candidate_manifest_sha256"]), 64)

    def test_rejects_incorrect_rust_license_bytes(self) -> None:
        path = next(path for path in self.paths if ".Rust." in path.name)
        package_id, version, files = PublicationResume.RustCandidate.read_package_identity(path)
        rid = package_id.removeprefix("Techne.Loom.Runtime.Rust.")
        files["LICENSE"] = b"different\n"
        files[f"tools/{rid}/LICENSE"] = b"different\n"
        rewrite_package(path, files, package_id,
                        PublicationResume.RustCandidate.nuspec(package_id, version, "fixture"))
        with self.assertRaisesRegex(ValueError, "LICENSE files differ"):
            self.candidate()

    def test_rejects_incorrect_dotnet_license_url_and_license_expression(self) -> None:
        path = next(path for path in self.paths if path.name.startswith("Techne.Loom.Runtime.win-x64."))
        package_id, version, files = PublicationResume.RustCandidate.read_package_identity(path)
        root = ElementTree.Element("package")
        metadata = ElementTree.SubElement(root, "metadata")
        for name, value in (("id", package_id), ("version", version),
                            ("licenseUrl", "https://wrong.example/license")):
            ElementTree.SubElement(metadata, name).text = value
        license_node = ElementTree.SubElement(metadata, "license", {"type": "file"})
        license_node.text = "MIT"
        rewrite_package(path, files, package_id,
                        ElementTree.tostring(root, encoding="utf-8", xml_declaration=True))
        with self.assertRaisesRegex(ValueError, "wrong or missing licenseUrl"):
            self.candidate()
        root.find("./metadata/licenseUrl").text = "https://licenses.nuget.org/MIT"
        package_id, version, files = PublicationResume.RustCandidate.read_package_identity(path)
        rewrite_package(path, files, package_id,
                        ElementTree.tostring(root, encoding="utf-8", xml_declaration=True))
        with self.assertRaisesRegex(ValueError, "must declare SPDX expression MIT"):
            self.candidate()

    def test_all_accepted_is_complete_and_confirmed_missing_is_only_recoverable_case(self) -> None:
        candidate = self.candidate()
        accepted = PublicationResume.build_decision_manifest(candidate, self.observations(candidate), self.root / "evidence")
        self.assertEqual(accepted["status"], "complete")
        missing_id = candidate["packages"][0]["package_id"]
        observations = self.observations(candidate, {missing_id: "confirmed_missing"})
        decision = PublicationResume.build_decision_manifest(candidate, observations, self.root / "evidence")
        self.assertEqual(decision["status"], "ready_to_resume")
        self.assertEqual(decision["recoverable_package_ids"], [missing_id])

    def test_pending_and_conflict_block_recovery_even_when_another_package_is_missing(self) -> None:
        candidate = self.candidate()
        ids = [item["package_id"] for item in candidate["packages"]]
        for blocked_state in ("pending", "conflict"):
            states = {ids[0]: "confirmed_missing", ids[1]: blocked_state}
            decision = PublicationResume.build_decision_manifest(
                candidate, self.observations(candidate, states), self.root / "evidence")
            self.assertEqual(decision["status"], "blocked")
            self.assertEqual(decision["recoverable_package_ids"], [])

    def test_hash_version_identity_and_candidate_manifest_drift_block(self) -> None:
        candidate = self.candidate()
        observations = self.observations(candidate)
        observations[0]["download_sha512"] = "bad"
        decision = PublicationResume.build_decision_manifest(candidate, observations, self.root / "evidence")
        self.assertEqual(decision["status"], "blocked")
        self.assertTrue(any(item["state"] == "conflict" for item in decision["packages"]))
        changed = dict(candidate)
        changed["commit"] = "b" * 40
        with self.assertRaisesRegex(ValueError, "manifest digest"):
            PublicationResume.build_decision_manifest(changed, self.observations(candidate), self.root / "evidence")

    def test_decision_manifest_writer_refuses_overwrite(self) -> None:
        target = self.root / "manifest.json"
        PublicationResume.write_manifest(target, {"status": "ready_to_resume"})
        with self.assertRaises(FileExistsError):
            PublicationResume.write_manifest(target, {"status": "complete"})


if __name__ == "__main__":
    unittest.main()
