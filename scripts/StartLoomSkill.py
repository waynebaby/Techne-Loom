#!/usr/bin/env python3
"""Start a new external SO workflow using the owning skill's exact runtime lock."""
import argparse
import json
from pathlib import Path
import os
import subprocess
import sys
import uuid

SKILLS = Path(__file__).resolve().parents[1] / ".agents/skills"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("skill", choices=("loom-plan-execution", "loom-skill-enhancement"))
    parser.add_argument("output", type=Path)
    parser.add_argument("--feed", type=Path, help="trusted local package feed")
    parser.add_argument("--version", help="candidate version override, local feed only")
    parser.add_argument("--cache", type=Path)
    parser.add_argument("--context-file", type=Path, help="initial caller context for loom skill run")
    parser.add_argument("--offline", action="store_true")
    args = parser.parse_args()
    if args.version and not args.feed:
        parser.error("only a local candidate feed may override the skill lock")
    if args.context_file is not None and not args.context_file.is_file():
        parser.error("--context-file must point to an existing JSON file")
    output = args.output.absolute()
    prefix = args.skill + "--"
    if not output.name.startswith(prefix) or not output.name.endswith(".json") or len(output.name) <= len(prefix) + 5:
        parser.error(f"the workflow filename must be {prefix}<purpose>.json")
    if output.resolve().is_relative_to(SKILLS.resolve()) or output.exists() or output.is_symlink():
        parser.error("choose a fresh workflow file outside the skills directory")
    root = SKILLS / args.skill
    assets = root / "assets/so-workflow"
    lock = json.loads((assets / "so-package-lock.json").read_text(encoding="utf-8-sig"))
    version = args.version or lock["resolved_version"]
    # The lock forbids downgrading a beta session. An explicit local beta
    # candidate also needs Rust and target binding in a stable checkout.
    is_enhancer = args.skill == "loom-skill-enhancement"
    enhancement = is_enhancer and version.endswith("-beta")
    if is_enhancer and lock["resolved_version"].endswith("-beta") and not enhancement:
        parser.error("a beta enhancement requires a beta candidate")
    selection = lock["runtime_implementation_selection"]
    command = [sys.executable, Path(__file__).with_name("ResolveLoomRuntime.py"), "--version", version]
    if enhancement:
        pins = {
            "template": f"assets/so-workflow/{args.skill}--so-template.lua.json",
            "runtime_binding": "rust-so",
            "contract": "assets/so-workflow/contract.lua.json",
            "expression_language": "lua",
            "expression_language_version": "5.4",
        }
        policy = selection.get("new_beta_so_workflow")
        if (selection.get("beta_new_cli_and_mcp") != "rust-only"
                or selection.get("rust_package_id_template") != "Techne.Loom.Runtime.Rust.{rid}"
                or selection.get("rust_absence_fallback") != "disabled"
                or not isinstance(policy, dict)
                or any(policy.get(key) != value for key, value in pins.items())):
            parser.error("the enhancement lock must select Rust only for new beta workflows")
        command.extend(["--implementation", "rust"])
    if args.feed:
        command.extend(["--feed", args.feed])
    if args.cache:
        command.extend(["--cache", args.cache])
    if args.offline:
        command.append("--offline")
    app = Path(subprocess.check_output(command, text=True).strip())
    manifest = json.loads((app.parent / "runtime.json").read_text(encoding="utf-8-sig"))
    rust = manifest.get("implementation") == "rust"
    if enhancement and (not rust or manifest.get("version") != version):
        parser.error("expected the exact Rust enhancement apphost")
    policy = selection["new_beta_so_workflow" if rust else (
        "legacy_dotnet_resume_only" if "legacy_dotnet_resume_only" in selection
        else "legacy_and_dotnet_fallback_so_workflow")]
    template = (root / policy["template"]).resolve()
    if not template.is_relative_to(assets.resolve()):
        parser.error("template outside owning skill")
    workflow = json.loads(template.read_text(encoding="utf-8-sig"))
    if workflow["runtimeBinding"] != policy["runtime_binding"] or workflow["status"] != "readyToStart":
        parser.error("unexpected workflow owner or initial state")
    if enhancement:
        expression = workflow.get("expressionBinding", {})
        if (workflow.get("ownerSkillSlug") != args.skill
                or template.name != args.skill + "--so-template.lua.json"
                or workflow.get("contractBinding", {}).get("path") != policy["contract"]
                or not (root / policy["contract"]).is_file()
                or (expression.get("language"), expression.get("languageVersion")) != ("lua", "5.4")
                or (not args.version and workflow.get("runtimeVersion") != version)):
            parser.error("expected the locked Rust/Lua enhancement template and contract")
        if not args.version:
            start = [app, "skill", "start", "--skill-root", root, "--workflow-file", output]
            if args.context_file is not None:
                start.extend(["--context-file", args.context_file.resolve()])
            return subprocess.call(start, env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"})
    workflow["runtimeVersion"] = version
    workflow["instanceId"] = f"{args.skill}-{uuid.uuid4().hex}"
    workflow["contractBinding"]["assetRootPath"] = str(root)
    target = str(root)
    # A local candidate bypasses skill start but must pin the same subject
    # before compiling the external workflow and passing its context to run.
    if enhancement and args.context_file is not None:
        initial = json.loads(args.context_file.read_text(encoding="utf-8-sig"))
        if not isinstance(initial, dict):
            parser.error("initial context must be an object")
        target = initial.get("target_skill_path", target)
        if (not isinstance(target, str) or not Path(target).is_absolute()
                or not (Path(target) / "SKILL.md").is_file()
                or output.resolve().is_relative_to(Path(target).resolve())):
            parser.error("expected an absolute target_skill_path and an external workflow file")
        if Path(target).resolve() != root.resolve() and workflow["workflowKind"] == "so_self_bootstrap":
            workflow["workflowKind"] = "target_skill_enhancement"
            if workflow["caseId"] == args.skill + "-self-bootstrap":
                workflow["caseId"] = "target-skill-enhancement-" + workflow["instanceId"]
    workflow["context"]["target_skill_path"] = target
    output.parent.mkdir(parents=True, exist_ok=True)
    with output.open("x", encoding="utf-8") as stream:
        json.dump(workflow, stream, ensure_ascii=False, indent=2)
    subprocess.run([app, "skill", "compile", "--workflow-file", output], env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"}, check=True, stdout=subprocess.DEVNULL)
    run = [app, "skill", "run", "--workflow-file", output]
    if args.context_file is not None:
        run.extend(["--context-file", args.context_file.resolve()])
    return subprocess.call(run, env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"})


if __name__ == "__main__":
    sys.exit(main())
