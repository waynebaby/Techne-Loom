#!/usr/bin/env python3
"""Resolve an exact Loom apphost or print an MCP stdio configuration. Python 3.11+."""
import argparse
import gzip
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request

from InstallRuntimeCandidate import install, packages

NUGET = "https://api.nuget.org/v3"
MODULES = {"agent": "ao", "skill": "so"}


def host_rid():
    arch = {"amd64": "x64", "x86_64": "x64", "aarch64": "arm64",
            "arm64": "arm64"}.get(platform.machine().lower())
    system = {"Windows": "win", "Darwin": "osx", "Linux": "linux"}.get(platform.system())
    if system == "linux":
        try:
            glibc = os.confstr("CS_GNU_LIBC_VERSION")
        except (OSError, ValueError):
            glibc = None
        if not glibc:
            if not (Path("/etc/alpine-release").exists() or any(Path("/lib").glob("ld-musl-*.so.1"))):
                raise ValueError("unknown Linux libc")
            system = "linux-musl"
    rid = f"{system}-{arch}"
    if rid not in packages.RIDS:
        raise ValueError(f"unsupported host RID {rid}")
    return rid


def choices(version, implementation, workflow, module):
    packages.validate_version(version)
    if workflow:
        state = json.loads(workflow.read_text(encoding="utf-8-sig"))
        binding = state.get("runtimeBinding")
        if binding is None:
            owner = "dotnet"
        else:
            if binding not in ("rust-ao", "rust-so", "dotnet-ao", "dotnet-so"):
                raise ValueError("unsupported workflow runtimeBinding")
            owner, product = binding.split("-")
            if module and MODULES[module] != product:
                raise ValueError("workflow belongs to another MCP module")
        if state.get("runtimeVersion", version if owner == "dotnet" else None) != version:
            raise ValueError("workflow runtimeVersion mismatch")
        if implementation not in ("auto", owner):
            raise ValueError("workflow belongs to another implementation")
        return [owner]
    if implementation != "auto":
        return [implementation]
    return ["rust", "dotnet"] if version.endswith("-beta") else ["dotnet"]


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, *args):
        return None


def fetch(url, limit):
    with urllib.request.build_opener(NoRedirect()).open(url, timeout=90) as response:
        if response.status != 200 or response.geturl() != url:
            raise ValueError("unexpected NuGet response")
        stream = gzip.GzipFile(fileobj=response) if response.headers.get("Content-Encoding") == "gzip" else response
        data = stream.read(limit + 1)
        if len(data) > limit:
            raise ValueError("NuGet response too large")
        return data


def exact_urls(identity, version):
    key, version = identity.lower(), version.lower()
    return (f"{NUGET}-flatcontainer/{key}/{version}/{key}.{version}.nupkg",
            f"{NUGET}/registration5-gz-semver2/{key}/{version}.json")


def get_if_visible(url, limit):
    try:
        return fetch(url, limit)
    except urllib.error.HTTPError as error:
        if error.code != 404:
            raise
        return None


def verification_metadata(url, limit):
    for delay in (0, 1, 2):
        if delay:
            time.sleep(delay)
        data = get_if_visible(url, limit)
        if data is not None:
            return json.loads(data)
    raise ValueError("NuGet package downloaded, verification pending: " + url)


def nuget(identity, version):
    flat, registration = exact_urls(identity, version)
    data = get_if_visible(flat, 128 * 1024**2)
    if data is None:
        if get_if_visible(registration, 65536) is None:
            return None
        raise ValueError(f"registered NuGet package is not yet downloadable: {flat}")
    catalog = verification_metadata(registration, 65536)["catalogEntry"]
    if isinstance(catalog, str):
        if not catalog.startswith(NUGET + "/catalog0/"):
            raise ValueError("unexpected NuGet catalog source")
        catalog = verification_metadata(catalog, 262144)
    if (catalog["id"].lower(), catalog["version"].lower(),
            catalog["packageHashAlgorithm"].upper().replace("-", "")) != (identity.lower(), version.lower(), "SHA512"):
        raise ValueError("incorrect NuGet catalog identity or algorithm")
    return data, catalog["packageHash"]


def acquire(feed, cache, identity, version, offline):
    # A user-supplied feed must never seed the public NuGet trust domain.
    source = "nuget" if not feed else hashlib.sha256(str(feed.resolve()).encode()).hexdigest()
    folder = cache / source / identity / version
    package = packages.package_path(folder, identity, version)
    if not folder.exists():
        if feed:
            path = packages.package_path(feed, identity, version)
            try:
                data = path.read_bytes()
            except FileNotFoundError:
                if not feed.is_dir() or path.is_symlink():
                    raise
                return None
            pin = packages.sidecar_path(path).read_text().strip()
        elif offline:
            return None
        else:
            result = nuget(identity, version)
            if result is None:
                return None
            data, pin = result
        if packages.sha512_sidecar(data) != pin:
            raise ValueError(f"{identity} SHA-512 mismatch")
        folder.parent.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(dir=folder.parent) as temp:
            stage = Path(temp) / "package"
            stage.mkdir()
            (stage / package.name).write_bytes(data)
            (stage / packages.sidecar_path(package).name).write_text(pin)
            try:
                stage.rename(folder)
            except OSError:
                if not folder.is_dir():
                    raise
    return folder, packages.sidecar_path(package).read_text().strip()


def resolve(version, rid, cache, feed=None, offline=False, implementation="auto", workflow=None, module=None):
    if rid != host_rid():
        raise ValueError("requested RID does not match this host")
    order = choices(version, implementation, workflow, module)
    cache = cache.absolute()
    cache.mkdir(mode=0o700, parents=True, exist_ok=True)
    if cache.is_symlink() or (os.name == "posix" and
                              (cache.stat().st_uid != os.getuid() or cache.stat().st_mode & 0o022)):
        raise ValueError("use a private current-user cache")
    cache = cache.resolve()
    for runtime in order:
        identity = "Techne.Loom.Runtime." + ("Rust." if runtime == "rust" else "") + rid
        artifact = acquire(feed, cache / "packages", identity, version, offline)
        if artifact is None:
            if offline and feed is None and runtime == "rust" and len(order) > 1:
                raise FileNotFoundError("offline cache miss cannot establish Rust package absence; "
                                        "select --implementation dotnet explicitly for a cached .NET host")
            continue
        directory, pin = artifact
        app = install(directory, cache / "hosts", runtime, rid, version, pin, consumer=True)
        result = subprocess.run([app, "--guide"], env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"}, capture_output=True, timeout=30, check=True)
        guide = json.loads(result.stdout)
        docs = app.parent / "docs/en"
        path = docs / ("loom-guide.md" if runtime == "rust" else "guides/loom-guide.md")
        if (guide["version"] != version or Path(guide["docs_root"]) != docs
                or Path(guide["guide_path"]) != path or not path.read_bytes()):
            raise ValueError("guide does not match installed runtime")
        return app
    raise FileNotFoundError(f"no verified {order} package available for {version} {rid}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--version", required=True)
    parser.add_argument("--rid", choices=packages.RIDS)
    parser.add_argument("--feed", type=Path, help="trusted local package directory with SHA-512 sidecars")
    parser.add_argument("--cache", type=Path)
    parser.add_argument("--offline", action="store_true", help="use only cache and local feed")
    parser.add_argument("--implementation", choices=("auto", "rust", "dotnet"), default="auto")
    parser.add_argument("--workflow-file", type=Path, help="respect an existing workflow's owner and version")
    parser.add_argument("--mcp", choices=MODULES)
    args = parser.parse_args()
    try:
        user = str(os.getuid()) if os.name == "posix" else "user"
        cache = args.cache or Path(tempfile.gettempdir()) / "TechneLoom/runtime-cache" / user
        app = resolve(args.version, args.rid or host_rid(), cache, args.feed, args.offline,
                      args.implementation, args.workflow_file, args.mcp)
        if args.mcp:
            name = f"loom-{MODULES[args.mcp]}-{args.version}"
            print(json.dumps({"mcpServers": {name: {"command": str(app), "args": [args.mcp, "mcp", "stdio"]}}}))
        else:
            print(app)
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
