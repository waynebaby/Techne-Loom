"""Replay X04/X05 against two executables. Fail on drift of the common MCP surface."""
import argparse
import json
import subprocess
from pathlib import Path


def capture(app, case):
    folder = Path(__file__).parent / "cases" / case
    operation, = json.loads((folder / "case.json").read_text())["execution"]["operations"]
    process = subprocess.run([app, *operation["argv"][1:]], timeout=30, check=True,
                             input=(folder / operation["stdin_file"]).read_bytes(), capture_output=True)
    if process.stderr:
        raise ValueError(process.stderr.decode())
    hello, listing = map(json.loads, process.stdout.splitlines())
    if (hello["id"], listing["id"], hello["jsonrpc"], listing["jsonrpc"]) != (1, 2, "2.0", "2.0"):
        raise ValueError("invalid MCP response framing")
    server = hello["result"].pop("serverInfo")
    identity = "so" if case == "X04" else "ao"
    if not server["version"] or server["name"] != f"loom-{identity}-{server['version']}":
        raise ValueError(f"invalid server identity {server}")
    tools = listing["result"]["tools"]
    schemas = {tool["name"]: tool["inputSchema"] for tool in tools}
    if len(tools) != len(schemas) or len(tools) != 8:
        raise ValueError("expected eight distinct tools")
    return hello, schemas, server


def compare(case, dotnet, rust):
    a, expected, source = capture(dotnet, case)
    b, actual, target = capture(rust, case)
    if a != b or expected.keys() != actual.keys():
        raise ValueError(f"{case} initialize or tool names differ")
    differences = {}
    for name, schema in expected.items():
        candidate = actual[name]
        if any(schema[k] != candidate[k] for k in ("additionalProperties", "type")):
            raise ValueError(f"{name} invalid schema")
        common = schema["properties"]
        for key, spec in candidate["properties"].items():
            if any(spec.get(k) != common[key].get(k) for k in ("type", "minimum")):
                raise ValueError(f"{name}.{key} parameter constraints differ")
        missing = sorted(common.keys() - candidate["properties"].keys())
        required = sorted(set(candidate["required"]) - set(schema["required"]))
        if set(schema["required"]) - set(candidate["required"]):
            raise ValueError(f"{name} dropped a required argument")
        if missing or required:
            differences[name] = {"missing_options": missing, "additional_required": required}
    return {"dotnet": source, "rust": target, "tool_names": sorted(expected),
            "parameter_differences": differences}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("dotnet", "rust", "report"):
        parser.add_argument("--" + arg, required=True, type=Path)
    args = parser.parse_args()
    report = {case: compare(case, args.dotnet, args.rust) for case in ("X04", "X05")}
    args.report.parent.mkdir(exist_ok=True, parents=True)
    args.report.write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report))
    if any(item["parameter_differences"] for item in report.values()):
        raise SystemExit("MCP parameter inventory differs across hosts")
