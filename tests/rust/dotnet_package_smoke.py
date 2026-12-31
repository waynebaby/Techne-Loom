#!/usr/bin/env python3
"""Smoke Lua Edit and Verify through an extracted .NET Loom apphost.

Usage: dotnet_package_smoke.py /absolute/path/to/loom
Requires the matching shared Lua native library to be discoverable by the apphost.
"""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Any
from urllib.parse import unquote

EDIT_SOURCE = """local function Edit(workflow, input)
    workflow.instanceId = workflow.instanceId .. '.lua-package-edit'
    return workflow
end
"""

VERIFY_SOURCE = """local function Verify(actual, reference, model)
    local passed = actual.instanceId == reference.instanceId
        and actual.runtimeBinding == model.runtimeBinding
        and actual.runtimeVersion == model.runtimeVersion
    local check = loom.object({
        id = 'package.lua.edit.verify',
        name = 'Edited workflow matches reference and runtime model',
        category = 'script',
        passed = passed,
        skipped = false,
        message = 'Compare Lua Edit output with the verified reference and runtime binding.'
    })
    return loom.object({
        passed = passed,
        checks = loom.array({'package.lua.edit.verify'}),
        failures = loom.array({}),
        testCases = loom.array({check}),
        totalChecks = 1,
        passedChecks = passed and 1 or 0,
        failedChecks = passed and 0 or 1,
        skippedChecks = 0,
        runtimeEvidenceObserved = false
    })
end
"""


def invoke(apphost: Path, arguments: list[str]) -> dict[str, Any]:
    command = [str(apphost), *arguments]
    result = subprocess.run(command, env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"}, capture_output=True, text=True, check=False, timeout=180)
    if result.returncode != 0:
        raise RuntimeError(
            f"apphost failed ({result.returncode}): {command!r}\n"
            f"stdout:\n{result.stdout}\nstderr:\n{result.stderr}"
        )
    try:
        return json.loads(result.stdout)
    except json.JSONDecodeError as error:
        raise RuntimeError(
            f"apphost returned non-JSON stdout for {command!r}: {result.stdout!r}"
        ) from error


def check_document_links(root: Path) -> None:
    standalone = {"ao-guide-reference-behavior.md", "ao-guide-reference-contracts.md",
                  "so-guide-reference-contracts.md", "so-guide-reference-governance.md"}
    for page in root.rglob("*.md"):
        text = page.read_text(encoding="utf-8-sig")
        for target in re.findall(r"\]\(([^)\n]+)\)", text):
            path = unquote(target.split("#")[0])
            if not path or re.match(r"[a-zA-Z]+:", path):
                continue
            dest = (page.parent / path).resolve()
            assert page.name not in standalone, (page, target)
            assert dest.is_relative_to(root) and dest.exists(), (page, target)
    article = (root / "articles/skill-unchanged-rules-gated.md").read_text(encoding="utf-8")
    assert "/raw/" in article and "/docs/assets/images/" in article
    guide = (root / "guides/loom-guide.md").read_text(encoding="utf-8")
    for relative in ("guides/loom-guide", "guides/ao-guide-flow", "guides/so-guide-flow",
                     "articles/skill-execution-engineering"):
        page = (root / (relative + ".md")).read_text(encoding="utf-8-sig")
        assert "/blob/main/packages.released.md" in page, relative
        assert "/blob/development/packages.beta.md" in page, relative
        assert "Techne.Loom.Runtime.Rust.<rid>" in page, relative
    assert "](ao-guide.md)" in guide and "](so-guide.md)" in guide


def smoke_module(apphost: Path, module: str, root: Path) -> dict[str, Any]:
    runtime_binding = "dotnet-ao" if module == "agent" else "dotnet-so"
    demo_dir = root / f"{module}-schema-demo"
    demo_dir.mkdir()
    demo_result = invoke(apphost, [module, "--schema-demo-output", str(demo_dir)])
    demo_path = Path(demo_result["demoFile"])
    required = ("workflow.schema.json", "workflow.demo.json", "contract.json", "workflow.demo.cs")
    missing = [name for name in required if not (demo_dir / name).is_file()]
    if missing:
        raise RuntimeError(f"{module} schema-demo is missing files: {missing}")
    base = json.loads(demo_path.read_text(encoding="utf-8"))
    if base.get("runtimeBinding") != runtime_binding:
        raise RuntimeError(f"{module} schema-demo has unexpected binding {base.get('runtimeBinding')!r}")
    runtime_version = base.get("runtimeVersion")
    if not isinstance(runtime_version, str) or not runtime_version:
        raise RuntimeError(f"{module} schema-demo has no runtimeVersion")

    input_path = root / f"{module}-input.json"
    input_path.write_text(
        json.dumps({
            "runtimeBinding": runtime_binding,
            "runtimeVersion": runtime_version,
            "scriptBinding": {
                "language": "lua",
                "languageVersion": "5.4",
                "contractId": "loom.workflow-script",
                "contractVersion": "1",
            },
        }),
        encoding="utf-8",
    )
    edit_script = root / f"{module}-edit.lua"
    edit_script.write_text(EDIT_SOURCE, encoding="utf-8")
    expected_reference = root / f"{module}-edited-reference.json"
    first_output = invoke(apphost, [
        module, "--workflow-script", "--mode", "edit",
        "--base-workflow-file", str(demo_path),
        "--script-file", str(edit_script),
        "--input-file", str(input_path),
        "--output-file", str(expected_reference),
    ])
    if first_output.get("status") != "succeeded" or not expected_reference.is_file():
        raise RuntimeError(f"{module} Lua Edit did not write its draft: {first_output!r}")

    verifier_script = root / f"{module}-verify.lua"
    verifier_script.write_text(VERIFY_SOURCE, encoding="utf-8")
    output_path = root / f"{module}-verified-edit.json"
    verification_path = root / f"{module}-verification.json"
    verified = invoke(apphost, [
        module, "--workflow-script", "--mode", "edit",
        "--base-workflow-file", str(demo_path),
        "--script-file", str(edit_script),
        "--input-file", str(input_path),
        "--output-file", str(output_path),
        "--verify-script", str(verifier_script),
        "--reference-workflow-file", str(expected_reference),
        "--verification-output-file", str(verification_path),
    ])
    if verified.get("status") != "succeeded" or not output_path.is_file() or not verification_path.is_file():
        raise RuntimeError(f"{module} Lua Edit/Verify did not complete: {verified!r}")
    verification = json.loads(verification_path.read_text(encoding="utf-8"))
    if verification.get("passed") is not True or verification.get("runtimeEvidenceObserved") is True:
        raise RuntimeError(f"{module} verification did not report a clean model/script result: {verification!r}")
    expected_instance = json.loads(expected_reference.read_text(encoding="utf-8"))["instanceId"]
    actual_instance = json.loads(output_path.read_text(encoding="utf-8"))["instanceId"]
    if actual_instance != expected_instance:
        raise RuntimeError(f"{module} verified edit output differs from its expected reference")
    return {
        "module": module,
        "runtime_binding": runtime_binding,
        "runtime_version": runtime_version,
        "schema_demo_files": required,
        "edit_entry_point": "Lua Edit",
        "verify_entry_point": "Lua Verify",
        "verification_passed": verification["passed"],
        "checks": verification.get("totalChecks"),
        "runtime_evidence_observed": verification.get("runtimeEvidenceObserved", False),
        "result": "passed",
    }


def main(argv: list[str] | None = None) -> int:
    arguments = sys.argv[1:] if argv is None else argv
    if len(arguments) != 1:
        print("Usage: dotnet_package_smoke.py /absolute/path/to/loom", file=sys.stderr)
        return 2
    apphost = Path(arguments[0]).resolve()
    if not apphost.is_file():
        print(f"apphost not found: {apphost}", file=sys.stderr)
        return 2
    check_document_links(Path(invoke(apphost, ["--guide"])["docs_root"]).resolve())
    results = []
    with tempfile.TemporaryDirectory(prefix="loom-dotnet-package-smoke-") as temporary:
        root = Path(temporary)
        for module in ("agent", "skill"):
            results.append(smoke_module(apphost, module, root))
    print(json.dumps({
        "schema_version": "loom.dotnet-package-lua-edit-verify-smoke.v1",
        "apphost": str(apphost),
        "modules": results,
        "parity_claim": False,
    }, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
