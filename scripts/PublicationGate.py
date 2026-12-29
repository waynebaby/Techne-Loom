"""Read-only NuGet observations and exact-candidate selection for beta publication."""
from __future__ import annotations

import argparse
import base64
from ResolveLoomRuntime import fetch as nuget_fetch
import hashlib
import io
import json
import urllib.error

import zipfile
from datetime import datetime, timezone
from pathlib import Path

import PublicationResume as resume


def get(url: str, limit: int) -> bytes | None:
    if not url.startswith(("https://api.nuget.org/v3/", "https://api.nuget.org/v3-flatcontainer/")):
        raise ValueError("unexpected NuGet metadata location")
    try:
        return nuget_fetch(url, limit)
    except urllib.error.HTTPError as error:
        if error.code == 404:
            return None
        raise


def contents(source: Path | io.BytesIO) -> dict[str, str]:
    """Repository signing changes the container. Compare every original member."""
    with zipfile.ZipFile(source) as archive:
        result = {}
        if len(archive.namelist()) != len(set(archive.namelist())):
            raise ValueError("duplicate archive members")
        for item in archive.infolist():
            if item.filename != ".signature.p7s":
                with archive.open(item) as entry:
                    result[item.filename] = hashlib.file_digest(entry, "sha256").hexdigest()
        return result


def observe(row: dict, local: Path, attempted: bool, fetch=get) -> dict:
    name = row["package_id"].lower()
    version = row["version"].lower()
    url = f"https://api.nuget.org/v3/registration5-gz-semver2/{name}/{version}.json"
    flat = f"https://api.nuget.org/v3-flatcontainer/{name}/{version}/{name}.{version}.nupkg"
    result = {"package_id": row["package_id"], "version": row["version"], "provider": "nuget",
              "observed_at": datetime.now(timezone.utc).isoformat()}
    leaf = fetch(url, 1 << 20)
    package = fetch(flat, row["candidate_size_bytes"] + (4 << 20))
    if leaf is None and package is None and not attempted:
        return dict(result, state="confirmed_missing", registration_status=404, package_status=404,
                    attempt_state="never_submitted")
    if leaf is None or package is None:
        return dict(result, state="pending", reason="index or package not visible after a possible upload")
    catalog = json.loads(leaf)["catalogEntry"]
    if isinstance(catalog, str):
        if not catalog.startswith("https://api.nuget.org/v3/catalog0/"):
            raise ValueError("unexpected catalog URL")
        metadata = fetch(catalog, 4 << 20)
        if not metadata:
            return dict(result, state="pending", reason="catalog entry is not visible")
        catalog = json.loads(metadata)
    actual = base64.b64encode(hashlib.sha512(package).digest()).decode()
    if (catalog["id"].lower() != name or catalog["version"].lower() != version
            or catalog["packageHashAlgorithm"].upper().replace("-", "") != "SHA512"
            or catalog["packageHash"] != actual or contents(io.BytesIO(package)) != contents(local)):
        return dict(result, state="conflict", reason="NuGet identity, catalog digest or signed payload differs")
    return dict(result, state="accepted", package_hash=actual, download_sha512=actual, content_matches_candidate=True)


def prior_attempts(previous: Path | None, attempt: int, manifest: dict) -> set[str]:
    """An absent attempt report cannot establish that a package was never sent."""
    if attempt < 1:
        raise ValueError("invalid attempt number")
    names = {row["candidate_file"] for row in manifest["packages"]}
    attempted = set()
    for number in range(1, attempt):
        if previous is None:
            return names
        root = previous / f"beta-attempt-{number}"
        record = root / "attempted.txt"
        decision = root / "preflight" / "decision.json"
        if not record.is_file() or not decision.is_file():
            return names
        if json.loads(decision.read_text())["candidate_manifest_sha256"] != manifest["candidate_manifest_sha256"]:
            raise ValueError("earlier upload belongs to a different candidate")
        attempted.update(record.read_text().splitlines())
        if not attempted.issubset(names):
            raise ValueError("unknown file in previous upload record")
    return attempted


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--manifest", type=Path, required=True)
    parser.add_argument("--packages", type=Path, required=True)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--evidence", type=Path, required=True)
    parser.add_argument("--previous", type=Path)
    parser.add_argument("--run-attempt", type=int, default=1)
    parser.add_argument("--require-complete", action="store_true")
    args = parser.parse_args()
    manifest = json.loads(args.manifest.read_text())
    fresh = resume.create_candidate_manifest(args.packages, args.version, args.commit)
    for key in ("commit", "version", "packages"):
        if manifest[key] != fresh[key]:
            raise SystemExit(f"frozen candidate drift in {key}")
    attempted = prior_attempts(args.previous, args.run_attempt, manifest)
    args.evidence.mkdir(parents=True, exist_ok=False)
    observations = []
    for row in manifest["packages"]:
        filename = row["candidate_file"]
        proof = observe(row, args.packages / filename, filename in attempted or args.require_complete)
        path = args.evidence / (filename + ".json")
        resume.write_manifest(path, proof)
        observations.append(dict(proof, evidence_file=path.name,
                                 evidence_sha256=hashlib.sha256(path.read_bytes()).hexdigest()))
    decision = resume.build_decision_manifest(manifest, observations, args.evidence)
    resume.write_manifest(args.evidence / "decision.json", decision)
    if decision["status"] == "blocked" or (args.require_complete and decision["status"] != "complete"):
        raise SystemExit("publication withheld, inspect decision.json")
    missing = set(decision["recoverable_package_ids"])
    names = [row["candidate_file"] for row in manifest["packages"] if row["package_id"] in missing]
    (args.evidence / "missing.txt").write_text("".join(name + "\n" for name in names))
    print(f"{decision['status']} ({len(names)} missing packages)")


if __name__ == "__main__":
    main()
