#!/usr/bin/env python3
"""Validate conformance registry identity, links, fixtures, and deviations."""
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent
REPO = ROOT.parent.parent
REGISTRY = ROOT / "feature-registry.json"
NATIVE_ROOTS = ("plans/rust-runtime/", "src/rust/", "tests/rust/", "scripts/", ".github/workflows/")

def fail(message: str) -> None:
    raise SystemExit(f"registry error: {message}")


def validate_native_evidence(owner: str, status: str, paths: object, limitations: object | None = None) -> list[str]:
    if status == "not-implemented":
        if paths != []:
            fail(f"{owner} claims not implemented but has native evidence references")
        return []
    if status != "partial-regression-coverage":
        fail(f"{owner} has unsupported native status {status!r}")
    if not isinstance(paths, list) or not paths:
        fail(f"{owner} has partial native status without evidence paths")
    if len(paths) != len(set(paths)):
        fail(f"{owner} has duplicate native evidence paths")
    normalized = []
    for path in paths:
        if not isinstance(path, str) or not path or Path(path).is_absolute() or ".." in Path(path).parts:
            fail(f"{owner} has an unsafe native evidence path: {path!r}")
        if not path.startswith(NATIVE_ROOTS):
            fail(f"{owner} native evidence is outside native source/test/plan roots: {path}")
        if not (REPO / path).is_file():
            fail(f"{owner} native evidence path does not exist: {path}")
        normalized.append(path)
    if limitations is not None and (not isinstance(limitations, list) or not limitations):
        fail(f"{owner} needs explicit native coverage limitations")
    return normalized

def main() -> int:
    data = json.loads(REGISTRY.read_text(encoding="utf-8"))
    if data.get("schema_version") != "loom-conformance-registry.v1":
        fail("unsupported schema_version")
    if data.get("status") != "partial-regression-coverage":
        fail("registry status must describe partial regression coverage")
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
        native_paths = validate_native_evidence(
            feature["id"], feature.get("rust_status"),
            feature.get("native_evidence_paths"),
        )
        if feature.get("parity_claim", False):
            fail(f"{feature['id']} makes an unsupported native parity claim")
        if feature.get("rust_status") == "partial-regression-coverage" and "no broader cross-runtime parity claim" not in feature.get("native_scope", ""):
            fail(f"{feature['id']} omits the native parity limitation")
        feature["_validated_native_paths"] = native_paths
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
        if case.get("baseline") != "captured-linux-x64" or record["baseline"]["status"] != "passed":
            fail(f"{case['id']} has no captured baseline")
        if record.get("status") == "paired-executable":
            runner = record.get("comparison_runner")
            if runner not in case["native_evidence_paths"] or not (REPO / runner).is_file():
                fail(f"{case['id']} has no paired comparison runner")
        elif record.get("status") != "executable" or not record.get("execution", {}).get("operations"):
            fail(f"{case['id']} has no executable operations")
        rust = record.get("rust")
        if not isinstance(rust, dict):
            fail(f"{case['id']} has no structured native regression record")
        native_paths = validate_native_evidence(
            case["id"], rust.get("status"), rust.get("evidence_paths"), rust.get("limitations"),
        )
        if rust.get("parity_claim") is not False or not rust.get("coverage"):
            fail(f"{case['id']} native evidence must state coverage and disclaim parity")
        if case.get("rust") != rust.get("status"):
            fail(f"{case['id']} registry and fixture native statuses differ")
        if sorted(case.get("native_evidence_paths", [])) != sorted(native_paths):
            fail(f"{case['id']} registry and fixture native evidence paths differ")
        if case.get("parity_claim") is not False or not case.get("native_limitations"):
            fail(f"{case['id']} registry must disclaim parity and record limitations")
        if "plans/rust-runtime/run_matrix.py" not in native_paths:
            fail(f"{case['id']} omits the native family runner reference")
        if case["id"].startswith("D") and not {
            "plans/rust-runtime/compare_lua_vectors.py",
            "src/rust/script-engine/tests/shared_vectors.rs",
        }.issubset(native_paths):
            fail(f"{case['id']} omits shared Lua vector evidence references")
        if case["id"].startswith("W") and "tests/rust/fanout_smoke.py" not in native_paths:
            fail(f"{case['id']} omits fan-out smoke evidence")
        if case["id"] in ("X04", "X05") and "plans/rust-runtime/compare_mcp.py" not in native_paths:
            fail(f"{case['id']} omits MCP schema comparator reference")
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
    for feature in features:
        required_paths = {
            path
            for case_id in feature.get("case_ids", [])
            for path in case_map[case_id].get("native_evidence_paths", [])
        }
        if feature.get("rust_status") == "partial-regression-coverage" and not required_paths.issubset(feature.get("native_evidence_paths", [])):
            fail(f"{feature['id']} does not carry every native evidence reference from its cases")
    captured = sum(1 for case in cases if case.get("baseline") != "pending")
    print(f"Registry structure valid: {len(features)} features, {len(cases)} cases; {captured} .NET baselines captured.")
    return 0

if __name__ == "__main__":
    sys.exit(main())
