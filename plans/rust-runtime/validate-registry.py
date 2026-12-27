#!/usr/bin/env python3
"""Validate conformance registry identity, links, fixtures, and deviations."""
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent
REGISTRY = ROOT / "feature-registry.json"

def fail(message: str) -> None:
    raise SystemExit(f"registry error: {message}")

def main() -> int:
    data = json.loads(REGISTRY.read_text(encoding="utf-8"))
    if data.get("schema_version") != "loom-conformance-registry.v1":
        fail("unsupported schema_version")
    features = data.get("features")
    cases = data.get("cases")
    if not isinstance(features, list) or not isinstance(cases, list):
        fail("features and cases must be arrays")
    feature_ids = [x.get("id") for x in features]
    case_ids = [x.get("id") for x in cases]
    if len(feature_ids) != len(set(feature_ids)):
        fail("duplicate feature ID")
    if len(case_ids) != len(set(case_ids)):
        fail("duplicate case ID")
    if any(not isinstance(x, str) or not x for x in feature_ids + case_ids):
        fail("IDs must be non-empty strings")
    case_map = {x["id"]: x for x in cases}
    referenced = set()
    for feature in features:
        if not feature.get("contract") or not feature.get("source_paths") or not feature.get("test_paths"):
            fail(f"{feature['id']} missing contract or source/test paths")
        if feature.get("dotnet_status") not in ("implemented-unverified-in-this-run", "implemented-partially-verified"):
            fail(f"{feature['id']} has unsupported .NET status")
        for path in feature["evidence_paths"]:
            if not (ROOT.parent.parent / path).exists():
                fail(f"{feature['id']} evidence path does not exist: {path}")
        for case_id in feature.get("case_ids", []):
            if case_id not in case_map:
                fail(f"{feature['id']} references missing case {case_id}")
            referenced.add(case_id)
        for deviation in feature.get("deviations", []):
            if not isinstance(deviation, dict) or deviation.get("approved") is not True or not deviation.get("approval_reference"):
                fail(f"{feature['id']} has an unapproved deviation")
    if set(case_ids) != referenced:
        fail(f"orphan cases: {sorted(set(case_ids) - referenced)}; missing references: {sorted(referenced - set(case_ids))}")
    for case in cases:
        fixture = ROOT / case.get("fixture", "")
        if not fixture.is_file():
            fail(f"missing fixture for {case['id']}: {fixture}")
        record = json.loads(fixture.read_text(encoding="utf-8"))
        if record.get("id") != case["id"] or record.get("schema_version") != "loom-conformance-case.v1":
            fail(f"fixture identity/schema mismatch: {case['id']}")
        test_paths = case.get("dotnet_test_paths", [])
        if not test_paths:
            fail(f"{case['id']} has no .NET test reference")
        for path in test_paths:
            if not (ROOT.parent.parent / path).is_file():
                fail(f"{case['id']} .NET test reference does not exist: {path}")
        if record.get("baseline", {}).get("status") == "passed" and record.get("baseline", {}).get("expected_result") is None:
            fail(f"{case['id']} claims baseline passed without pinned expected_result")
        case_evidence = case.get("evidence_paths", [])
        if record.get("baseline", {}).get("status") == "passed" and not case_evidence:
            fail(f"{case['id']} claims baseline passed without evidence paths")
        for path in case_evidence:
            if not (ROOT.parent.parent / path).is_file():
                fail(f"{case['id']} evidence path does not exist: {path}")
    captured = sum(1 for case in cases if case.get("baseline") != "pending")
    print(f"Registry structure valid: {len(features)} features, {len(cases)} cases; {captured} .NET baselines captured.")
    return 0

if __name__ == "__main__":
    sys.exit(main())
