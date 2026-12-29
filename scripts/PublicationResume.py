"""Create offline manifests for fail-closed partial NuGet publication recovery.

This tool only inspects local candidates and observation files. It never opens
a network connection, uploads a package, reads credentials, or retries publish.
"""

from __future__ import annotations

import argparse
import base64
import hashlib
import json
import re
import sys
from xml.etree import ElementTree
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

import RustCandidate


SCHEMA = "techne-loom-publication-resume-v1"
COMMIT_PATTERN = re.compile(r"^(?:[0-9a-f]{40}|[0-9a-f]{64})$", re.IGNORECASE)
HEX_256 = re.compile(r"^[0-9a-f]{64}$", re.IGNORECASE)


def _digest(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _need(condition: bool, message: str) -> None:
    if not condition:
        raise ValueError(message)


def _utc(value: Any) -> str:
    _need(isinstance(value, str) and value, "observation timestamp is missing")
    try:
        parsed = datetime.fromisoformat(value.replace("Z", "+00:00"))
    except ValueError as error:
        raise ValueError("observation timestamp is not ISO-8601") from error
    _need(parsed.tzinfo is not None and parsed.utcoffset() == timezone.utc.utcoffset(parsed),
          "observation timestamp must be UTC")
    return value


def _evidence(path_value: Any, digest_value: Any, evidence_root: Path) -> tuple[dict[str, str], dict[str, Any]]:
    _need(isinstance(path_value, str) and path_value, "observation evidence_file is required")
    _need(isinstance(digest_value, str) and HEX_256.fullmatch(digest_value),
          "observation evidence_sha256 must be a SHA-256 hex digest")
    supplied = Path(path_value)
    path = supplied.resolve(strict=True) if supplied.is_absolute() else (evidence_root / supplied).resolve(strict=True)
    _need(path.is_file(), "observation evidence_file must be a readable file")
    data = path.read_bytes()
    actual = _digest(data)
    _need(actual == digest_value.lower(), "observation evidence file digest mismatch")
    try:
        document = json.loads(data)
    except (json.JSONDecodeError, UnicodeDecodeError) as error:
        raise ValueError("observation evidence_file must contain JSON evidence") from error
    _need(isinstance(document, dict), "observation evidence_file must contain a JSON object")
    try:
        relative = path.relative_to(evidence_root.resolve())
    except ValueError:
        relative = path
    return {"path": str(relative), "sha256": actual}, document


def _candidate_records(packages_dir: Path, version: str) -> list[dict[str, Any]]:
    paths = RustCandidate.validate(version, packages_dir)
    expected = len(RustCandidate.ACTIVE_RUNTIME_IDS) + len(RustCandidate.RUST_RUNTIME_IDS) + 1
    _need(len(paths) == expected == 17, "candidate validation did not return the exact 17-package closure")
    records: list[dict[str, Any]] = []
    for path in paths:
        package_id, actual_version, files = RustCandidate.read_package_identity(path)
        _need(actual_version == version, f"candidate version drift in {path.name}")
        RustCandidate.validate_sidecar(path)
        _validate_license_metadata(package_id, files)
        data = path.read_bytes()
        rid = None
        if package_id.startswith("Techne.Loom.Runtime.Rust."):
            rid = package_id.removeprefix("Techne.Loom.Runtime.Rust.")
        elif package_id.startswith("Techne.Loom.Runtime."):
            rid = package_id.removeprefix("Techne.Loom.Runtime.")
        records.append({
            "package_id": package_id,
            "version": actual_version,
            "rid": rid,
            "candidate_file": path.name,
            "candidate_sha512": RustCandidate.sha512_sidecar(data).strip(),
            "candidate_size_bytes": len(data),
        })
    _need(len({item["package_id"].casefold() for item in records}) == 17,
          "candidate closure contains duplicate package identities")
    return sorted(records, key=lambda item: item["package_id"].casefold())


def _validate_license_metadata(package_id: str, files: dict[str, bytes]) -> None:
    nuspecs = [content for name, content in files.items() if name.lower().endswith(".nuspec")]
    _need(len(nuspecs) == 1, f"{package_id} must contain exactly one nuspec")
    try:
        root = ElementTree.fromstring(nuspecs[0])
    except ElementTree.ParseError as error:
        raise ValueError(f"{package_id} contains invalid nuspec XML: {error}") from error
    metadata = next((node for node in root.iter() if node.tag.split("}")[-1] == "metadata"), None)
    _need(metadata is not None, f"{package_id} nuspec is missing metadata")
    license_node = next((node for node in metadata if node.tag.split("}")[-1] == "license"), None)
    license_url = next((node.text for node in metadata if node.tag.split("}")[-1] == "licenseUrl"), None)
    expected_url = ("https://aka.ms/deprecateLicenseUrl" if package_id in RustCandidate.RUST_RUNTIME_IDS
                    else "https://licenses.nuget.org/MIT")
    _need(license_url == expected_url,
          f"{package_id} nuspec has the wrong or missing licenseUrl")
    if package_id in RustCandidate.RUST_RUNTIME_IDS:
        rid = package_id.removeprefix("Techne.Loom.Runtime.Rust.")
        _need(license_node is not None and license_node.get("type") == "file"
              and (license_node.text or "").strip() == "LICENSE",
              f"{package_id} must declare file-based LICENSE metadata")
        package_license = files.get(f"tools/{rid}/LICENSE")
        root_license = files.get("LICENSE")
        canonical_license = (RustCandidate.REPOSITORY_ROOT / "LICENSE").read_bytes()
        _need(package_license == canonical_license and root_license == canonical_license,
              f"{package_id} LICENSE files differ from the repository license")
    else:
        _need(license_node is not None and license_node.get("type") == "expression"
              and (license_node.text or "").strip() == "MIT",
              f"{package_id} must declare SPDX expression MIT")


def create_candidate_manifest(packages_dir: Path, version: str, commit: str) -> dict[str, Any]:
    """Validate local exact packages and freeze commit/version/hash provenance."""
    RustCandidate.validate_version(version)
    _need(isinstance(commit, str) and COMMIT_PATTERN.fullmatch(commit),
          "commit must be a full 40- or 64-character Git object id")
    package_root = packages_dir.resolve(strict=True)
    _need(package_root.is_dir(), "candidate package root must be a directory")
    records = _candidate_records(package_root, version)
    body = {"schema": SCHEMA, "manifest_kind": "candidate", "commit": commit.lower(),
            "version": version, "package_count": len(records),
            "candidate_directory": str(package_root), "packages": records}
    body["candidate_manifest_sha256"] = _digest(json.dumps(body, sort_keys=True, separators=(",", ":")).encode())
    return body


def _validated_observation(record: dict[str, Any], observation: dict[str, Any], evidence_root: Path) -> dict[str, Any]:
    package_id = record["package_id"]
    state = observation.get("state")
    if observation.get("package_id") != package_id or observation.get("version") != record["version"]:
        return {"package_id": package_id, "state": "conflict",
                "reason": "observation package identity or exact version differs from the candidate"}
    try:
        evidence, proof = _evidence(observation.get("evidence_file"), observation.get("evidence_sha256"), evidence_root)
        observed_at = _utc(observation.get("observed_at"))
    except (OSError, ValueError) as error:
        return {"package_id": package_id, "state": "conflict", "reason": str(error)}
    if (proof.get("package_id") != package_id or proof.get("version") != record["version"]
            or proof.get("state") != state):
        return {"package_id": package_id, "state": "conflict",
                "reason": "evidence identity or state differs from observation"}
    if state in ("pending", "conflict"):
        if not observation.get("reason"):
            return {"package_id": package_id, "state": "conflict", "reason": "blocking observation must include a reason"}
        return {"package_id": package_id, "state": state, "reason": str(observation["reason"]),
                "observed_at": observed_at, "evidence": evidence}

    if state == "confirmed_missing":
        is_confirmed = (observation.get("provider") == "nuget"
                        and type(observation.get("registration_status")) is int
                        and observation["registration_status"] == 404
                        and type(observation.get("package_status")) is int
                        and observation["package_status"] == 404
                        and observation.get("attempt_state") in ("never_submitted", "rejected_before_acceptance"))
        proof_confirms = (proof.get("provider") == "nuget"
                          and proof.get("registration_status") == 404
                          and proof.get("package_status") == 404
                          and proof.get("attempt_state") in ("never_submitted", "rejected_before_acceptance"))
        if not is_confirmed or not proof_confirms:
            return {"package_id": package_id, "state": "conflict",
                    "reason": "missing status requires exact-version NuGet registration and package 404 evidence"}
        return {"package_id": package_id, "state": "confirmed_missing", "observed_at": observed_at,
                "provider": "nuget", "evidence": evidence}

    if state != "accepted":
        return {"package_id": package_id, "state": "unobserved", "reason": "observation state is unknown"}
    provider = observation.get("provider")
    if provider not in ("nuget", "github"):
        return {"package_id": package_id, "state": "conflict", "reason": "accepted source must be nuget or github"}
    if observation.get("content_matches_candidate") is not True:
        return {"package_id": package_id, "state": "conflict", "reason": "accepted content was not verified against the frozen candidate"}
    try:
        package_hash = observation.get("package_hash")
        downloaded_hash = observation.get("download_sha512")
        _need(isinstance(package_hash, str) and isinstance(downloaded_hash, str),
              "accepted package hash evidence is incomplete")
        decoded = base64.b64decode(package_hash, validate=True)
        _need(len(decoded) == 64, "accepted package_hash is not a SHA-512 base64 value")
        _need(downloaded_hash == package_hash, "downloaded bytes do not match authoritative source hash")
        if provider == "github":
            _need(package_hash == record["candidate_sha512"],
                  "GitHub package bytes differ from the frozen candidate SHA-512 sidecar")
        _need(proof.get("provider") == provider and proof.get("package_hash") == package_hash
              and proof.get("download_sha512") == downloaded_hash
              and proof.get("content_matches_candidate") is True,
              "accepted evidence does not attest source hash and candidate content")
    except (ValueError, TypeError) as error:
        return {"package_id": package_id, "state": "conflict", "reason": str(error)}
    return {"package_id": package_id, "state": "accepted", "provider": provider,
            "observed_at": observed_at, "package_hash": package_hash,
            "content_matches_candidate": True, "evidence": evidence}


def build_decision_manifest(candidate: dict[str, Any], observations: list[dict[str, Any]],
                            evidence_root: Path) -> dict[str, Any]:
    """Classify all exact packages; only confirmed missing packages can resume."""
    _need(isinstance(candidate, dict) and candidate.get("schema") == SCHEMA
          and candidate.get("manifest_kind") == "candidate", "unsupported candidate manifest")
    records = candidate.get("packages")
    _need(isinstance(records, list) and len(records) == 17, "candidate manifest must contain 17 packages")
    claimed_digest = candidate.get("candidate_manifest_sha256")
    unsigned = dict(candidate)
    unsigned.pop("candidate_manifest_sha256", None)
    actual_digest = _digest(json.dumps(unsigned, sort_keys=True, separators=(",", ":")).encode())
    _need(isinstance(claimed_digest, str) and claimed_digest == actual_digest,
          "candidate manifest digest mismatch")
    _need(isinstance(candidate.get("commit"), str) and COMMIT_PATTERN.fullmatch(candidate["commit"]),
          "candidate manifest commit is invalid")
    RustCandidate.validate_version(candidate.get("version", ""))
    _need(isinstance(observations, list), "observations must be an array")
    expected = {record.get("package_id"): record for record in records if isinstance(record, dict)}
    _need(len(expected) == 17, "candidate manifest package identities are incomplete or duplicated")
    exact_ids = {item.casefold() for item in (*RustCandidate.ACTIVE_RUNTIME_IDS,
                                               *RustCandidate.RUST_RUNTIME_IDS, RustCandidate.LIBRARY_ID)}
    _need({str(item).casefold() for item in expected} == exact_ids,
          "candidate manifest does not describe the exact 17 package IDs")
    _need(all(record.get("version") == candidate["version"]
              and isinstance(record.get("candidate_sha512"), str)
              and isinstance(record.get("candidate_size_bytes"), int)
              and record["candidate_size_bytes"] > 0 for record in expected.values()),
          "candidate manifest contains version or package provenance drift")
    by_id: dict[str, dict[str, Any]] = {}
    unexpected: list[str] = []
    for observation in observations:
        _need(isinstance(observation, dict), "each package observation must be an object")
        package_id = observation.get("package_id")
        if package_id not in expected:
            unexpected.append(str(package_id))
            continue
        if package_id in by_id:
            return {"schema": SCHEMA, "manifest_kind": "decision", "status": "blocked",
                    "reason": f"duplicate observations for package {package_id}",
                    "candidate_manifest_sha256": candidate.get("candidate_manifest_sha256"),
                    "recoverable_package_ids": [], "packages": []}
        by_id[package_id] = observation
    classified = []
    for package_id in sorted(expected, key=str.casefold):
        observation = by_id.get(package_id)
        if observation is None:
            classified.append({"package_id": package_id, "state": "unobserved",
                               "reason": "no authoritative observation supplied"})
        else:
            classified.append(_validated_observation(expected[package_id], observation, evidence_root))
    if unexpected:
        classified.extend({"package_id": item, "state": "conflict", "reason": "observation is outside the exact candidate closure"}
                          for item in unexpected)
    states = {item["state"] for item in classified}
    blocked = bool(unexpected) or bool(states & {"pending", "conflict", "unobserved"})
    missing = [item["package_id"] for item in classified if item["state"] == "confirmed_missing"]
    if blocked:
        status = "blocked"
    elif missing:
        status = "ready_to_resume"
    else:
        status = "complete"
    return {"schema": SCHEMA, "manifest_kind": "decision", "status": status,
            "commit": candidate["commit"], "version": candidate["version"],
            "candidate_manifest_sha256": candidate["candidate_manifest_sha256"],
            "recoverable_package_ids": missing if status == "ready_to_resume" else [],
            "packages": classified,
            "recovery_rule": "upload only listed confirmed_missing packages; inspect every state again immediately before upload"}


def write_manifest(path: Path, value: dict[str, Any]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("x", encoding="utf-8", newline="\n") as stream:
        json.dump(value, stream, indent=2, ensure_ascii=False)
        stream.write("\n")


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    prepare = commands.add_parser("prepare", help="freeze an exact local 17-package candidate")
    prepare.add_argument("--packages-dir", type=Path, required=True)
    prepare.add_argument("--version", required=True)
    prepare.add_argument("--commit", required=True)
    prepare.add_argument("--output-file", type=Path, required=True)
    decide = commands.add_parser("decide", help="classify offline source observations")
    decide.add_argument("--candidate-manifest", type=Path, required=True)
    decide.add_argument("--observations-file", type=Path, required=True)
    decide.add_argument("--evidence-root", type=Path, default=Path.cwd())
    decide.add_argument("--output-file", type=Path, required=True)
    args = parser.parse_args(argv)
    if args.command == "prepare":
        manifest = create_candidate_manifest(args.packages_dir, args.version, args.commit)
    else:
        candidate = json.loads(args.candidate_manifest.read_text(encoding="utf-8"))
        observations = json.loads(args.observations_file.read_text(encoding="utf-8"))
        manifest = build_decision_manifest(candidate, observations, args.evidence_root.resolve())
    write_manifest(args.output_file, manifest)
    print(json.dumps({"status": manifest.get("status", "prepared"),
                      "manifest_file": str(args.output_file),
                      "recoverable_package_ids": manifest.get("recoverable_package_ids", [])}, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
