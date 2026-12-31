"""Read-only NuGet observations and exact-candidate selection for both publication channels."""
from __future__ import annotations

import argparse
import base64
from concurrent.futures import ThreadPoolExecutor
import gzip
import hashlib
import io
import json
import tempfile
import time
import urllib.error
import urllib.request
import zipfile
from datetime import datetime, timezone
from pathlib import Path

import PublicationResume as resume

NUGET = "https://api.nuget.org/v3"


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


def get(url, limit):
    try:
        return fetch(url, limit)
    except urllib.error.HTTPError as error:
        if error.code != 404:
            raise
        return None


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
    flat, url = exact_urls(name, version)
    result = {"package_id": row["package_id"], "version": row["version"], "provider": "nuget",
              "observed_at": datetime.now(timezone.utc).isoformat()}
    package = fetch(flat, row["candidate_size_bytes"] + (4 << 20))
    leaf = fetch(url, 1 << 20)
    if leaf is None and package is None and not attempted:
        return dict(result, state="confirmed_missing", registration_status=404, package_status=404,
                    attempt_state="never_submitted")
    if leaf is None or package is None:
        reason = "package not yet visible" if package is None else "downloaded, registration pending"
        return dict(result, state="pending", reason=reason)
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
        channel = "beta" if manifest["version"].endswith("-beta") else "stable"
        root = previous / f"{channel}-attempt-{number}"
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


def observe_all(rows, packages, attempted, require_complete, wait_seconds, *, fetch=get):
    """Retry pending rows only. Keep unsigned/unverified downloads out of published evidence."""
    deadline = time.monotonic() + wait_seconds
    proofs = {}
    pending = list(rows)
    with tempfile.TemporaryDirectory() as directory, ThreadPoolExecutor(max_workers=4) as pool:
        def probe(row):
            filename = row["candidate_file"]
            stage = Path(directory) / filename

            def staged_fetch(url, limit):
                if not url.endswith(".nupkg"):
                    return fetch(url, limit)
                if stage.exists():
                    return stage.read_bytes()
                data = fetch(url, limit)
                if data is not None:
                    stage.write_bytes(data)
                return data

            try:
                return observe(row, packages / filename, require_complete or filename in attempted, staged_fetch)
            except urllib.error.HTTPError as error:
                if error.code not in (408, 500, 502, 503, 504):
                    raise
                reason = f"NuGet HTTP {error.code}"
            except (TimeoutError, urllib.error.URLError) as error:
                reason = str(error)
            return dict(package_id=row["package_id"], version=row["version"], provider="nuget",
                        observed_at=datetime.now(timezone.utc).isoformat(), state="pending", reason=reason)

        while pending:
            for proof in pool.map(probe, pending):
                proofs[proof["package_id"]] = proof
            pending = [row for row in pending if proofs[row["package_id"]]["state"] == "pending"]
            remaining = deadline - time.monotonic()
            if not pending or remaining <= 0 or any(p["state"] == "conflict" for p in proofs.values()):
                break
            print("Waiting for NuGet:", {r["package_id"]: proofs[r["package_id"]]["reason"] for r in pending},
                  flush=True)
            time.sleep(min(15, remaining))
    return [proofs[row["package_id"]] for row in rows]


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
    parser.add_argument("--wait-seconds", type=int, default=0, help="retry pending exact packages within this window")
    args = parser.parse_args()
    if args.wait_seconds < 0:
        parser.error("--wait-seconds must be nonnegative")
    manifest = json.loads(args.manifest.read_text())
    fresh = resume.create_candidate_manifest(args.packages, args.version, args.commit)
    for key in ("commit", "version", "packages"):
        if manifest[key] != fresh[key]:
            raise SystemExit(f"frozen candidate drift in {key}")
    attempted = prior_attempts(args.previous, args.run_attempt, manifest)
    args.evidence.mkdir(parents=True, exist_ok=False)
    observations = []
    proofs = observe_all(manifest["packages"], args.packages, attempted, args.require_complete, args.wait_seconds)
    for row, proof in zip(manifest["packages"], proofs, strict=True):
        filename = row["candidate_file"]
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
