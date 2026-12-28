"""Require fresh evidence for each registered case from the CI workspace."""
import json
import sys
from pathlib import Path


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
        require(document["case_id"] == key and document["observations"] == observed,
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
        require(trace["runtimes"]["rust"] == trace["runtimes"]["dotnet"], key)
        rows[key] = "workflows/comparison.json"
    mcp = read("mcp.json")
    for module in ("agent", "skill"):
        session = mcp["X02"][module]
        require(session["processes_per_host"] >= 2 and session["matched_frames"], module)
    compare_pin("X02", mcp["X02"])
    rows["X02"] = "mcp.json"
    for key in ("X04", "X05"):
        require(mcp[key]["tool_names"] and not mcp[key]["parameter_differences"], key)
        rows[key] = "mcp.json"
    for key in ("X01", "X03"):
        operations = read(f"baseline/{key}/evidence.json")["operations"]
        require(len(operations) == 2 and all(o["expected_match"] for o in operations), key)
        rows[key] = [f"baseline/{key}/evidence.json", str(matrix.parent.relative_to(root) / "X.json")]
    require(set(rows) == expected and len(rows) == 17, f"case coverage mismatch {set(rows) ^ expected}")
    return {"schema": "loom.candidate-evidence.v1", "case_count": len(rows), "cases": rows,
            "scope": "Selected scenarios and common protocol fields. Module help covers shared flags only."}


if __name__ == "__main__":
    root = Path(sys.argv[1])
    result = inventory(root)
    (root / "index.json").write_text(json.dumps(result, indent=2, sort_keys=True) + "\n", encoding="utf-8")
    print("Checked all 17 registered case reports")
