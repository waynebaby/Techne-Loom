"""Check the row-level .NET/Rust behavioral test inventory against executable results."""
from __future__ import annotations

import argparse
from collections import Counter
from pathlib import Path
import re
from xml.etree import ElementTree

ROOT = Path(__file__).resolve().parents[1]
MATRIX = ROOT / "tests/rust/dotnet-parity.tsv"
BASELINE = 1022
HEADER = "case\tsource\tcoverage\trust_tests\tcontract"
METHOD = re.compile(r"\b(?:Task(?:<[^>]+>)?|ValueTask|void)\s+(\w+)\s*\(")
TEST = re.compile(r"#\[test\]\s*(?:#\[[^\]]+\]\s*)*(?:pub\s+)?fn\s+(\w+)\s*\(")
RAN = re.compile(r"^test (?:\w+::)*(\w+) \.\.\. ok$", re.M)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def results(directory: Path) -> dict[str, str]:
    rows = {}
    for path in sorted(directory.rglob("*.trx")):
        root = ElementTree.parse(path).getroot()
        projects = {}
        for unit in root.findall(".//{*}UnitTest"):
            method = unit.find("{*}TestMethod")
            require(method is not None, f"Missing test definition in {path}")
            projects[unit.get("id")] = Path(method.get("codeBase", "").replace("\\", "/")).stem
        for case in root.findall(".//{*}UnitTestResult"):
            name = case.get("testName")
            require(name and name not in rows, f"Empty or duplicate TRX case {name}")
            require(case.get("outcome") == "Passed", f"Case did not pass: {name}")
            project = projects.get(case.get("testId"))
            require(project, f"Missing test project for {name}")
            rows[name] = project
    require(rows, f"No TRX results found under {directory}")
    return rows


def validate(matrix: Path, *, root=ROOT, trx=None, rust_log=None, baseline=BASELINE):
    lines = matrix.read_text(encoding="utf-8").splitlines()
    require(lines and lines[0] == HEADER, "Unexpected mapping header")
    rows = {}
    sources = {}
    coverage = Counter()
    rust = Counter()
    for path in (root / "src/rust/script-engine").rglob("*.rs"):
        rust.update(TEST.findall(path.read_text(encoding="utf-8")))
    passed = set(RAN.findall(rust_log.read_text(encoding="utf-8"))) if rust_log else None
    methods = set()
    evidence = set()
    for line_no, line in enumerate(lines[1:], 2):
        parts = line.split("\t")
        require(len(parts) == 5 and all(v.strip() for v in parts), f"Invalid row {line_no}")
        name, source, scope, tests, reason = parts
        require(name not in rows, f"Duplicate case {name}")
        require(scope in {"native", "managed", "shared"}, f"Unresolved coverage {scope}: {name}")
        require(len(reason.strip()) >= 20, f"Missing contract explanation: {name}")
        require(scope != "native" or tests != "-", f"Missing native assertion: {name}")
        if tests != "-":
            for function in tests.split(","):
                require(rust[function] == 1, f"Unknown or ambiguous Rust test {function}: {name}")
                if passed is not None:
                    require(function in passed, f"Rust test did not pass: {function} ({name})")
                evidence.add(function)
        path = root / "tests/dotnet" / source
        require(path.resolve().is_relative_to((root / "tests/dotnet").resolve()) and path.suffix == ".cs",
                f"Invalid source path {source}")
        if source not in sources:
            sources[source] = set(METHOD.findall(path.read_text(encoding="utf-8-sig")))
        method = name.partition("(")[0].rsplit(".", 1)[-1]
        require(method in sources[source], f"Missing {method} in {source}")
        rows[name] = source.split("/")[0]
        methods.add((source, method))
        coverage[scope] += 1
    require(len(rows) >= baseline, f"{len(rows)} rows below baseline {baseline}")
    if trx is not None:
        actual = results(trx)
        for key in sorted(rows.keys() | actual.keys()):
            require(key in actual, f"Mapped case missing in test run: {key}")
            require(key in rows, f"Unmapped .NET test: {key}")
            require(rows[key] == actual[key], f"Source project mismatch: {key}")
    return {"cases": len(rows), "methods": len(methods), "rust_assertions": len(evidence), **dict(coverage)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--trx", type=Path, help="Directory containing the full dotnet test TRX set")
    parser.add_argument("--rust-log", type=Path, help="Unfiltered cargo test output, one test per line")
    parser.add_argument("--matrix", type=Path, default=MATRIX)
    args = parser.parse_args()
    try:
        print(validate(args.matrix, trx=args.trx, rust_log=args.rust_log))
    except (OSError, ValueError, ElementTree.ParseError) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
