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


def identity(app, implementation, packaged):
    process = subprocess.run([app, "--version"], capture_output=True, check=True, timeout=30)
    data = json.loads(process.stdout)
    check(not process.stderr and list(data) == ["abi", "implementation", "lua", "version"]
          and data["implementation"] == implementation and data["version"]
          and data["lua"] == "5.4" and same(data["abi"], 1), "invalid runtime identity")
    if packaged:
        result = subprocess.run([app, "--guide"], capture_output=True, check=True, timeout=30)
        info = json.loads(result.stdout)
        check(list(info) == ["version", "docs_root", "guide_path", "contract_docs_root",
                             "contract_index_path", "builder_template_path", "implementation"]
              and info["version"] == data["version"] and info["implementation"] == implementation,
              "guide and runtime identity differ")
        for key in ("guide_path", "contract_index_path", "builder_template_path"):
            path = Path(info[key])
            check(path.is_file() and path.resolve().is_relative_to(app.parent), f"invalid {key}")
    return data["version"]


def main(dotnet, rust, packaged=None):
    managed, native = Path(dotnet).resolve(strict=True), Path(rust).resolve(strict=True)
    versions = identity(managed, "dotnet", packaged), identity(native, "rust", packaged)
    if packaged:
        check(versions == (packaged, packaged), f"package versions do not match {packaged}: {versions}")
    with tempfile.TemporaryDirectory(prefix="loom cli pair ") as folder:
        missing = Path(folder).resolve() / "absent--workflow.json"
        for module in ("agent", "skill"):
            left, right = (capture(app, module, missing) for app in (managed, native))
            check(same(left, right), json.dumps({"dotnet": left, "rust": right}))
            print(f"{module} status error matched on both packaged CLI hosts")


if __name__ == "__main__":
    main(*sys.argv[1:])
