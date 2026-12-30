#!/usr/bin/env python3

from __future__ import annotations

import importlib.util
import json
import struct
import sys
import tempfile
import unittest
import zipfile
from pathlib import Path


MODULE_PATH = Path(__file__).parents[1] / "RustCandidate.py"
SPEC = importlib.util.spec_from_file_location("rust_candidate", MODULE_PATH)
MODULE = importlib.util.module_from_spec(SPEC)
assert SPEC.loader is not None
sys.modules[SPEC.name] = MODULE
SPEC.loader.exec_module(MODULE)


def managed_fixture(rid: str) -> bytes:
    target = ".NETCoreApp,Version=v9.0/" + rid
    deps = {"runtimeTarget": {"name": target}, "targets": {target: {"Techne.Loom/1.0": {}}}}
    engine = ("techne_loom_script_engine.dll" if rid.startswith("win-") else
              "libtechne_loom_script_engine.dylib" if rid.startswith("osx-") else
              "libtechne_loom_script_engine.so")
    binary = bytearray(bytes(8) + MODULE.BUNDLE_MARKER)
    header = struct.pack("<III", 6, 0, 4) + b"\x01x" + bytes(40)
    for name, data in [("Techne.Loom.deps.json", json.dumps(deps).encode()),
                       ("Techne.Loom.dll", b"host"), ("System.Private.CoreLib.dll", b"core"), (engine, b"lua")]:
        header += struct.pack("<QQQBB", len(binary), len(data), 0, 0, len(name)) + name.encode()
        binary.extend(data)
    binary[:8] = struct.pack("<Q", len(binary))
    return bytes(binary + header)


def write_nupkg(path: Path, package_id: str, version: str, files: dict[str, bytes]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_DEFLATED) as archive:
        archive.writestr("[Content_Types].xml", b'<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="nuspec" ContentType="application/octet"/></Types>')
        archive.writestr("_rels/.rels", MODULE.root_relationships(package_id))
        archive.writestr(f"{package_id}.nuspec", MODULE.nuspec(package_id, version, "test package"))
        for name, data in files.items():
            archive.writestr(name, data)
    MODULE.sidecar_path(path).write_text(MODULE.sha512_sidecar(path.read_bytes()), encoding="ascii")


class RustCandidateTests(unittest.TestCase):
    def setUp(self) -> None:
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        self.output = self.root / "packages"
        self.version = "0.5.14-beta"
        self.original_root = MODULE.REPOSITORY_ROOT
        MODULE.REPOSITORY_ROOT = self.root
        (self.root / "src/rust").mkdir(parents=True)
        (self.root / "src/rust/loom-guide.md").write_text("# Rust Loom guide\n", encoding="utf-8")
        (self.root / "src/rust/workflow-contracts.md").write_text("# Contracts\n", encoding="utf-8")
        (self.root / "src/rust/workflow-builder.lua").write_text("local function Build(input) return input.graph end\n", encoding="utf-8")
        (self.root / "src/rust/Cargo.lock").write_text(
            'version = 4\n\n[[package]]\nname = "demo-dep"\nversion = "1.2.3"\nsource = "registry+https://github.com/rust-lang/crates.io-index"\nchecksum = "' + "a" * 64 + '"\n',
            encoding="utf-8",
        )
        (self.root / "src/rust/THIRD-PARTY-NOTICES.md").write_text("Notices\n", encoding="utf-8")
        (self.root / "src/rust/THIRD-PARTY-LICENSES.txt").write_text("License texts\n", encoding="utf-8")
        (self.root / "LICENSE").write_text("MIT\n", encoding="utf-8")

    def tearDown(self) -> None:
        MODULE.REPOSITORY_ROOT = self.original_root
        self.temp.cleanup()

    def add_rust_packages(self) -> None:
        binary = self.root / "loom"
        binary.write_bytes(b"candidate apphost")
        for rid in MODULE.RIDS:
            MODULE.pack(rid, self.version, binary, self.output)

    def add_dotnet_packages(self) -> None:
        for package_id in MODULE.ACTIVE_RUNTIME_IDS:
            rid = package_id.removeprefix("Techne.Loom.Runtime.")
            binary = managed_fixture(rid)
            src = self.root / "src/rust"
            doc = MODULE.managed_sbom(package_id, self.version, rid, binary, (src / "Cargo.lock").read_bytes(),
                                      (src / "THIRD-PARTY-NOTICES.md").read_bytes())
            manifest = {
                "schema": "techne-loom-runtime-v1",
                "product": "loom",
                "package_id": package_id,
                "version": self.version,
                "rid": rid,
                "entrypoint": "loom.exe" if rid.startswith("win-") else "loom",
            }
            write_nupkg(
                MODULE.package_path(self.output, package_id, self.version),
                package_id,
                self.version,
                {
                    **{f"tools/{rid}/{name}": (MODULE.REPOSITORY_ROOT / "src/rust" / name).read_bytes()
                       for name in ("THIRD-PARTY-NOTICES.md", "THIRD-PARTY-LICENSES.txt", "Cargo.lock")},
                    f"tools/{rid}/runtime.json": (b"\xef\xbb\xbf" if rid == "win-x64" else b"") + json.dumps(manifest).encode(),
                    f"tools/{rid}/{manifest['entrypoint']}": binary,
                    f"tools/{rid}/sbom.spdx.json": json.dumps(doc).encode(),
                },
            )
        write_nupkg(
            MODULE.package_path(self.output, MODULE.LIBRARY_ID, self.version),
            MODULE.LIBRARY_ID,
            self.version,
            {"lib/net9.0/Techne.Loom.Abstractions.dll": b"contract"},
        )

    def test_managed_inventory_rejects_stale_or_truncated_bundle(self):
        self.add_dotnet_packages()
        name = "Techne.Loom.Runtime.linux-x64"
        _, _, files = MODULE.read_package_identity(MODULE.package_path(self.output, name, self.version))
        path = "tools/linux-x64/loom"
        files[path] = files[path].replace(b"lua", b"bad")
        with self.assertRaisesRegex(ValueError, "SBOM"):
            MODULE.validate_dotnet_runtime_metadata(name, self.version, files)
        with self.assertRaisesRegex(ValueError, "Truncated"):
            MODULE.bundle_entries(files[path][:-1])

    def test_windows_and_linux_packages_share_exact_license_bytes(self) -> None:
        canonical = b"MIT License\n\nCopyright holder\n"
        binary = self.root / "loom.exe"
        binary.write_bytes(b"candidate apphost")
        for rid, newline in (("win-x64", b"\r\n"), ("win-arm64", b"\r\n"), ("linux-x64", b"\n")):
            (self.root / "LICENSE").write_bytes(canonical.replace(b"\n", newline))
            package = MODULE.pack(rid, self.version, binary, self.output)
            MODULE.validate_sidecar(package)
            _, _, files = MODULE.read_package_identity(package)
            self.assertEqual(canonical, files["LICENSE"])
            self.assertEqual(canonical, files[f"tools/{rid}/LICENSE"])

    def test_release_commit_is_bound_to_rust_nuspec(self):
        binary = self.root / "loom"
        binary.write_bytes(b"candidate apphost")
        commit = "0123456789abcdef" * 2 + "01234567"
        for rid in ("linux-x64", "win-arm64", "osx-x64"):
            package = MODULE.pack(rid, self.version, binary, self.output, commit)
            MODULE.validate_sidecar(package)
            with zipfile.ZipFile(package) as archive:
                spec = MODULE.ElementTree.fromstring(archive.read(f"Techne.Loom.Runtime.Rust.{rid}.nuspec"))
            self.assertEqual(spec.find("metadata/repository").attrib, {
                "type": "git", "url": "https://github.com/waynebaby/Techne-Loom", "commit": commit,
            })

    def test_invalid_commit_creates_no_archive(self):
        binary = self.root / "loom"
        binary.write_bytes(b"candidate apphost")
        for invalid in ("", "abc1234", "0" * 41, "z" * 40):
            with self.subTest(commit=invalid), self.assertRaisesRegex(ValueError, "source commit"):
                MODULE.pack("linux-x64", self.version, binary, self.output, invalid)
            self.assertFalse(list(self.output.glob("*.nupkg*")))

    def test_local_and_historical_fixtures_do_not_claim_the_current_checkout(self):
        metadata = MODULE.nuspec("Techne.Loom.Runtime.Rust.linux-x64", self.version, "local")
        self.assertIsNone(MODULE.ElementTree.fromstring(metadata).find("metadata/repository"))

    def test_pack_creates_self_contained_candidate_files_and_sidecar(self) -> None:
        binary = self.root / "loom"
        binary.write_bytes(b"candidate apphost")
        package = MODULE.pack("linux-x64", self.version, binary, self.output)

        self.assertTrue(package.is_file())
        MODULE.validate_sidecar(package)
        _, version, files = MODULE.read_package_identity(package)
        self.assertEqual(self.version, version)
        guide = files["tools/linux-x64/docs/en/loom-guide.md"].decode()
        self.assertEqual(guide.splitlines().count(f"Version: {version}"), 1)
        self.assertIn("tools/linux-x64/docs/en/contracts/index.md", files)
        self.assertIn("tools/linux-x64/docs/en/contracts/workflow-builder.lua", files)
        self.assertEqual(json.loads(files["tools/linux-x64/runtime.json"])["cli_contract_version"], "candidate-v2")
        self.assertEqual(files["tools/linux-x64/LICENSE"], files["LICENSE"])
        self.assertEqual((self.root / "LICENSE").read_bytes().replace(b"\r\n", b"\n"), files["LICENSE"])
        spec = MODULE.ElementTree.fromstring(files["Techne.Loom.Runtime.Rust.linux-x64.nuspec"])
        license_file = spec.find("./metadata/license")
        self.assertEqual("file", license_file.get("type"))
        self.assertEqual("LICENSE", license_file.text)
        self.assertEqual("https://aka.ms/deprecateLicenseUrl", spec.findtext("./metadata/licenseUrl"))
        self.assertIn("tools/linux-x64/THIRD-PARTY-NOTICES.md", files)
        self.assertIn("tools/linux-x64/Cargo.lock", files)
        self.assertIn("tools/linux-x64/sbom.spdx.json", files)
        manifest = json.loads(files["tools/linux-x64/runtime.json"])
        self.assertEqual("rust", manifest["implementation"])
        self.assertEqual(self.version, manifest["version"])
        sbom = json.loads(files["tools/linux-x64/sbom.spdx.json"])
        self.assertIn("demo-dep", {item["name"] for item in sbom["packages"]})
        with zipfile.ZipFile(package) as archive:
            executable = archive.getinfo("tools/linux-x64/loom")
            self.assertEqual(0o100755, executable.external_attr >> 16)

    def test_validate_accepts_seventeen_real_packages_and_metadata(self) -> None:
        self.add_rust_packages()
        self.add_dotnet_packages()
        result = MODULE.validate(self.version, self.output)
        self.assertEqual(17, len(result))

    def test_apphost_must_match_sbom(self) -> None:
        self.add_rust_packages()
        path = MODULE.package_path(self.output, "Techne.Loom.Runtime.Rust.linux-x64", self.version)
        identity, version, files = MODULE.read_package_identity(path)
        files["tools/linux-x64/loom"] = b"changed"
        with self.assertRaisesRegex(ValueError, "SBOM does not match the apphost"):
            MODULE.validate_rust_metadata(identity, "linux-x64", version, files)

    def test_closure_artifacts_cover_every_package(self):
        self.add_rust_packages()
        self.add_dotnet_packages()
        records = self.root / "records"
        MODULE.write_evidence(MODULE.validate(self.version, self.output), records)
        data = json.loads((records / "packages.json").read_bytes())
        self.assertEqual(len(data), 17)
        self.assertEqual(len(list(records.glob("*.spdx.json"))), 17)
        sdk = next(record for record in data if record["package"].startswith(MODULE.LIBRARY_ID))
        doc = json.loads((records / sdk["sbom"]).read_bytes())
        self.assertEqual(doc["files"][0]["fileName"], "./lib/net9.0/Techne.Loom.Abstractions.dll")
        self.assertEqual([item["name"] for item in doc["packages"]], [MODULE.LIBRARY_ID])

    def test_validate_rejects_missing_package(self) -> None:
        self.add_rust_packages()
        self.add_dotnet_packages()
        (MODULE.package_path(self.output, MODULE.LIBRARY_ID, self.version)).unlink()
        with self.assertRaisesRegex(ValueError, "closure mismatch"):
            MODULE.validate(self.version, self.output)

    def test_validate_rejects_unexpected_extra_package(self) -> None:
        self.add_rust_packages()
        self.add_dotnet_packages()
        extra = self.output / "Unrelated.1.0.0.nupkg"
        write_nupkg(extra, "Unrelated", "1.0.0", {})
        with self.assertRaisesRegex(ValueError, "closure mismatch"):
            MODULE.validate(self.version, self.output)

    def test_dotnet_lua_package_must_include_dependency_notices(self) -> None:
        with self.assertRaisesRegex(ValueError, "THIRD-PARTY-NOTICES"):
            MODULE.validate_dotnet_runtime_metadata("Techne.Loom.Runtime.win-x64", self.version, {})

    def test_validate_rejects_bad_sha512_sidecar(self) -> None:
        self.add_rust_packages()
        self.add_dotnet_packages()
        MODULE.sidecar_path(MODULE.package_path(self.output, MODULE.RUST_RUNTIME_IDS[0], self.version)).write_text("bad\n")
        with self.assertRaisesRegex(ValueError, "SHA512 sidecar mismatch"):
            MODULE.validate(self.version, self.output)

    def test_validate_rejects_runtime_metadata_mismatch(self) -> None:
        self.add_rust_packages()
        self.add_dotnet_packages()
        package = MODULE.package_path(self.output, MODULE.RUST_RUNTIME_IDS[0], self.version)
        with zipfile.ZipFile(package, "r") as archive:
            content = {name: archive.read(name) for name in archive.namelist()}
        metadata_path = "tools/win-x64/runtime.json"
        manifest = json.loads(content[metadata_path])
        manifest["version"] = "0.0.0"
        content[metadata_path] = json.dumps(manifest).encode()
        with zipfile.ZipFile(package, "w", compression=zipfile.ZIP_DEFLATED) as archive:
            for name, data in content.items():
                archive.writestr(name, data)
        MODULE.sidecar_path(package).write_text(MODULE.sha512_sidecar(package.read_bytes()), encoding="ascii")
        with self.assertRaisesRegex(ValueError, "runtime.json has invalid version"):
            MODULE.validate(self.version, self.output)

    def test_pack_refuses_unknown_rid_version_and_overwrite(self) -> None:
        binary = self.root / "loom"
        binary.write_bytes(b"candidate")
        with self.assertRaisesRegex(ValueError, "Unsupported RID"):
            MODULE.pack("linux-x86", self.version, binary, self.output)
        with self.assertRaisesRegex(ValueError, "Invalid candidate version"):
            MODULE.pack("linux-x64", "latest", binary, self.output)
        MODULE.pack("linux-x64", self.version, binary, self.output)
        with self.assertRaises(FileExistsError):
            MODULE.pack("linux-x64", self.version, binary, self.output)


if __name__ == "__main__":
    unittest.main()
