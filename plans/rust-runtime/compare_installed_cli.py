"""Cross-platform check of both installed apphosts, including Windows loom.exe."""
import json
from pathlib import Path
import os
import subprocess
import sys
import tempfile

from cli_output import check, decode, same
from compare_workflows import make_transition, make_workflow

CONTRACT = Path(__file__).parent / "fixtures" / "workflow_context_contract.json"


def capture(app: Path, module: str, missing: Path):
    result = subprocess.run([app, module, "status", "--workflow-file", missing],
                            env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"},
                            capture_output=True, check=False, timeout=30)
    check(not result.stderr, f"{module} status printed unexpected diagnostics on stderr")
    frames = decode(result.stdout, module, result.returncode, "failed", "status", invocation_failed=True)
    payload = frames[0]["payload"]
    check(payload["diagnostic"] == dict(code="FILE_NOT_FOUND", field="--workflow-file",
                                       expected="existing file", actual="missing"), "missing-file diagnostic")
    check(Path(payload["workflow_file"]) == missing and not missing.exists(), "wrong workflow or file creation")
    return dict(exit=result.returncode, frames=frames, order=list(payload))


def probe(app, module, runtime, version, folder, *, state="readyToStart", missing=None):
    folder.mkdir(parents=True, exist_ok=True)
    (folder / CONTRACT.name).write_bytes(CONTRACT.read_bytes())
    workflow = make_workflow(runtime, module, "query", "firstPass",
                             [make_transition(runtime, "go", "result.output.value")],
                             version=version, contract_root=folder)
    workflow.update(status=state, lastActivityUtc="2026-01-01T00:00:00+00:00")
    path = folder / "workflow.json"
    before = json.dumps(workflow).encode()
    path.write_bytes(before)
    action, extra = "status", []
    if missing:
        action = "run" if missing == "--context-file" else "resume"
        extra = [missing, "missing.json"]
    # Use the same relative input for both processes. All returned paths must be absolute.
    proc = subprocess.run([app, module, action, "--workflow-file", path.name, *extra],
                          env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"},
                          cwd=folder, capture_output=True, check=False, timeout=30)
    check(not proc.stderr and path.read_bytes() == before, f"{module} {action} wrote stderr or changed state")
    status = "failed" if missing or state == "failed" else "active"
    frames = decode(proc.stdout, module, proc.returncode, status, action)
    payload = frames[0]["payload"]
    check(Path(payload["workflow_file"]) == path, f"{module} {action} named another workflow")
    if missing:
        check(payload["diagnostic"] == dict(code="FILE_NOT_FOUND", field=missing,
                                            expected="existing file", actual="missing")
              and not (folder / "missing.json").exists(), f"{module} missing {missing} diagnostic mismatch")
    else:
        check(payload["event_log_file"] == str(path) + ".events.jsonl", "incorrect event path")
        if module == "skill":
            check(payload["can_resume"] is False and payload["fresh_instance_required"] is (state == "failed"),
                  f"unexpected recovery flags for {state} with empty history")
        elif state == "failed":
            check(payload["diagnostic"]["code"] == "COMMAND_FAILED", "missing AO failure code")
    return dict(exit=proc.returncode, frames=frames, order=list(payload))


def identity(app, implementation, packaged):
    process = subprocess.run([app, "--version"], env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"}, capture_output=True, check=True, timeout=30)
    data = json.loads(process.stdout)
    check(not process.stderr and list(data) == ["abi", "implementation", "lua", "version"]
          and data["implementation"] == implementation and data["version"]
          and data["lua"] == "5.4" and same(data["abi"], 1), "invalid runtime identity")
    if packaged:
        result = subprocess.run([app, "--guide"], env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"}, capture_output=True, check=True, timeout=30)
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
    managed_version = identity(managed, "dotnet", packaged)
    native_version = identity(native, "rust", packaged)
    versions = (managed_version, native_version)
    if packaged:
        check(versions == (packaged, packaged), f"package versions do not match {packaged}: {versions}")
    with tempfile.TemporaryDirectory(prefix="loom cli pair ") as folder:
        missing = Path(folder).resolve() / "absent--workflow.json"
        for module in ("agent", "skill"):
            left, right = (capture(app, module, missing) for app in (managed, native))
            check(same(left, right), json.dumps({"dotnet": left, "rust": right}))
            print(f"{module} missing workflow status error matched on both packaged CLI hosts")
            for case in ("readyToStart", "running", "failed", "--context-file",
                         "--result-file", "--offline-submission-file"):
                kwargs = {"missing": case} if case.startswith("--") else {"state": case}
                root = missing.parent / module / case.removeprefix("--")
                left = probe(managed, module, "dotnet", managed_version, root, **kwargs)
                right = probe(native, module, "rust", native_version, root, **kwargs)
                check(same(left, right), json.dumps({"dotnet": left, "rust": right}))
                print(f"{module} {case} matched on both CLI hosts")


if __name__ == "__main__":
    main(*sys.argv[1:])
