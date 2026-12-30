#!/usr/bin/env python3
"""Build and validate isolated Rust NuGet candidate packages."""

from __future__ import annotations

import base64
import hashlib
import io
import struct
import json
import re
import sys
import tomllib
import zipfile
from datetime import datetime, timezone
from pathlib import Path, PurePosixPath
from xml.etree import ElementTree

REPOSITORY_ROOT = Path(__file__).resolve().parents[1]
RIDS = (
    "win-x64",
    "win-arm64",
    "linux-x64",
    "linux-arm64",
    "linux-musl-x64",
    "linux-musl-arm64",
    "osx-x64",
    "osx-arm64",
)
ACTIVE_RUNTIME_IDS = tuple(f"Techne.Loom.Runtime.{rid}" for rid in RIDS)
RUST_RUNTIME_IDS = tuple(f"Techne.Loom.Runtime.Rust.{rid}" for rid in RIDS)
LIBRARY_ID = "Techne.Loom.Abstractions"
VERSION_PATTERN = re.compile(r"^\d+\.\d+\.\d+(?:-beta)?$")
REQUIRED_RUST_FILES = (
    "LICENSE",
    "THIRD-PARTY-NOTICES.md",
    "THIRD-PARTY-LICENSES.txt",
    "Cargo.lock",
    "sbom.spdx.json",
    "runtime.json",
    "docs/en/loom-guide.md",
    "docs/en/contracts/index.md",
    "docs/en/contracts/workflow-builder.lua",
)


def validate_version(version: str) -> str:
    if not VERSION_PATTERN.fullmatch(version):
        raise ValueError(f"Invalid candidate version: {version}")
    return version


def package_path(output_dir: Path, package_id: str, version: str) -> Path:
    return output_dir / f"{package_id}.{version}.nupkg"


def sidecar_path(package_file: Path) -> Path:
    return package_file.with_name(package_file.name + ".sha512")


def sha512_sidecar(data: bytes) -> str:
    return base64.b64encode(hashlib.sha512(data).digest()).decode("ascii")


def runtime_manifest(package_id: str, rid: str, version: str, entrypoint: str) -> dict[str, object]:
    return {
        "schema": "techne-loom-runtime-v1",
        "product": "loom",
        "package_id": package_id,
        "version": version,
        "rid": rid,
        "entrypoint": entrypoint,
        "docs_root": f"tools/{rid}/docs/en",
        "guide_path": "loom-guide.md",
        "implementation": "rust",
        "workflow_contract_version": "candidate-v1",
        "cli_contract_version": "candidate-v2",
        "script_engine": {
            "name": "lua",
            "version": "5.4.9",
            "abi_version": "1",
            "builder_source_language": "lua",
        },
        "provenance": {
            "kind": "nuget",
            "cargo_lock": f"tools/{rid}/Cargo.lock",
            "sbom": f"tools/{rid}/sbom.spdx.json",
        },
    }


def nuspec(package_id: str, version: str, title: str, commit: str | None = None) -> bytes:
    root = ElementTree.Element("package")
    metadata = ElementTree.SubElement(root, "metadata")
    for name, value in (
        ("id", package_id),
        ("version", version),
        ("authors", "Techne Loom"),
        ("description", title),
        ("requireLicenseAcceptance", "false"),
        ("licenseUrl", "https://aka.ms/deprecateLicenseUrl"),
    ):
        ElementTree.SubElement(metadata, name).text = value
    if commit is not None:
        if not re.fullmatch("[0-9a-f]{40}", commit):
            raise ValueError("Expected a full source commit SHA")
        ElementTree.SubElement(metadata, "repository", {
            "type": "git", "url": "https://github.com/waynebaby/Techne-Loom", "commit": commit,
        })
    license_node = ElementTree.SubElement(metadata, "license", {"type": "file"})
    license_node.text = "LICENSE"
    return ElementTree.tostring(root, encoding="utf-8", xml_declaration=True)


def content_types(package_id: str, files=()) -> bytes:
    root = ElementTree.Element("Types", {"xmlns": "http://schemas.openxmlformats.org/package/2006/content-types"})
    for extension, content_type in (
        ("rels", "application/vnd.openxmlformats-package.relationships+xml"),
        ("psmdcp", "application/vnd.openxmlformats-package.core-properties+xml"),
    ):
        ElementTree.SubElement(root, "Default", {"Extension": extension, "ContentType": content_type})
    ElementTree.SubElement(
        root,
        "Override",
        {"PartName": f"/{package_id}.nuspec", "ContentType": "application/octet"},
    )
    for path in files:
        ElementTree.SubElement(root, "Override", {"PartName": f"/{path}", "ContentType": "application/octet"})
    return ElementTree.tostring(root, encoding="utf-8", xml_declaration=True)


def root_relationships(package_id: str) -> bytes:
    root = ElementTree.Element("Relationships", {"xmlns": "http://schemas.openxmlformats.org/package/2006/relationships"})
    ElementTree.SubElement(
        root,
        "Relationship",
        {
            "Id": "R1",
            "Type": "http://schemas.microsoft.com/packaging/2010/07/manifest",
            "Target": f"{package_id}.nuspec",
        },
    )
    return ElementTree.tostring(root, encoding="utf-8", xml_declaration=True)


def build_sbom(package_id: str, version: str, rid: str, lock_data: bytes, binary_data: bytes, notices: bytes) -> bytes:
    lock = tomllib.loads(lock_data.decode("utf-8"))
    declared = {(name, v): license_id.strip() for name, v, license_id in
                re.findall(r"^\| `([^`]+)` ([^ ]+) \| ([^|]+)\|", notices.decode("utf8"), re.MULTILINE)}
    packages: list[dict[str, object]] = []
    relationships: list[dict[str, str]] = []
    for index, item in enumerate(lock.get("package", []), start=1):
        name = item.get("name")
        locked_version = item.get("version")
        if not isinstance(name, str) or not isinstance(locked_version, str):
            continue
        package = {
            "name": name,
            "SPDXID": f"SPDXRef-Cargo-{index}",
            "versionInfo": locked_version,
            "downloadLocation": f"https://crates.io/crates/{name}/{locked_version}" if str(item.get("source", "")).startswith("registry+") else "NOASSERTION",
            "filesAnalyzed": False,
            "licenseConcluded": "NOASSERTION",
            "licenseDeclared": declared.get((name, locked_version), "MIT" if not item.get("source") else "NOASSERTION"),
            "checksums": ([{"algorithm": "SHA256", "checksumValue": item["checksum"]}] if isinstance(item.get("checksum"), str) else []),
            "externalRefs": [
                {
                    "referenceCategory": "PACKAGE-MANAGER",
                    "referenceType": "purl",
                    "referenceLocator": f"pkg:cargo/{name}@{locked_version}",
                }
            ],
        }
        packages.append(package)
        relationships.append({"spdxElementId": "SPDXRef-DOCUMENT", "relationshipType": "DESCRIBES", "relatedSpdxElement": package["SPDXID"]})
    root_id = "SPDXRef-Package"
    packages.append(
        {
            "name": package_id,
            "SPDXID": root_id,
            "versionInfo": version,
            "downloadLocation": "NOASSERTION",
            "filesAnalyzed": False,
            "licenseConcluded": "MIT",
            "licenseDeclared": "MIT",
            "externalRefs": [{"referenceCategory": "PACKAGE-MANAGER", "referenceType": "purl", "referenceLocator": f"pkg:nuget/{package_id}@{version}"}],
        }
    )
    relationships.append({"spdxElementId": "SPDXRef-DOCUMENT", "relationshipType": "DESCRIBES", "relatedSpdxElement": root_id})
    for item in lock.get("package", []):
        if isinstance(item, dict) and isinstance(item.get("name"), str) and isinstance(item.get("version"), str):
            for dependency in item.get("dependencies", []):
                dep_name = str(dependency).split(" ", 1)[0]
                related = next((pkg["SPDXID"] for pkg in packages if pkg["name"] == dep_name), None)
                source = next((pkg["SPDXID"] for pkg in packages if pkg["name"] == item["name"] and pkg["versionInfo"] == item["version"]), None)
                if source and related:
                    relationships.append({"spdxElementId": source, "relationshipType": "DEPENDS_ON", "relatedSpdxElement": related})
    created = datetime.now(timezone.utc).replace(microsecond=0).isoformat().replace("+00:00", "Z")
    binary_hash = hashlib.sha256(binary_data).hexdigest()
    executable = "loom.exe" if rid.startswith("win-") else "loom"
    relationships.append({"spdxElementId": root_id, "relationshipType": "CONTAINS", "relatedSpdxElement": "SPDXRef-Apphost"})
    sbom = {
        "files": [{
            "SPDXID": "SPDXRef-Apphost",
            "fileName": f"./tools/{rid}/{executable}",
            "fileTypes": ["BINARY"],
            "checksums": [
                {"algorithm": "SHA1", "checksumValue": hashlib.sha1(binary_data, usedforsecurity=False).hexdigest()},
                {"algorithm": "SHA256", "checksumValue": binary_hash},
            ],
            "copyrightText": "NOASSERTION",
            "licenseConcluded": "NOASSERTION",
        }],
        "spdxVersion": "SPDX-2.3",
        "dataLicense": "CC0-1.0",
        "SPDXID": "SPDXRef-DOCUMENT",
        "name": f"{package_id}-{version}-{rid}",
        "documentNamespace": f"https://techne-loom.invalid/spdx/{package_id}/{version}/{rid}/{hashlib.sha256(lock_data).hexdigest()}/{binary_hash}",
        "creationInfo": {"creators": ["Tool: scripts/RustCandidate.py"], "created": created},
        "packages": packages,
        "relationships": relationships,
    }
    return (json.dumps(sbom, indent=2, sort_keys=True) + "\n").encode("utf-8")


def license_bytes() -> bytes:
    # A Windows checkout may use CRLF. Freeze identical bytes in both ZIP entries
    # on all runners, without trimming or otherwise changing license content.
    return (REPOSITORY_ROOT / "LICENSE").read_bytes().replace(b"\r\n", b"\n")


def pack(rid: str, version: str, binary: Path, output_dir: Path, commit: str | None = None) -> Path:
    validate_version(version)
    if rid not in RIDS:
        raise ValueError(f"Unsupported RID: {rid}")
    if not binary.is_file():
        raise ValueError(f"Binary does not exist: {binary}")
    guide_path = REPOSITORY_ROOT / "src/rust/loom-guide.md"
    if not guide_path.is_file():
        raise ValueError(f"Rust runtime guide does not exist: {guide_path}")
    lock_path = REPOSITORY_ROOT / "src/rust/Cargo.lock"
    notices_path = REPOSITORY_ROOT / "src/rust/THIRD-PARTY-NOTICES.md"
    license_path = REPOSITORY_ROOT / "LICENSE"
    for source in (lock_path, notices_path, license_path):
        if not source.is_file():
            raise ValueError(f"Required package input does not exist: {source}")

    package_id = f"Techne.Loom.Runtime.Rust.{rid}"
    entrypoint = "loom.exe" if rid.startswith("win-") else "loom"
    lock_data = lock_path.read_bytes()
    binary_data = binary.read_bytes()
    notices = notices_path.read_bytes()
    license_data = license_bytes()
    manifest = runtime_manifest(package_id, rid, version, entrypoint)
    title, _, body = guide_path.read_text(encoding="utf-8-sig").partition("\n")
    guide = f"{title}\n\nVersion: {version}\n\n{body.lstrip()}"
    # The package puts the contracts one directory below the main guide.
    contracts = guide_path.with_name("workflow-contracts.md").read_text(encoding="utf-8-sig")
    contracts = contracts.replace("](loom-guide.md)", "](../loom-guide.md)")
    entries: dict[str, bytes] = {
        f"tools/{rid}/{entrypoint}": binary_data,
        f"tools/{rid}/runtime.json": (json.dumps(manifest, indent=2, sort_keys=True) + "\n").encode("utf-8"),
        f"tools/{rid}/docs/en/loom-guide.md": guide.encode("utf-8"),
        f"tools/{rid}/docs/en/contracts/index.md": contracts.encode("utf-8"),
        f"tools/{rid}/docs/en/contracts/workflow-builder.lua": guide_path.with_name("workflow-builder.lua").read_bytes(),
        f"tools/{rid}/LICENSE": license_data,
        f"tools/{rid}/THIRD-PARTY-NOTICES.md": notices,
        f"tools/{rid}/THIRD-PARTY-LICENSES.txt": notices_path.with_name("THIRD-PARTY-LICENSES.txt").read_bytes(),
        f"tools/{rid}/Cargo.lock": lock_data,
        f"tools/{rid}/sbom.spdx.json": build_sbom(package_id, version, rid, lock_data, binary_data, notices),
        "LICENSE": license_data,
    }
    output_dir.mkdir(parents=True, exist_ok=True)
    target = package_path(output_dir, package_id, version)
    if target.exists():
        raise FileExistsError(f"Refusing to overwrite candidate package: {target}")
    metadata = nuspec(package_id, version, f"Techne Loom Rust runtime for {rid}", commit)
    with zipfile.ZipFile(target, "x", compression=zipfile.ZIP_DEFLATED) as archive:
        archive.writestr("[Content_Types].xml", content_types(package_id, entries))
        archive.writestr("_rels/.rels", root_relationships(package_id))
        archive.writestr(f"{package_id}.nuspec", metadata)
        for name, data in entries.items():
            item = zipfile.ZipInfo(name)
            item.compress_type = zipfile.ZIP_DEFLATED
            if name == f"tools/{rid}/{entrypoint}":
                item.external_attr = (0o100755 << 16)
            archive.writestr(item, data)
    sidecar_path(target).write_text(sha512_sidecar(target.read_bytes()), encoding="ascii")
    return target


def read_package_identity(path: Path) -> tuple[str, str, dict[str, bytes]]:
    try:
        with zipfile.ZipFile(path, "r") as archive:
            names = archive.namelist()
            if len(names) > 10000 or sum(item.file_size for item in archive.infolist()) > 512 * 1024**2:
                raise ValueError(f"{path.name} exceeds runtime package limits")
            if len({name.casefold() for name in names}) != len(names):
                raise ValueError(f"{path.name} has duplicate package members")
            nuspec_names = [name for name in names if name.lower().endswith(".nuspec")]
            if len(nuspec_names) != 1:
                raise ValueError(f"{path.name} must contain exactly one .nuspec")
            root = ElementTree.fromstring(archive.read(nuspec_names[0]))
            metadata = next((node for node in root.iter() if node.tag.split("}")[-1] == "metadata"), None)
            if metadata is None:
                raise ValueError(f"{path.name} has no nuspec metadata")
            values = {node.tag.split("}")[-1]: (node.text or "").strip() for node in metadata}
            files = {name: archive.read(name) for name in names if not name.endswith("/")}
    except (OSError, zipfile.BadZipFile, ElementTree.ParseError) as error:
        raise ValueError(f"Unable to read NuGet package {path}: {error}") from error
    if "[Content_Types].xml" not in files or "_rels/.rels" not in files:
        raise ValueError(f"{path.name} is missing NuGet OPC package parts")
    if not values.get("id") or not values.get("version"):
        raise ValueError(f"{path.name} is missing package id or version metadata")
    try:
        types_root = ElementTree.fromstring(files["[Content_Types].xml"])
        relationships_root = ElementTree.fromstring(files["_rels/.rels"])
    except ElementTree.ParseError as error:
        raise ValueError(f"{path.name} has invalid NuGet OPC XML: {error}") from error
    part_names = {node.attrib.get("PartName") for node in types_root if node.tag.split("}")[-1] == "Override"}
    rels = [node for node in relationships_root if node.tag.split("}")[-1] == "Relationship"]
    manifest_rels = [node for node in rels if node.attrib.get("Type") == "http://schemas.microsoft.com/packaging/2010/07/manifest"]
    has_default = any(node.tag.split("}")[-1] == "Default"
                      and node.attrib.get("Extension", "").lower() == "nuspec"
                      and node.attrib.get("ContentType") == "application/octet" for node in types_root)
    if (not has_default and f"/{nuspec_names[0]}" not in part_names) or len(manifest_rels) != 1 or manifest_rels[0].attrib.get("Target", "").lstrip("/") != nuspec_names[0]:
        raise ValueError(f"{path.name} has invalid NuGet OPC manifest metadata")
    return values["id"], values["version"], files


def validate_sidecar(path: Path) -> None:
    sidecar = sidecar_path(path)
    if not sidecar.is_file():
        raise ValueError(f"Missing SHA512 sidecar: {sidecar.name}")
    actual = sidecar.read_text(encoding="ascii").strip()
    expected = sha512_sidecar(path.read_bytes())
    if actual != expected:
        raise ValueError(f"SHA512 sidecar mismatch: {sidecar.name}")


def validate_rust_metadata(package_id: str, rid: str, version: str, files: dict[str, bytes]) -> None:
    prefix = f"tools/{rid}/"
    missing = [f"{prefix}{relative}" for relative in REQUIRED_RUST_FILES if f"{prefix}{relative}" not in files]
    if missing:
        raise ValueError(f"{package_id} is missing candidate metadata: {missing}")
    entrypoint = "loom.exe" if rid.startswith("win-") else "loom"
    if f"{prefix}{entrypoint}" not in files:
        raise ValueError(f"{package_id} is missing {entrypoint}")
    try:
        manifest = json.loads(files[f"{prefix}runtime.json"].decode("utf-8-sig"))
        sbom = json.loads(files[f"{prefix}sbom.spdx.json"])
    except (json.JSONDecodeError, UnicodeDecodeError) as error:
        raise ValueError(f"{package_id} contains invalid JSON metadata: {error}") from error
    expected = runtime_manifest(package_id, rid, version, entrypoint)
    for key in ("schema", "product", "package_id", "version", "rid", "entrypoint", "implementation", "workflow_contract_version", "cli_contract_version", "script_engine"):
        if manifest.get(key) != expected[key]:
            raise ValueError(f"{package_id} runtime.json has invalid {key}")
    if manifest.get("guide_path") != "loom-guide.md" or manifest.get("docs_root") != prefix + "docs/en":
        raise ValueError(f"{package_id} runtime.json has invalid guide/doc roots")
    if sbom.get("spdxVersion") != "SPDX-2.3" or not sbom.get("packages"):
        raise ValueError(f"{package_id} has invalid artifact SBOM metadata")
    if not sbom.get("relationships") or not sbom.get("creationInfo", {}).get("created"):
        raise ValueError(f"{package_id} has incomplete artifact SBOM metadata")
    binary_name = "loom.exe" if rid.startswith("win-") else "loom"
    binary_path = prefix + binary_name
    digest = hashlib.sha256(files[binary_path]).hexdigest()
    expected = {"algorithm": "SHA256", "checksumValue": digest}
    if not any(item.get("fileName") == "./" + binary_path and expected in item.get("checksums", [])
               for item in sbom.get("files", [])):
        raise ValueError(f"{package_id} SBOM does not match the apphost")
    lock_hash = hashlib.sha256(files[f"{prefix}Cargo.lock"]).hexdigest()
    if lock_hash not in sbom.get("documentNamespace", ""):
        raise ValueError(f"{package_id} SBOM does not identify its packaged Cargo.lock")
    nuspec_content = next((content for name, content in files.items() if name.lower().endswith(".nuspec")), b"")
    try:
        nuspec_root = ElementTree.fromstring(nuspec_content)
    except ElementTree.ParseError as error:
        raise ValueError(f"{package_id} has invalid nuspec XML: {error}") from error
    dependencies = [node for node in nuspec_root.iter() if node.tag.split("}")[-1] == "dependencies"]
    if any(list(node) for node in dependencies):
        raise ValueError(f"{package_id} must not declare NuGet package dependencies")


# .NET single-file host marker, preceded by the signed 64-bit manifest offset.
BUNDLE_MARKER = bytes.fromhex("8b1202b96a612038727b930214d7a03213f5b9e6efae3318ee3b2dce24b36aae")


def bundle_entries(binary: bytes) -> dict[str, memoryview]:
    """Read the uncompressed v6 bundle emitted by the pinned publish settings."""
    marker = binary.find(BUNDLE_MARKER)
    if marker < 8:
        raise ValueError("Missing .NET single-file header")
    header = int.from_bytes(binary[marker - 8:marker], "little")
    if not marker < header < len(binary):
        raise ValueError("Invalid .NET bundle offset")
    stream = io.BytesIO(binary[header:])

    def read(size: int) -> bytes:
        value = stream.read(size)
        if len(value) != size:
            raise ValueError("Truncated .NET bundle manifest")
        return value

    def read_string() -> str:
        size = 0
        for shift in range(0, 35, 7):
            byte = read(1)[0]
            size |= (byte & 127) << shift
            if byte < 128:
                return read(size).decode("utf-8")
        raise ValueError("Invalid .NET bundle string")

    major, minor, count = struct.unpack("<III", read(12))
    if (major, minor) != (6, 0) or not read_string():
        raise ValueError("Unsupported .NET bundle format")
    read(40)  # deps.json and runtimeconfig.json locations and bundle flags
    entries = {}
    for _ in range(count):
        offset, size, compressed, _kind = struct.unpack("<QQQB", read(25))
        path = read_string().replace("\\", "/")
        if compressed or offset + size > header or path in entries or not path:
            raise ValueError(f"Invalid or compressed bundle member {path}")
        entries[path] = memoryview(binary)[offset:offset + size]
    return entries


def managed_sbom(package_id: str, version: str, rid: str, binary: bytes,
                 lock: bytes, notices: bytes) -> dict:
    entries = bundle_entries(binary)
    engine = ("techne_loom_script_engine.dll" if rid.startswith("win-") else
              "libtechne_loom_script_engine.dylib" if rid.startswith("osx-") else
              "libtechne_loom_script_engine.so")
    for required in ("Techne.Loom.deps.json", "Techne.Loom.dll", "System.Private.CoreLib.dll", engine):
        if not entries.get(required):
            raise ValueError(f"Missing .NET bundle member {required}")
    deps = json.loads(bytes(entries["Techne.Loom.deps.json"]))
    target = deps.get("runtimeTarget", {}).get("name", "")
    libraries = deps.get("targets", {}).get(target, {})
    if not target.endswith("/" + rid) or not libraries:
        raise ValueError(f"Invalid .NET dependency target for {rid}")
    doc = json.loads(build_sbom(package_id, version, rid, lock, binary, notices))
    for index, identity in enumerate(sorted(libraries)):
        name, dep_version = identity.rsplit("/", 1)
        kind = deps.get("libraries", {}).get(identity, {}).get("type")
        if kind == "runtimepack":
            name = name.removeprefix("runtimepack.")
        ref = f"SPDXRef-Managed-{index}"
        pkg = dict(name=name, versionInfo=dep_version, SPDXID=ref, filesAnalyzed=False,
                   downloadLocation="NOASSERTION", licenseConcluded="NOASSERTION",
                   licenseDeclared="MIT" if kind == "project" and name.startswith("Techne.Loom") else "NOASSERTION")
        if kind in ("package", "runtimepack"):
            pkg["externalRefs"] = [{"referenceCategory": "PACKAGE-MANAGER", "referenceType": "purl",
                                    "referenceLocator": f"pkg:nuget/{name}@{dep_version}"}]
        doc["packages"].append(pkg)
        doc["relationships"].append(dict(spdxElementId="SPDXRef-Package", relationshipType="DEPENDS_ON",
                                         relatedSpdxElement=ref))
    for index, (path, data) in enumerate(sorted(entries.items())):
        ref = f"SPDXRef-Bundle-{index}"
        doc["files"].append(dict(
            SPDXID=ref, fileName="./" + path, copyrightText="NOASSERTION", licenseConcluded="NOASSERTION",
            checksums=[dict(algorithm="SHA1", checksumValue=hashlib.sha1(data, usedforsecurity=False).hexdigest()),
                       dict(algorithm="SHA256", checksumValue=hashlib.sha256(data).hexdigest())]))
        doc["relationships"].append(dict(spdxElementId="SPDXRef-Apphost", relationshipType="CONTAINS",
                                         relatedSpdxElement=ref))
    return doc


def validate_dotnet_runtime_metadata(package_id: str, version: str, files: dict[str, bytes], *, consumer=False) -> None:
    rid = package_id.removeprefix("Techne.Loom.Runtime.")
    for name in ("THIRD-PARTY-NOTICES.md", "THIRD-PARTY-LICENSES.txt", "Cargo.lock"):
        supplied = files.get(f"tools/{rid}/{name}", b"")
        expected = supplied if consumer else (REPOSITORY_ROOT / "src/rust" / name).read_bytes()
        if not supplied or supplied.replace(b"\r\n", b"\n") != expected.replace(b"\r\n", b"\n"):
            raise ValueError(f"{package_id} missing or inconsistent Lua dependency record {name}")
    manifest_path = f"tools/{rid}/runtime.json"
    if manifest_path not in files:
        raise ValueError(f"{package_id} is missing {manifest_path}")
    try:
        manifest = json.loads(files[manifest_path].decode("utf-8-sig"))
    except (json.JSONDecodeError, UnicodeDecodeError) as error:
        raise ValueError(f"{package_id} contains invalid runtime.json: {error}") from error
    if (
        manifest.get("schema") != "techne-loom-runtime-v1"
        or manifest.get("product") != "loom"
        or manifest.get("package_id", "").casefold() != package_id.casefold()
        or manifest.get("version") != version
        or manifest.get("rid") != rid
    ):
        raise ValueError(f"{package_id} runtime.json identity/version metadata does not match the package")
    entrypoint = manifest.get("entrypoint")
    if not isinstance(entrypoint, str) or f"tools/{rid}/{entrypoint}" not in files:
        raise ValueError(f"{package_id} runtime.json entrypoint is missing from the package")
    prefix = f"tools/{rid}/"
    expected_doc = managed_sbom(package_id, version, rid, files[prefix + entrypoint],
                                files[prefix + "Cargo.lock"], files[prefix + "THIRD-PARTY-NOTICES.md"])
    doc = json.loads(files.get(prefix + "sbom.spdx.json", b"{}"))
    created = doc.get("creationInfo", {}).get("created")
    if not created:
        raise ValueError(f"{package_id} missing managed SBOM creation timestamp")
    datetime.fromisoformat(created)
    expected_doc["creationInfo"]["created"] = created
    if doc != expected_doc:
        raise ValueError(f"{package_id} managed SBOM does not match bundle contents")


def validate(version: str, output_dir: Path) -> list[Path]:
    validate_version(version)
    expected_ids = (*ACTIVE_RUNTIME_IDS, *RUST_RUNTIME_IDS, LIBRARY_ID)
    expected_names = {package_path(output_dir, package_id, version).name.casefold() for package_id in expected_ids}
    actual_names = {path.name.casefold() for path in output_dir.glob("*.nupkg")}
    if actual_names != expected_names:
        missing = sorted(expected_names - actual_names)
        unexpected = sorted(actual_names - expected_names)
        raise ValueError(f"Candidate NuGet closure mismatch; missing={missing}, unexpected={unexpected}")
    resolved: list[Path] = []
    seen: set[str] = set()
    for expected_id in expected_ids:
        path = package_path(output_dir, expected_id, version)
        if not path.is_file():
            raise ValueError(f"Missing candidate package: {path.name}")
        actual_id, actual_version, files = read_package_identity(path)
        if actual_id.casefold() != expected_id.casefold() or actual_version != version:
            raise ValueError(f"Package identity/version mismatch in {path.name}: {actual_id} {actual_version}")
        folded = actual_id.casefold()
        if folded in seen:
            raise ValueError(f"Duplicate package identity: {actual_id}")
        seen.add(folded)
        validate_sidecar(path)
        if expected_id in RUST_RUNTIME_IDS:
            rid = expected_id.removeprefix("Techne.Loom.Runtime.Rust.")
            validate_rust_metadata(expected_id, rid, version, files)
        elif expected_id in ACTIVE_RUNTIME_IDS:
            validate_dotnet_runtime_metadata(expected_id, version, files)
        elif not files.get("lib/net9.0/Techne.Loom.Abstractions.dll"):
            raise ValueError(f"{LIBRARY_ID} is missing its net9.0 contract assembly")
        resolved.append(path)
    if len(resolved) != 17 or len(seen) != 17:
        raise ValueError(f"Candidate closure must contain 17 unique packages, found {len(seen)}")
    return resolved


def write_evidence(paths: list[Path], directory: Path) -> None:
    """Keep package hashes external so generating evidence never rewrites a NuGet package."""
    directory.mkdir(parents=True, exist_ok=True)
    records = []
    for path in paths:
        identity, version, files = read_package_identity(path)
        if identity == LIBRARY_ID:
            # This SDK project has no third-party PackageReference. Fail closed
            # when its nuspec starts declaring dependencies.
            spec = ElementTree.fromstring(next(data for key, data in files.items() if key.endswith(".nuspec")))
            if spec.findall(".//{*}dependency"):
                raise ValueError("SDK dependency inventory must be updated")
            dll = "lib/net9.0/Techne.Loom.Abstractions.dll"
            doc = json.loads(build_sbom(identity, version, "net9.0", b"", files[dll], b""))
            doc["files"][0]["fileName"] = "./" + dll
            doc["files"][0]["fileTypes"] = ["BINARY"]
            sbom = json.dumps(doc, indent=2).encode()
        else:
            sbom = next(data for name, data in files.items() if name.endswith("/sbom.spdx.json"))
        name = f"{identity}.{version}.spdx.json"
        (directory / name).write_bytes(sbom)
        records.append({"package": path.name, "version": version,
                        "sha512_base64": sha512_sidecar(path.read_bytes()).strip(),
                        "sbom": name, "sbom_sha256": hashlib.sha256(sbom).hexdigest()})
    (directory / "packages.json").write_text(json.dumps(records, indent=2) + "\n", encoding="utf-8")


def main(argv: list[str]) -> int:
    if len(argv) == 6 and argv[1] == "managed-sbom":
        rid, version, folder, app = argv[2], argv[3], Path(argv[4]), argv[5]
        doc = managed_sbom(f"Techne.Loom.Runtime.{rid}", version, rid, (folder / app).read_bytes(),
                           (folder / "Cargo.lock").read_bytes(), (folder / "THIRD-PARTY-NOTICES.md").read_bytes())
        (folder / "sbom.spdx.json").write_text(json.dumps(doc, indent=2) + "\n", encoding="utf-8")
        print(f"Verified {len(doc['files'])} files and {len(doc['packages'])} components for {rid}")
        return 0
    if (len(argv) == 6 or (len(argv) == 8 and argv[6] == "--commit")) and argv[1] == "pack":
        target = pack(argv[2], argv[3], Path(argv[4]), Path(argv[5]), argv[7] if len(argv) == 8 else None)
        print(target)
        return 0
    if len(argv) in (4, 5) and argv[1] == "validate":
        packages = validate(argv[2], Path(argv[3]))
        if len(argv) == 5:
            write_evidence(packages, Path(argv[4]))
        print(f"Validated all 17 candidate NuGet packages at version {argv[2]}.")
        for path in packages:
            print(path.name)
        return 0
    raise SystemExit("Usage: RustCandidate.py pack RID VERSION BINARY OUTPUTDIR [--commit SHA] | managed-sbom RID VERSION FOLDER APP | validate VERSION OUTPUTDIR [EVIDENCE_DIR]")


if __name__ == "__main__":
    try:
        raise SystemExit(main(sys.argv))
    except (OSError, ValueError) as error:
        raise SystemExit(str(error)) from error
