#!/usr/bin/env python3
"""Install exact packages from an isolated local candidate feed. Never changes skills or release locks."""
import argparse
import hashlib
import json
from pathlib import Path
import tempfile

import RustCandidate as packages


def install(feed, cache, implementation, rid, version, pin, *, consumer=False):
    if implementation not in ("dotnet", "rust") or rid not in packages.RIDS:
        raise ValueError("unsupported candidate implementation or RID")
    packages.validate_version(version)
    prefix = "Techne.Loom.Runtime." + ("Rust." if implementation == "rust" else "")
    identity = prefix + rid
    package = packages.package_path(feed, identity, version)
    payload = package.read_bytes()
    if not pin or packages.sha512_sidecar(payload) != pin:
        raise ValueError("package does not match pinned SHA-512")
    with tempfile.TemporaryDirectory() as temp:
        snapshot = Path(temp) / package.name
        snapshot.write_bytes(payload)
        actual, found_version, files = packages.read_package_identity(snapshot)
    if (actual, found_version) != (identity, version):
        raise ValueError("wrong package identity")
    root = f"tools/{rid}/"
    manifest = json.loads(files[root + "runtime.json"].decode("utf-8-sig"))
    entry = "loom.exe" if rid.startswith("win-") else "loom"
    guide = "loom-guide.md" if implementation == "rust" else "guides/loom-guide.md"
    required = {"schema": "techne-loom-runtime-v1", "product": "loom", "package_id": identity,
                "rid": rid, "version": version, "entrypoint": entry,
                "docs_root": root + "docs/en", "guide_path": guide}
    if any(manifest.get(key) != value for key, value in required.items()):
        raise ValueError("unexpected runtime manifest")
    if not files.get(root + entry) or not files.get(root + "docs/en/" + guide):
        raise ValueError("missing apphost or English guide")
    if implementation == "rust":
        packages.validate_rust_metadata(identity, rid, version, files)
    elif not consumer or root + "sbom.spdx.json" in files:
        # Older published .NET packages predate the dual-runtime dependency inventory.
        packages.validate_dotnet_runtime_metadata(identity, version, files, consumer=consumer)
    selected = {}
    for name, data in files.items():
        if not name.startswith(root):
            continue
        relative = name[len(root):]
        if any(part in ("", ".", "..") for part in relative.split("/")) or any(c in relative for c in "\\:\0"):
            raise ValueError("unsafe candidate path")
        selected[relative] = data
    destination = cache / implementation / rid / version / hashlib.sha256(pin.encode()).hexdigest()[:24]
    destination.parent.mkdir(parents=True, exist_ok=True)
    if not destination.exists():
        with tempfile.TemporaryDirectory(dir=destination.parent) as temp:
            staging = Path(temp) / "install"
            for relative, data in selected.items():
                output = staging / relative
                output.parent.mkdir(parents=True, exist_ok=True)
                with output.open("xb") as stream:
                    stream.write(data)
            (staging / entry).chmod(0o755)
            staging.rename(destination)
    if destination.is_symlink():
        raise ValueError("unexpected cache link")
    paths = list(destination.rglob("*"))
    if any(p.is_symlink() for p in paths) or {p.relative_to(destination).as_posix() for p in paths if p.is_file()} != set(selected):
        raise ValueError("unexpected candidate cache contents")
    for relative, data in selected.items():
        if (destination / relative).read_bytes() != data:
            raise ValueError(f"modified candidate cache file {relative}")
    return destination / entry


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("feed", type=Path)
    parser.add_argument("cache", type=Path)
    parser.add_argument("implementation", choices=("dotnet", "rust"))
    parser.add_argument("rid", choices=packages.RIDS)
    parser.add_argument("version")
    parser.add_argument("--sha512", required=True, help="base64 digest from a trusted candidate manifest")
    args = parser.parse_args()
    print(install(args.feed, args.cache, args.implementation, args.rid, args.version, args.sha512))
