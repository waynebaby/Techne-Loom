#!/usr/bin/env python3
"""Verify runtime upgrade/rollback version isolation on persisted workflows."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

import runtime_smoke


from runtime_smoke import response_json

def command(apphost: Path, *arguments: str, expected_success: bool) -> subprocess.CompletedProcess[str]:
    result = subprocess.run(
        [str(apphost), *arguments],
        env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"},
        text=True,
        capture_output=True,
        check=False,
        timeout=15,
    )
    blocked = result.returncode == 3
    if blocked and response_json(result).get("status") != "blocked":
        raise AssertionError(f"exit 3 lacked blocked response: {result.stdout}")
    if ((result.returncode == 0 or blocked) != expected_success):
        raise AssertionError(
            f"unexpected exit {result.returncode}: {apphost} {' '.join(arguments)}\n"
            f"stdout: {result.stdout}\nstderr: {result.stderr}"
        )
    return result


def apphost_identity(apphost: Path) -> tuple[str, str]:
    result = command(apphost, "--version", expected_success=True)
    identity = json.loads(result.stdout)
    implementation = identity.get("implementation")
    version = identity.get("version")
    if implementation != "rust" or not isinstance(version, str) or not version:
        raise AssertionError(f"Unexpected Rust apphost identity from {apphost}: {identity}")
    return implementation, version


def expect_rejected_unchanged(apphost: Path, workflow_file: Path, reason: str) -> None:
    before = workflow_file.read_bytes()
    result = command(
        apphost,
        "skill",
        "run",
        "--workflow-file",
        str(workflow_file),
        expected_success=False,
    )
    after = workflow_file.read_bytes()
    if after != before:
        raise AssertionError(f"{reason} rejection changed workflow bytes")
    diagnostic = result.stderr + result.stdout
    if "incompatible workflow runtime" not in diagnostic:
        raise AssertionError(f"{reason} rejection had an unexpected diagnostic: {diagnostic}")


def recover(apphost: Path, workflow_file: Path) -> None:
    result = command(
        apphost,
        "skill",
        "run",
        "--workflow-file",
        str(workflow_file),
        expected_success=True,
    )
    payload = response_json(result)
    if payload.get("status") not in ("blocked", "waitingExternal"):
        raise AssertionError(f"Valid runtime did not recover workflow execution: {payload}")
    persisted = json.loads(workflow_file.read_text(encoding="utf-8"))
    if persisted.get("status") != "waitingExternal":
        raise AssertionError("Valid runtime did not persist the recovered workflow state")


def single_apphost_checks(apphost: Path, root: Path, version: str) -> None:
    root.mkdir(parents=True, exist_ok=True)
    workflow_file = runtime_smoke.build_workflow(
        apphost, "skill", root, version, "return (true) == true", "return (true) == true"
    )
    original = json.loads(workflow_file.read_text(encoding="utf-8"))

    wrong_version = dict(original)
    wrong_version["runtimeVersion"] = f"{version}-rollback-probe"
    workflow_file.write_text(json.dumps(wrong_version, separators=(",", ":")), encoding="utf-8")
    expect_rejected_unchanged(apphost, workflow_file, "wrong-version")

    wrong_implementation = dict(original)
    wrong_implementation["runtimeBinding"] = "dotnet-so"
    workflow_file.write_text(json.dumps(wrong_implementation, separators=(",", ":")), encoding="utf-8")
    expect_rejected_unchanged(apphost, workflow_file, "wrong-implementation")

    workflow_file.write_text(json.dumps(original, indent=2) + "\n", encoding="utf-8")
    recover(apphost, workflow_file)


def two_apphost_checks(first: Path, second: Path, root: Path, first_version: str, second_version: str) -> None:
    if first_version == second_version:
        raise AssertionError("The optional second apphost must have a distinct package version")
    first_root = root / "first-version-workflow"
    second_root = root / "second-version-workflow"
    first_root.mkdir(parents=True, exist_ok=True)
    second_root.mkdir(parents=True, exist_ok=True)
    first_workflow = runtime_smoke.build_workflow(
        first, "skill", first_root, first_version, "return (true) == true", "return (true) == true"
    )
    expect_rejected_unchanged(second, first_workflow, "upgrade/rollback cross-version")
    recover(first, first_workflow)

    second_workflow = runtime_smoke.build_workflow(
        second, "skill", second_root, second_version, "return (true) == true", "return (true) == true"
    )
    expect_rejected_unchanged(first, second_workflow, "rollback/upgrade cross-version")
    recover(second, second_workflow)


def main() -> int:
    if len(sys.argv) not in (2, 3):
        raise SystemExit("Usage: rollback_smoke.py RUST_APPHOST [SECOND_RUST_APPHOST]")
    apphosts = [Path(value).resolve() for value in sys.argv[1:]]
    for apphost in apphosts:
        if not apphost.is_file():
            raise SystemExit(f"Rust apphost not found: {apphost}")
    first_identity = apphost_identity(apphosts[0])
    second_identity = apphost_identity(apphosts[1]) if len(apphosts) == 2 else None
    with tempfile.TemporaryDirectory(prefix="loom-rust-rollback-smoke-") as temporary:
        root = Path(temporary)
        single_apphost_checks(apphosts[0], root, first_identity[1])
        if second_identity is not None:
            two_apphost_checks(apphosts[0], apphosts[1], root, first_identity[1], second_identity[1])
    print("Rust workflow version isolation and valid recovery smoke passed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
