#!/usr/bin/env python3
"""Run explicit process operations for a conformance case and preserve evidence."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import shlex
import subprocess
import sys
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parent

class CaseError(ValueError):
    pass

def _digest(path: Path) -> str | None:
    if not path.is_file():
        return None
    return hashlib.sha256(path.read_bytes()).hexdigest()

def _snapshot(workspace: Path, paths: list[str]) -> dict[str, dict[str, Any]]:
    result: dict[str, dict[str, Any]] = {}
    for raw in paths:
        path = (workspace / raw).resolve()
        if path != workspace and workspace not in path.parents:
            raise CaseError(f"observed path escapes workspace: {raw}")
        result[raw] = {"exists": path.exists(), "sha256": _digest(path) if path.is_file() else None}
    return result

def _format_arg(arg: str, values: dict[str, str]) -> str:
    try:
        return arg.format_map(values)
    except KeyError as exc:
        raise CaseError(f"unsupported command placeholder: {exc.args[0]}") from exc

def run_case(case_path: Path, workspace: Path, artifact_root: Path, apphost: Path) -> Path:
    case_path = case_path.resolve()
    workspace = workspace.resolve()
    artifact_root = artifact_root.resolve()
    apphost = apphost.resolve()
    if not case_path.is_file():
        raise CaseError(f"case file does not exist: {case_path}")
    case = json.loads(case_path.read_text(encoding="utf-8"))
    if case.get("schema_version") != "loom-conformance-case.v1":
        raise CaseError("unsupported case schema")
    if case.get("status") == "paired-executable":
        raise CaseError(f"This case needs the paired runner {case['comparison_runner']}")
    if case.get("status") != "executable":
        raise CaseError("case is inventory-only; reviewed inputs and expected baseline are required")
    if not apphost.is_file() or not os.access(apphost, os.X_OK):
        raise CaseError(f"real executable apphost is unavailable: {apphost}")
    execution = case.get("execution")
    if not isinstance(execution, dict) or not isinstance(execution.get("operations"), list) or not execution["operations"]:
        raise CaseError("case must define a non-empty execution.operations array")
    case_id = case.get("id")
    if not isinstance(case_id, str) or not case_id or any(c not in "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789-_" for c in case_id):
        raise CaseError("invalid case id")
    out_dir = artifact_root / case_id
    if out_dir.exists():
        raise CaseError(f"artifact directory already exists (evidence is immutable): {out_dir}")
    out_dir.mkdir(parents=True)
    source_inputs = case_path.parent / "inputs"
    if source_inputs.exists():
        import shutil
        shutil.copytree(source_inputs, out_dir / "inputs")
    evidence: dict[str, Any] = {"case_id": case_id, "apphost_sha256": _digest(apphost), "platform": sys.platform, "operations": []}
    observe = execution.get("observe_paths", [])
    if not isinstance(observe, list) or not all(isinstance(x, str) for x in observe):
        raise CaseError("execution.observe_paths must be an array of workspace-relative strings")
    for index, operation in enumerate(execution["operations"], 1):
        argv = operation.get("argv")
        if not isinstance(argv, list) or not all(isinstance(x, str) for x in argv):
            raise CaseError(f"operation {index} argv must be an array of strings")
        values = {"workspace": str(workspace), "case_dir": str(case_path.parent), "artifact_dir": str(out_dir), "apphost": str(apphost)}
        command = [_format_arg(x, values) for x in argv]
        if not command or Path(command[0]).resolve() != apphost:
            raise CaseError(f"operation {index} must invoke the selected real apphost directly")
        stdin_file = operation.get("stdin_file")
        stdin_data = None
        if stdin_file is not None:
            input_path = (case_path.parent / stdin_file).resolve()
            if case_path.parent.resolve() not in input_path.parents:
                raise CaseError(f"operation {index} stdin file escapes case directory")
            stdin_data = input_path.read_bytes()
        before = _snapshot(workspace, observe)
        completed = subprocess.run(command, env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"}, cwd=workspace, input=stdin_data, capture_output=True, check=False)
        after = _snapshot(workspace, observe)
        prefix = out_dir / f"operation-{index:02d}"
        (prefix.with_suffix(".stdout")).write_bytes(completed.stdout)
        (prefix.with_suffix(".stderr")).write_bytes(completed.stderr)
        recorded_argv = ["{apphost}" if index == 0 else value for index, value in enumerate(command)]
        row = {"argv": recorded_argv, "exit_code": completed.returncode, "state_before": before, "state_after": after, "stdout_file": f"{prefix.name}.stdout", "stderr_file": f"{prefix.name}.stderr"}
        expected = operation.get("expected")
        if expected is not None:
            mismatches = []
            if "exit_code" in expected and expected["exit_code"] != completed.returncode:
                mismatches.append("exit_code")
            if "stdout" in expected:
                pinned = expected["stdout"]
                if "{package_version}" in pinned:
                    # Use the build input, never a value obtained from the process
                    # being checked. The original local dev host defaults to 0.1.0.
                    version = os.environ.get("LOOM_PACKAGE_VERSION", "0.1.0")
                    if not version:
                        raise CaseError("LOOM_PACKAGE_VERSION must not be empty")
                    row["expected_package_version"] = version
                    pinned = pinned.replace("{package_version}", version)
                if pinned.encode("utf-8") != completed.stdout:
                    mismatches.append("stdout")
            if "stderr" in expected and expected["stderr"].encode("utf-8") != completed.stderr:
                mismatches.append("stderr")
            row["expected_match"] = not mismatches
            row["mismatches"] = mismatches
        evidence["operations"].append(row)
    evidence_path = out_dir / "evidence.json"
    evidence_path.write_text(json.dumps(evidence, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    if any(not item.get("expected_match", True) for item in evidence["operations"]):
        raise CaseError(f"observed output differs from pinned baseline; evidence saved to {evidence_path}")
    return evidence_path

def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("case", type=Path)
    parser.add_argument("--workspace", type=Path, required=True)
    parser.add_argument("--artifacts", type=Path, required=True)
    parser.add_argument("--apphost", type=Path, required=True)
    args = parser.parse_args()
    try:
        evidence = run_case(args.case, args.workspace, args.artifacts, args.apphost)
    except (CaseError, OSError, json.JSONDecodeError) as exc:
        print(f"conformance runner error: {exc}", file=sys.stderr)
        return 2
    print(evidence)
    return 0

if __name__ == "__main__":
    raise SystemExit(main())
