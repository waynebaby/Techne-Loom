"""Check X01 framing, X03 module help and UTF-8 progress append behavior."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile

from runtime_smoke import run


def check(app):
    cases = Path(__file__).resolve().parents[2] / "plans/rust-runtime/cases"
    case = json.loads((cases / "X01/case.json").read_text(encoding="utf8"))
    for op in case["execution"]["operations"]:
        proc = subprocess.run([app, *op["argv"][1:]], capture_output=True, text=True, timeout=15)
        result = dict(exit_code=proc.returncode, stdout=proc.stdout, stderr=proc.stderr)
        if result != op["expected"]:
            raise AssertionError(result)
    for module in ("agent", "skill"):
        response = run(app, module, "--help")
        if not response.stdout.startswith(f"Usage: loom {module} ") or response.stderr:
            raise AssertionError(response)
        nested = run(app, module, "ask", expect_success=False)
        if nested.returncode != 2 or "top-level 'loom ask'" not in nested.stderr:
            raise AssertionError(nested)
        if not run(app, module, "compile", "--help").stdout.startswith(f"Usage: loom {module} "):
            raise AssertionError("Missing module command help")
        guide = run(app, module, "--guide", expect_success=False)
        if "top-level 'loom --guide'" not in guide.stderr:
            raise AssertionError(guide)
    for route in ("ask", "progress"):
        if run(app, route, "help").stdout != run(app, route, "--help").stdout:
            raise AssertionError("Inconsistent help alias")
        if run(app, route, "unknown", expect_success=False).returncode != 2:
            raise AssertionError("Invalid command must return exit code 2")
    with tempfile.TemporaryDirectory(prefix="loom progress ") as workspace:
        root = Path(workspace).resolve()
        entry, report = root / "entry", root / "progress-report.md"
        args = ("progress", "append", "--output-root", str(root), "--entry-file")
        for payload in (b"", b"unterminated", bytes([255, 10])):
            entry.write_bytes(payload)
            run(app, *args, str(entry), expect_success=False)
            if report.exists():
                raise AssertionError("invalid entry created a report")
        text = "工作流\n".encode()
        entry.write_bytes(text)
        for i in (1, 2):
            response = run(app, *args, str(entry))
            if response.stdout.strip() != report.as_uri() or report.read_bytes() != (b"\n" + text) * i:
                raise AssertionError(response)
        run(app, *args, str(report), expect_success=False)


if __name__ == "__main__":
    check(Path(sys.argv[1]))
