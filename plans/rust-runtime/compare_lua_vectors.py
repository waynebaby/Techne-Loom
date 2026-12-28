#!/usr/bin/env python3
"""Compare machine-readable Rust and .NET outcomes for shared D01-D03 Lua vectors."""

from __future__ import annotations

import argparse
import hashlib
import json
import sys
from pathlib import Path
from typing import Any

VECTOR_IDS = ("D01", "D02", "D03")
RESULT_SCHEMA = "loom.lua-vector-results.v1"


def fail(message: str) -> None:
    raise ValueError(message)


def load_json(path: Path) -> Any:
    try:
        document = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as error:
        fail(f"cannot read JSON {path}: {error}")
    if not isinstance(document, dict):
        fail(f"{path}: JSON root must be an object")
    return document


def expected_outcome(check: dict[str, Any], key: str) -> dict[str, Any]:
    expected = check.get("expected")
    if not isinstance(expected, dict):
        fail(f"{key}: missing expected outcome")
    kind = expected.get("kind")
    if kind == "boolean":
        if not isinstance(expected.get("value"), bool):
            fail(f"{key}: Boolean expectation has no Boolean value")
        return {"kind": "boolean", "value": expected["value"]}
    if kind == "json":
        try:
            value = json.loads(expected["value"])
        except (KeyError, TypeError, json.JSONDecodeError) as error:
            fail(f"{key}: invalid JSON expectation: {error}")
        return {"kind": "json", "value": value}
    if kind == "error":
        marker = expected.get("contains")
        if not isinstance(marker, str) or not marker:
            fail(f"{key}: error expectation has no diagnostic marker")
        return {"kind": "error", "diagnostic_code": marker.split(":", 1)[0]}
    fail(f"{key}: unsupported vector expectation kind {kind!r}")


def vector_expectations(vector_root: Path) -> dict[tuple[str, str, int], dict[str, Any]]:
    outcomes: dict[tuple[str, str, int], dict[str, Any]] = {}
    for vector_id in VECTOR_IDS:
        path = vector_root / vector_id / "vectors.json"
        document = load_json(path)
        if document.get("schema_version") != "loom.lua-vectors.v1" or document.get("id") != vector_id:
            fail(f"{path}: unsupported or mismatched vector identity")
        cases = document.get("cases")
        if not isinstance(cases, list) or not cases:
            fail(f"{path}: cases must be a nonempty array")
        for case in cases:
            if not isinstance(case, dict) or not isinstance(case.get("name"), str):
                fail(f"{path}: malformed case")
            checks = case.get("checks")
            if not isinstance(checks, list) or not checks:
                fail(f"{path} case {case['name']}: checks must be a nonempty array")
            for index, check in enumerate(checks):
                if not isinstance(check, dict):
                    fail(f"{path} case {case['name']} check {index}: malformed check")
                key = (vector_id, case["name"], index)
                if key in outcomes:
                    fail(f"duplicate vector outcome {key}")
                outcomes[key] = expected_outcome(check, f"{vector_id}/{case['name']}#{index}")
    return outcomes


def load_results(
    path: Path,
    expected: dict[tuple[str, str, int], dict[str, Any]],
    vector_root: Path,
) -> tuple[str, dict[tuple[str, str, int], dict[str, Any]]]:
    document = load_json(path)
    if document.get("schema_version") != RESULT_SCHEMA:
        fail(f"{path}: unsupported result schema")
    runtime = document.get("runtime")
    if runtime not in {"rust", "dotnet-c-abi"}:
        fail(f"{path}: unexpected runtime identity {runtime!r}")
    if document.get("vector_ids") != list(VECTOR_IDS):
        fail(f"{path}: vector_ids do not identify the full D01-D03 set")
    snapshots = document.get("vector_snapshots")
    if not isinstance(snapshots, dict) or set(snapshots) != set(VECTOR_IDS):
        fail(f"{path}: vector_snapshots do not contain exactly D01-D03")
    for vector_id in VECTOR_IDS:
        canonical_text = (vector_root / vector_id / "vectors.json").read_text(encoding="utf-8")
        if snapshots[vector_id] != canonical_text:
            fail(f"{path}: {vector_id} snapshot differs from the canonical vector file")
    records = document.get("checks")
    if not isinstance(records, list):
        fail(f"{path}: checks must be an array")
    outcomes: dict[tuple[str, str, int], dict[str, Any]] = {}
    for record in records:
        if not isinstance(record, dict):
            fail(f"{path}: malformed outcome record")
        try:
            key = (record["case_id"], record["case_name"], record["check_index"])
        except KeyError as error:
            fail(f"{path}: outcome record lacks {error.args[0]}")
        if key not in expected:
            fail(f"{path}: unexpected outcome {key}")
        if key in outcomes:
            fail(f"{path}: duplicate outcome {key}")
        kind = record.get("kind")
        if kind == "boolean":
            if not isinstance(record.get("value"), bool):
                fail(f"{path} {key}: Boolean outcome missing a Boolean value")
            outcome = {"kind": "boolean", "value": record["value"]}
        elif kind == "json":
            if "value" not in record:
                fail(f"{path} {key}: JSON outcome has no value")
            outcome = {"kind": "json", "value": record["value"]}
        elif kind == "error":
            code = record.get("diagnostic_code")
            if not isinstance(code, str) or not code:
                fail(f"{path} {key}: error outcome has no diagnostic code")
            outcome = {"kind": "error", "diagnostic_code": code}
        else:
            fail(f"{path} {key}: unsupported outcome kind {kind!r}")
        outcomes[key] = outcome
    missing = sorted(set(expected) - set(outcomes))
    if missing:
        fail(f"{path}: missing {len(missing)} outcomes; first is {missing[0]}")
    return runtime, outcomes


def digest(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--vectors", type=Path, default=Path("plans/rust-runtime/cases"))
    parser.add_argument("--rust", type=Path, required=True, help="Rust integration test result JSON")
    parser.add_argument("--dotnet", type=Path, required=True, help=".NET LuaInteropSmoke result JSON")
    parser.add_argument("--report", type=Path, help="optional machine-readable comparison report")
    args = parser.parse_args(argv)
    try:
        vector_root = args.vectors.resolve()
        rust_path = args.rust.resolve()
        dotnet_path = args.dotnet.resolve()
        expected = vector_expectations(vector_root)
        rust_runtime, rust_outcomes = load_results(rust_path, expected, vector_root)
        dotnet_runtime, dotnet_outcomes = load_results(dotnet_path, expected, vector_root)
        if rust_runtime == dotnet_runtime:
            fail("Rust and .NET result files must have distinct runtime identities")
        differences = []
        for key in sorted(expected):
            rust_value = rust_outcomes[key]
            dotnet_value = dotnet_outcomes[key]
            if rust_value != expected[key]:
                differences.append({
                    "case": list(key),
                    "runtime": rust_runtime,
                    "expected": expected[key],
                    "actual": rust_value,
                })
            if dotnet_value != expected[key]:
                differences.append({
                    "case": list(key),
                    "runtime": dotnet_runtime,
                    "expected": expected[key],
                    "actual": dotnet_value,
                })
            if rust_value != dotnet_value:
                differences.append({
                    "case": list(key),
                    "runtime": "cross-runtime",
                    "rust": rust_value,
                    "dotnet": dotnet_value,
                })
        report = {
            "schema_version": "loom.lua-vector-comparison.v1",
            "comparison_status": "matched" if not differences else "different",
            "scope": "exact emitted outcomes for the shared D01-D03 vector set only",
            "runtime_ids": [rust_runtime, dotnet_runtime],
            "vector_ids": list(VECTOR_IDS),
            "outcome_count": len(expected),
            "dotnet_checks": [
                {"case_id": case, "case_name": name, "check_index": index, **outcome}
                for (case, name, index), outcome in sorted(dotnet_outcomes.items())
            ],
            "vector_sha256": {
                vector_id: digest(vector_root / vector_id / "vectors.json")
                for vector_id in VECTOR_IDS
            },
            "result_sha256": {
                "rust_results": digest(rust_path),
                "dotnet_results": digest(dotnet_path),
            },
            "differences": differences,
            "no_broader_parity_claim": True,
        }
        if args.report:
            report_path = args.report.resolve()
            report_path.parent.mkdir(parents=True, exist_ok=True)
            report_path.write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
        print(json.dumps(report, indent=2, ensure_ascii=False))
        return 0 if not differences else 1
    except (OSError, ValueError, TypeError) as error:
        print(f"comparison failed: {error}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
