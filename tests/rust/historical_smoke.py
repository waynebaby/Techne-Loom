#!/usr/bin/env python3
"""Exercise historical .NET workflow ownership across a runtime switch.

The historical apphost is acquired only at the exact version in the SO package
lock and verified against NuGet's exact registration catalog SHA-512.
"""

from __future__ import annotations

import argparse
import base64
import gzip
import hashlib
import json
import os
import posixpath
import shutil
import stat
import subprocess
import sys
import tempfile
import urllib.parse
import urllib.error
import urllib.request
import zipfile
from datetime import datetime, timezone
from pathlib import Path
from typing import Any
import xml.etree.ElementTree as ET


ROOT = Path(__file__).resolve().parents[2]
LOCK = ROOT / ".agents/skills/loom-skill-enhancement/assets/so-workflow/so-package-lock.json"
PACKAGE_ID = "Techne.Loom.Runtime.linux-x64"
RID = "linux-x64"
NUGET_ROOT = "https://api.nuget.org/v3"
MIN_FREE_FOR_DOWNLOAD = 256 * 1024 * 1024


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, request: Any, response: Any, code: int, msg: str, headers: Any, new_url: str) -> None:
        return None


def http_get(url: str, limit: int | None = None) -> tuple[bytes, Any]:
    request = urllib.request.Request(url, headers={"User-Agent": "Techne-Loom-historical-smoke/1"})
    opener = urllib.request.build_opener(NoRedirect())
    with opener.open(request, timeout=30) as response:
        if response.geturl() != url:
            raise AssertionError(f"NuGet request changed URL: {url} -> {response.geturl()}")
        data = response.read() if limit is None else response.read(limit + 1)
        if limit is not None and len(data) > limit:
            raise AssertionError(f"NuGet metadata exceeded {limit} bytes: {url}")
        return data, response.headers


def package_pin() -> tuple[str, str, str]:
    lock = json.loads(LOCK.read_text(encoding="utf-8"))
    version = lock.get("resolved_version")
    if not isinstance(version, str) or not version:
        raise AssertionError(f"SO package lock has no exact version: {LOCK}")
    package_key = PACKAGE_ID.lower()
    registration_url = f"{NUGET_ROOT}/registration5-gz-semver2/{package_key}/{version}.json"
    body, headers = http_get(registration_url, 64 * 1024)
    if headers.get("Content-Encoding", "").lower() == "gzip":
        body = gzip.decompress(body)
    leaf = json.loads(body)
    catalog_url = leaf.get("catalogEntry")
    if not isinstance(catalog_url, str) or not catalog_url.startswith(NUGET_ROOT + "/catalog0/"):
        raise AssertionError(f"NuGet registration did not provide the expected catalog entry: {leaf!r}")
    catalog_body, catalog_headers = http_get(catalog_url, 256 * 1024)
    if catalog_headers.get("Content-Encoding", "").lower() == "gzip":
        catalog_body = gzip.decompress(catalog_body)
    catalog = json.loads(catalog_body)
    if catalog.get("id", "").lower() != package_key or catalog.get("version", "").lower() != version.lower():
        raise AssertionError("NuGet catalog identity does not match the repository-locked package")
    if catalog.get("packageHashAlgorithm") != "SHA512" or not isinstance(catalog.get("packageHash"), str):
        raise AssertionError("NuGet catalog has no SHA-512 package hash")
    return version, catalog["packageHash"], f"nuget-registration:{catalog_url}"


def invoke(
    apphost: Path,
    store: Path,
    *args: str,
    expect_success: bool = True,
    allowed_returncodes: tuple[int, ...] | None = None,
) -> subprocess.CompletedProcess[str]:
    env = dict(os.environ)
    env["TECHNE_LOOM_ASK_STORE_ROOT"] = str(store)
    result = subprocess.run(
        [str(apphost), *args],
        env={**env, "LOOM_NO_COMPAT_HINT": "1"},
        text=True,
        capture_output=True,
        timeout=120,
        check=False,
    )
    accepted = result.returncode in allowed_returncodes if allowed_returncodes is not None else (result.returncode == 0) == expect_success
    if not accepted:
        raise AssertionError(
            f"unexpected exit {result.returncode}: {apphost} {' '.join(args)}\n"
            f"stdout:\n{result.stdout}\nstderr:\n{result.stderr}"
        )
    return result


def so_properties(output: str) -> list[dict[str, Any]]:
    values: list[dict[str, Any]] = []
    for fragment in output.split("<so_property>")[1:]:
        content, separator, _ = fragment.partition("</so_property>")
        if not separator:
            continue
        try:
            payload = json.loads(content.strip())
        except json.JSONDecodeError:
            continue
        if isinstance(payload, dict):
            values.append(payload)
    return values


def guide_identity(apphost: Path, store: Path) -> tuple[str, dict[str, Any]]:
    result = invoke(apphost, store, "--guide")
    payload = json.loads(result.stdout)
    version = payload.get("version")
    if not isinstance(version, str) or not version:
        raise AssertionError(f"Apphost has no version in --guide output: {apphost}: {payload!r}")
    return version, payload


def rust_identity(apphost: Path, store: Path) -> tuple[str, dict[str, Any]]:
    payload = json.loads(invoke(apphost, store, "--version").stdout)
    version = payload.get("version")
    if payload.get("implementation") != "rust" or not isinstance(version, str) or not version:
        raise AssertionError(f"Unexpected Rust apphost identity: {payload!r}")
    return version, payload


def extract_historical(package_path: Path, expected_hash: str, version: str, destination: Path) -> Path:
    digest = base64.b64encode(hashlib.sha512(package_path.read_bytes()).digest()).decode("ascii")
    if digest != expected_hash:
        raise AssertionError(f"Historical NuGet package SHA-512 mismatch: {package_path}")
    prefix = f"tools/{RID}/"
    wanted = prefix + "loom"
    manifest_name = prefix + "runtime.json"
    with zipfile.ZipFile(package_path) as archive:
        bad = archive.testzip()
        if bad:
            raise AssertionError(f"Historical NuGet archive has a corrupt member: {bad}")
        nuspec_names = [name for name in archive.namelist() if name.lower().endswith(".nuspec")]
        if len(nuspec_names) != 1:
            raise AssertionError(f"Expected exactly one nuspec in historical package: {nuspec_names}")
        nuspec = ET.fromstring(archive.read(nuspec_names[0]))
        metadata = next((element for element in nuspec.iter() if element.tag.rsplit("}", 1)[-1] == "metadata"), None)
        if metadata is None:
            raise AssertionError("Historical NuGet package has no nuspec metadata")
        fields = {element.tag.rsplit("}", 1)[-1]: (element.text or "") for element in metadata}
        if fields.get("id", "").lower() != PACKAGE_ID.lower() or fields.get("version", "").lower() != version.lower():
            raise AssertionError(f"Historical NuGet nuspec identity mismatch: {fields!r}")
        manifest = json.loads(archive.read(manifest_name))
        if (
            manifest.get("package_id") != PACKAGE_ID
            or manifest.get("version") != version
            or manifest.get("rid") != RID
            or manifest.get("entrypoint") != "loom"
        ):
            raise AssertionError(f"Historical runtime manifest identity mismatch: {manifest!r}")
        for info in archive.infolist():
            if not info.filename.startswith(prefix) or info.is_dir():
                continue
            relative = info.filename[len(prefix):]
            if not relative or "\\" in relative or posixpath.isabs(relative) or ".." in relative.split("/"):
                raise AssertionError(f"Unsafe NuGet package path: {info.filename}")
            if (info.external_attr >> 16) & 0o170000 == stat.S_IFLNK:
                raise AssertionError(f"Symlink in historical runtime package: {info.filename}")
            if info.file_size > 512 * 1024 * 1024:
                raise AssertionError(f"Oversized historical runtime entry: {info.filename}")
            target_path = destination / relative
            target_path.parent.mkdir(parents=True, exist_ok=True)
            with archive.open(info) as source, target_path.open("wb") as target:
                shutil.copyfileobj(source, target)
        apphost = destination / "loom"
        if not apphost.is_file() or not (destination / "docs/en/guides/loom-guide.md").is_file():
            raise AssertionError("Historical NuGet package is missing the apphost or English guide files")
    apphost.chmod(apphost.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)
    return apphost


def acquire_historical(version: str, trusted_hash: str, package_override: Path | None, root: Path) -> tuple[Path, dict[str, Any]]:
    package_url = f"https://api.nuget.org/v3-flatcontainer/{PACKAGE_ID.lower()}/{version.lower()}/{PACKAGE_ID.lower()}.{version.lower()}.nupkg"
    if package_override is not None:
        package_path = package_override.resolve()
    else:
        request = urllib.request.Request(package_url, method="HEAD", headers={"User-Agent": "Techne-Loom-historical-smoke/1"})
        with urllib.request.build_opener(NoRedirect()).open(request, timeout=30) as response:
            if response.geturl() != package_url:
                raise AssertionError("NuGet package HEAD request changed host or URL")
            length = int(response.headers.get("Content-Length", "0"))
        if length <= 0:
            raise AssertionError("NuGet did not provide a package Content-Length")
        free = shutil.disk_usage(root).free
        if free < max(MIN_FREE_FOR_DOWNLOAD, length * 5):
            raise RuntimeError(
                f"Not downloading the {length}-byte historical NuGet package: only {free} bytes are free; "
                "pass --package-file from a separately provisioned cache or run with more disk space."
            )
        package_path = root / "historical-runtime.nupkg"
        body, _ = http_get(package_url)
        if len(body) != length:
            raise AssertionError(f"NuGet package size changed during transfer: expected {length}, got {len(body)}")
        package_path.write_bytes(body)
    if not package_path.is_file():
        raise FileNotFoundError(package_path)
    apphost = extract_historical(package_path, trusted_hash, version, root / "historical-runtime")
    return apphost, {
        "package_id": PACKAGE_ID,
        "version": version,
        "rid": RID,
        "source": "nuget-flat-container",
        "package_url": package_url,
        "catalog_sha512_base64": trusted_hash,
        "package_sha512_base64": base64.b64encode(hashlib.sha512(package_path.read_bytes()).digest()).decode("ascii"),
        "package_path": str(package_path),
        "apphost_path": str(apphost),
    }


def workflow_document(version: str) -> dict[str, Any]:
    contract = {
        "version": 1,
        "questionGroups": [{
            "id": "group.historical",
            "title": "Historical workflow recovery",
            "questions": [{
                "id": "question.answer",
                "context": "Confirm recovery across a runtime switch.",
                "intent": "Capture a short response as workflow data.",
                "prompt": "What should the recovered workflow record?",
                "contextPath": "answers.value",
                "type": "text",
                "required": True,
                "constraints": {"minLength": 1, "maxLength": 200},
            }],
        }],
    }
    return {
        "instanceId": "workflow.historical-runtime-recovery-smoke",
        "caseId": "case.historical-runtime-recovery-smoke",
        "runId": "run.historical-runtime-recovery-smoke",
        "runtimeBinding": "dotnet-so",
        "runtimeVersion": version,
        "expressionBinding": {
            "language": "csharp",
            "languageVersion": "12",
            "contractId": "loom.expression.csharp",
            "contractVersion": "1",
            "requiredExpressionCapabilities": [],
            "compileFeedbackContract": "detailedCompileFeedbackV1",
        },
        "startNodeId": "start",
        "currentNodeId": "start",
        "endNodeId": "end",
        "status": "readyToStart",
        "context": {},
        "history": [],
        "activeWaitGroups": [],
        "nodes": {
            "start": {
                "$kind": "state", "id": "start", "name": "Start",
                "description": "Start historical recovery smoke", "workflowPhase": "phase.01",
                "groups": [{"id": "ask-group", "strategy": "firstPass", "transitionIds": ["ask"]}],
            },
            "ask": {
                "$kind": "command", "id": "ask", "name": "Ask for recovery evidence",
                "description": "Collect a workflow-owned answer", "workflowPhase": "phase.01",
                "stepKind": "askUser",
                "command": {"kind": "tool", "name": "historical-recovery-smoke", "parameters": {"requiredInputs": ["answers.value"]}},
                "userInput": contract,
                "guardExpression": {"kind": "predicate", "source": "true", "resultType": "bool"},
                "passExpression": {"kind": "predicate", "source": "true", "resultType": "bool"},
                "targetNodeId": "end", "outputPath": "answers",
            },
            "end": {
                "$kind": "state", "id": "end", "name": "End",
                "description": "Finish historical recovery smoke", "workflowPhase": "phase.02", "groups": [],
            },
        },
    }


def post_json(url: str, payload: dict[str, Any], origin: str, token: str | None = None) -> tuple[int, dict[str, Any]]:
    headers = {"Origin": origin, "Content-Type": "application/json"}
    if token is not None:
        headers["Authorization"] = f"Bearer {token}"
    request = urllib.request.Request(url, data=json.dumps(payload).encode("utf-8"), headers=headers, method="POST")
    try:
        with urllib.request.urlopen(request, timeout=5) as response:
            return response.status, json.loads(response.read())
    except urllib.error.HTTPError as error:
        return error.code, json.loads(error.read())


def expect_switch_rejected(apphost: Path, store: Path, workflow_file: Path, before: bytes, name: str) -> dict[str, Any]:
    result = invoke(apphost, store, "skill", "run", "--workflow-file", str(workflow_file), expect_success=False)
    after = workflow_file.read_bytes()
    diagnostic = result.stderr + result.stdout
    if after != before or "incompatible workflow runtime" not in diagnostic:
        raise AssertionError(f"{name} did not reject the historical pending workflow unchanged: {diagnostic}")
    return {"runtime": name, "rejected": True, "workflow_unchanged": True, "workflow_sha256": hashlib.sha256(after).hexdigest()}


def run_recovery(historical: Path, current_dotnet: Path, rust: Path, root: Path, historical_version: str,
                 current_dotnet_version: str, rust_version: str, package_evidence: dict[str, Any]) -> dict[str, Any]:
    historical_store = root / "cache-historical-dotnet"
    current_dotnet_store = root / "cache-current-dotnet"
    rust_store = root / "cache-native-rust"
    for store in (historical_store, current_dotnet_store, rust_store):
        store.mkdir()
    workflow_file = root / "historical-pending-workflow.json"
    contract_source = ROOT / ".agents/skills/loom-skill-enhancement/assets/so-workflow/contract.json"
    if not contract_source.is_file():
        raise FileNotFoundError(f"SO owning contract is missing: {contract_source}")
    contract_file = root / "historical-contract.json"
    contract = json.loads(contract_source.read_text(encoding="utf-8"))
    contract["context_fields"]["fields"].append({
        "path": "answers",
        "type": "object",
        "nullable": True,
        "owner": "agent",
        "description": "Typed response from the historical recovery Ask smoke.",
    })
    contract_file.write_text(json.dumps(contract, indent=2) + "\n", encoding="utf-8")
    workflow = workflow_document(historical_version)
    workflow["contractBinding"] = {
        "path": str(contract_file),
        "format": "json",
        "assetRootPath": str(root),
    }
    workflow_file.write_text(json.dumps(workflow, indent=2) + "\n", encoding="utf-8")
    invoke(historical, historical_store, "skill", "compile", "--workflow-file", str(workflow_file))
    started_result = invoke(
        historical, historical_store, "skill", "run", "--workflow-file", str(workflow_file),
        "--operation-id", "historical-pending-run-1",
        allowed_returncodes=(0, 3),
    )
    try:
        started = json.loads(started_result.stdout)
    except json.JSONDecodeError:
        started = {}
    ask = started.get("ask")
    if not isinstance(ask, dict):
        ask_user = next((item for item in so_properties(started_result.stdout) if item.get("type") == "ask_user"), None)
        endpoints = (ask_user or {}).get("payload", {}).get("endpoints", [])
        if endpoints:
            ask = {"askId": endpoints[0].get("askId"), "url": endpoints[0].get("url")}
    if not isinstance(ask, dict) or not isinstance(ask.get("askId"), str) or not isinstance(ask.get("url"), str):
        raise AssertionError(f"Historical .NET did not persist an Ask wait: {started!r}")
    ask_id, ask_url = ask["askId"], ask["url"]
    state_bytes = workflow_file.read_bytes()
    state = json.loads(state_bytes)
    # The SO contract owns transitionId on the group and waitId on each attempt.
    waits = [entry["waitId"] for group in state.get("activeWaitGroups", [])
             if group.get("transitionId") == "ask" and not group.get("completed")
             for entry in group.get("entries", []) if not entry.get("completed") and entry.get("waitId")]
    if state.get("status") != "waitingExternal" or len(waits) != 1:
        raise AssertionError("Historical run did not persist an owned pending Ask wait")

    selection = json.loads(invoke(rust, rust_store, "runtime", "resolve", "--describe",
                                  "--version", historical_version, "--workflow-file", str(workflow_file),
                                  "--mcp", "skill").stdout)
    if selection["implementation"] != "dotnet" or selection["version"] != historical_version:
        raise AssertionError("the saved managed session lost its owner")

    rejection_results = [
        expect_switch_rejected(current_dotnet, current_dotnet_store, workflow_file, state_bytes, "current-dotnet"),
        expect_switch_rejected(rust, rust_store, workflow_file, state_bytes, "native-rust"),
    ]
    parsed = urllib.parse.urlsplit(ask_url)
    if parsed.scheme != "http" or parsed.hostname != "127.0.0.1" or not parsed.port:
        raise AssertionError(f"Historical Ask endpoint is not loopback-only: {ask_url}")
    origin = f"{parsed.scheme}://{parsed.netloc}"
    pairing_code = urllib.parse.parse_qs(parsed.fragment).get("pair", [None])[0]
    if not pairing_code:
        raise AssertionError("Historical Ask endpoint has no pairing code")
    status, session = post_json(origin + "/api/session", {"pairingCode": pairing_code}, origin)
    token = session.get("token") if status == 200 else None
    if not isinstance(token, str) or not token:
        raise AssertionError(f"Could not pair with historical workflow Ask: HTTP {status} {session!r}")
    answer = "Recovered by the original .NET owner after both runtime switches were rejected."
    status, receipt = post_json(origin + "/api/submit", {
        "expectedGeneration": 0,
        "operationId": "historical-owner-recovery-1",
        "answers": {"question.answer": {"value": answer}},
    }, origin, token)
    if status != 200 or receipt.get("generation") != 1:
        raise AssertionError(f"Historical Ask submission failed: HTTP {status} {receipt!r}")
    if workflow_file.read_bytes() != state_bytes:
        raise AssertionError("Ask worker or switched runtimes changed the workflow before owner recovery")

    invoke(
        historical, historical_store, "skill", "resume", "--workflow-file", str(workflow_file),
        "--ask-id", ask_id,
    )
    final_bytes = workflow_file.read_bytes()
    final_state = json.loads(final_bytes)
    if final_state.get("status") != "succeeded":
        raise AssertionError("Original historical owner failed to recover its workflow")
    if final_state.get("context", {}).get("answers", {}).get("answers", {}).get("value") != answer:
        raise AssertionError("Original owner recovery did not retain the submitted answer")
    return {
        "workflow_path": str(workflow_file),
        "historical_runtime_binding": "dotnet-so",
        "historical_runtime_version": historical_version,
        "pending_status": state["status"],
        "pending_wait_id": waits[0],
        "ask_id": ask_id,
        "pending_workflow_sha256": hashlib.sha256(state_bytes).hexdigest(),
        "runtime_switches": rejection_results,
        "owner_recovery_status": final_state["status"],
        "owner_recovered": True,
        "final_workflow_sha256": hashlib.sha256(final_bytes).hexdigest(),
        "separate_ask_store_roots": {
            "historical_dotnet": str(historical_store),
            "current_dotnet": str(current_dotnet_store),
            "native_rust": str(rust_store),
        },
        "historical_package": package_evidence,
    }


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("current_dotnet_apphost", type=Path)
    parser.add_argument("native_rust_apphost", type=Path)
    parser.add_argument("--package-file", type=Path, help="already acquired exact historical NuGet package")
    parser.add_argument("--evidence-file", type=Path, default=Path("historical-smoke-evidence.json"))
    args = parser.parse_args()
    current_dotnet = args.current_dotnet_apphost.resolve()
    rust = args.native_rust_apphost.resolve()
    if not current_dotnet.is_file() or not rust.is_file():
        parser.error("current .NET and native Rust apphost paths must exist")

    version, trusted_hash, hash_source = package_pin()
    with tempfile.TemporaryDirectory(prefix="loom-historical-runtime-smoke-") as temporary:
        root = Path(temporary)
        historical_dir = root / "historical-runtime"
        historical_dir.mkdir()
        historical, package_evidence = acquire_historical(version, trusted_hash, args.package_file, root)
        historical_store = root / "identity-cache-historical"
        current_store = root / "identity-cache-current"
        rust_store = root / "identity-cache-rust"
        for store in (historical_store, current_store, rust_store):
            store.mkdir()
        historical_version, historical_guide = guide_identity(historical, historical_store)
        current_version, current_guide = guide_identity(current_dotnet, current_store)
        rust_version, rust_payload = rust_identity(rust, rust_store)
        if historical_version != version:
            raise AssertionError(f"Published historical apphost reports {historical_version}, expected locked {version}")
        if current_version == historical_version:
            raise AssertionError("Current .NET apphost is not a distinct version from the locked historical runtime")
        package_evidence["trusted_hash_source"] = hash_source
        evidence = {
            "schema": "loom.historical-runtime-smoke.v1",
            "recorded_at_utc": datetime.now(timezone.utc).isoformat(),
            "historical_runtime": {"package_id": PACKAGE_ID, "version": historical_version, "guide": historical_guide},
            "current_dotnet_runtime": {"version": current_version, "guide": current_guide, "apphost": str(current_dotnet)},
            "native_rust_runtime": {"version": rust_version, "identity": rust_payload, "apphost": str(rust)},
            "result": run_recovery(historical, current_dotnet, rust, root, historical_version,
                                   current_version, rust_version, package_evidence),
        }
        evidence_path = args.evidence_file.resolve()
        evidence_path.parent.mkdir(parents=True, exist_ok=True)
        evidence_path.write_text(json.dumps(evidence, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(evidence, indent=2))
    print(f"Historical owner recovery evidence: {evidence_path}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
