"""Require fresh evidence for each registered case from the CI workspace."""
import json
import sys
from pathlib import Path

from cli_output import same


def inventory(root: Path) -> dict:
    def read(path):
        return json.loads((root / path).read_text(encoding="utf-8"))

    def require(test, detail):
        if not test:
            raise ValueError(detail)

    registry = json.loads(Path(__file__).with_name("feature-registry.json").read_text(encoding="utf-8"))
    expected = {case["id"] for case in registry["cases"]}
    matrix, = root.glob("matrix-*/summary.json")
    summary = read(matrix.relative_to(root))
    require(summary["families"] == {k: "completed" for k in "DSWX"}, "incomplete regression matrix")
    def compare_pin(key, observed):
        pin = Path(__file__).parent / "baselines" / key / "evidence.json"
        document = json.loads(pin.read_text(encoding="utf-8"))
        require(document["case_id"] == key and same(document["observations"], observed),
                f"{key} drifted from the pinned .NET baseline")

    rows = {}
    for family in "DSWX":
        evidence = read(matrix.parent.relative_to(root) / f"{family}.json")
        for host in ("dotnet", "rust_native_cli_smokes"):
            require(evidence[host] and all(r["status"] == "passed" for r in evidence[host]), f"{host} {family}")
    vectors = read("vectors.json")
    require(vectors["comparison_status"] == "matched" and vectors["outcome_count"] >= 20, "Lua outcomes")
    for case in vectors["vector_ids"]:
        require(vectors["vector_sha256"][case], case)
        compare_pin(case, [item for item in vectors["dotnet_checks"] if item["case_id"] == case])
        rows[case] = "vectors.json"
    traces = read("workflows/comparison.json")["cases"]
    for trace in traces:
        key = trace["id"]
        require(trace["status"] == "passed" and not trace["differences"] and key not in rows, key)
        require(set(trace["runtimes"]) == {"dotnet", "rust"}, key)
        compare_pin(key, trace["runtimes"]["dotnet"])
        require(same(trace["runtimes"]["rust"], trace["runtimes"]["dotnet"]), key)
        rows[key] = "workflows/comparison.json"
    subtitle = read("subtitle/comparison.json")
    require(subtitle["operations"] == 9 and subtitle["transition_count"] == 8 and
            subtitle["valid_pair"] == "equal" and
            subtitle["rejections"] == {kind: "equal" for kind in ("wrong-boolean", "null-object", "missing-run-id", "runtime-owner")},
            "subtitle lifecycle")
    require(subtitle["normal_operations_per_host"] == subtitle["operations"] and
            subtitle["rejection_details"]["null-object"]["recovery"] == "succeeded" and
            subtitle["preflight_count"] == 18 and subtitle["preflight_rejection_count"] == 8,
            "subtitle preflight or recovery")
    probes = [json.loads(line) for line in (root / "subtitle/preflight.jsonl").read_text(encoding="utf-8").splitlines()]
    rejected = [(row["host"], row["probe"]) for row in probes if row["status"] == "rejected"]
    require(sorted(rejected) == sorted((host, kind) for host in ("rust", "dotnet")
                                        for kind in ("wrong-boolean", "null-object", "missing-run-id", "stale-wait-id")),
            "expected four distinct rejected subtitle preflights on each host")
    enhancement = read("enhancement/comparison.json")
    require(enhancement["cli_calls_per_runtime"] == 9 and enhancement["normalized_full_cli_outputs"] is True
            and enhancement["audit_outputs_validated"] is True and enhancement["final_shared_context_projected"] is True,
            "enhancement handoff")
    mcp = read("mcp.json")
    for module in ("agent", "skill"):
        execution = mcp["successful_execution"][module]
        require(execution["matched_calls"] == ["run", "resume"] and execution["final_status"] == "completed",
                f"{module} MCP successful workflow")
        session = mcp["X02"][module]
        require(session["processes_per_host"] >= 2 and session["matched_frames"], module)
    compare_pin("X02", mcp["X02"])
    rows["X02"] = "mcp.json"
    for key in ("X04", "X05"):
        require(len(mcp[key]["tool_names"]) == 8 and mcp[key]["common_tool_definitions"] == "exact", key)
        rows[key] = "mcp.json"
    for key in ("X01", "X03"):
        operations = read(f"baseline/{key}/evidence.json")["operations"]
        require(len(operations) == 2 and all(o["expected_match"] for o in operations), key)
        rows[key] = [f"baseline/{key}/evidence.json", str(matrix.parent.relative_to(root) / "X.json")]
    require(set(rows) == expected and len(rows) == 17, f"case coverage mismatch {set(rows) ^ expected}")
    return {"schema": "loom.candidate-evidence.v1", "case_count": len(rows), "cases": rows,
            "cli_pairs": ["subtitle/comparison.json", "enhancement/comparison.json"],
            "scope": "Registered cases plus paired handoffs. Module help covers shared flags only."}


if __name__ == "__main__":
    root = Path(sys.argv[1])
    result = inventory(root)
    (root / "index.json").write_text(json.dumps(result, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    print("Checked all 17 registered case reports")
