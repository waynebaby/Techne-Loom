"""Cross-platform check of both installed apphosts, including Windows loom.exe."""
import json
from pathlib import Path
import subprocess
import sys
import tempfile

from cli_output import check, decode, same


def capture(app: Path, module: str, missing: Path):
    result = subprocess.run([app, module, "status", "--workflow-file", missing],
                            capture_output=True, check=False, timeout=30)
    check(not result.stderr, f"{module} status printed unexpected diagnostics on stderr")
    frames = decode(result.stdout, module, result.returncode, "failed", "status")
    payload = frames[0]["payload"]
    check(payload["diagnostic"] == dict(code="FILE_NOT_FOUND", field="--workflow-file",
                                       expected="existing file", actual="missing"), "missing-file diagnostic")
    check(Path(payload["workflow_file"]) == missing and not missing.exists(), "wrong workflow or file creation")
    return dict(exit=result.returncode, frames=frames, order=list(payload))


def main(dotnet, rust):
    with tempfile.TemporaryDirectory(prefix="loom cli pair ") as folder:
        missing = Path(folder).resolve() / "absent--workflow.json"
        for module in ("agent", "skill"):
            managed, native = (capture(Path(app).resolve(strict=True), module, missing) for app in (dotnet, rust))
            check(same(managed, native), json.dumps({"dotnet": managed, "rust": native}))
            print(f"{module} status error matched on both packaged CLI hosts")


if __name__ == "__main__":
    main(*sys.argv[1:])
