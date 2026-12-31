"""Exercise package selection in the test harness and start real SO templates with only the apphost."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
TEMPLATES = (
    (
        "loom-skill-enhancement",
        Path(".agents/skills/loom-skill-enhancement/assets/so-workflow/loom-skill-enhancement--so-template.lua.json"),
    ),
    (
        "loom-plan-execution",
        Path(".agents/skills/loom-plan-execution/assets/so-workflow/loom-plan-execution--so-template.lua.json"),
    ),
)


class ConsumerDirectory(tempfile.TemporaryDirectory):
    def cleanup(self):
        # Windows can briefly retain a sharing lock after the apphost exits.
        # Repeat only cleanup, leaving the test and permanent failures intact.
        for delay in (0.05, 0.1, 0.2, 0.4, 0.8, 1.6):
            try:
                return super().cleanup()
            except PermissionError as error:
                if getattr(error, "winerror", None) != 32:
                    raise
                time.sleep(delay)
        super().cleanup()


def main(feed, version, apphost):
    with ConsumerDirectory() as directory:
        root = Path(directory)
        native = {**os.environ, "PATH": "", "LOOM_NO_COMPAT_HINT": "1"}
        command = [apphost.resolve(), "runtime", "resolve", "--version", version,
                   "--cache", root / "cache", "--offline"]

        def select(source, *options):
            return subprocess.check_output([*command, "--feed", source, *options], env=native, text=True, timeout=90).strip()

        app = Path(select(feed))
        assert app.is_absolute() and "rust" in app.parts
        assert json.loads(subprocess.check_output([app, "--version"], env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"}))["version"] == version
        guide = json.loads(subprocess.check_output([app, "--guide"], env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"}))
        for field, relative in (("guide_path", "loom-guide.md"), ("contract_index_path", "contracts/index.md"),
                                ("builder_template_path", "contracts/workflow-builder.lua")):
            file = Path(guide[field])
            assert file.is_absolute() and file.samefile(app.parent / "docs/en" / relative), (field, file)
            assert file.read_bytes().strip(), field
        for module, product in (("agent", "ao"), ("skill", "so")):
            config = json.loads(select(feed, "--mcp", module))
            server = config["mcpServers"][f"loom-{product}-{version}"]
            assert server == {"command": str(app), "args": [module, "mcp", "stdio"]}
        handoff_results = []
        for skill in ("loom-plan-execution", "loom-skill-enhancement"):
            workflow = root / f"{skill}--test.json"
            # The isolated candidate may be newer than the public lock. Never
            # retarget the source template or an existing instance.
            owner = root / ".copilot/skills" / skill
            shutil.copytree(ROOT / ".agents/skills" / skill, owner)
            lock_file = owner / "assets/so-workflow/so-package-lock.json"
            lock = json.loads(lock_file.read_text(encoding="utf-8"))
            lock["resolved_version"] = version
            lock_file.write_text(json.dumps(lock), encoding="utf-8")
            start = [app, "skill", "start", "--skill-root", owner, "--workflow-file", workflow]
            template = owner / lock["runtime_implementation_selection"]["new_beta_so_workflow"]["template"]
            data = json.loads(template.read_bytes())
            data["runtimeVersion"] = version
            template.write_text(json.dumps(data, ensure_ascii=False), encoding="utf-8")
            original = template.read_bytes()
            # Exercise the shipping entry point with no interpreters on PATH.
            assert Path(select(feed, "--skill-root", owner)).samefile(app)
            reject_bad_starts(start, native, lock_file, template, version)
            initial = boundary(start)
            second = root / f"{skill}--second.json"
            second_start = [*start[:-1], second]
            if skill == "loom-skill-enhancement":
                # Pass only the public target input, independently of the owner and cwd.
                target = root / "workspace/.agents/skills/loom-plan-execution"
                shutil.copytree(ROOT / ".agents/skills" / target.name, target)
                caller = root / "cross-target.json"
                caller.write_text(json.dumps({"target_skill_path": str(target.resolve())}), encoding="utf-8")
                second_start.extend(["--context-file", caller])
            another = boundary(second_start)
            if skill == "loom-skill-enhancement":
                state = json.loads(second.read_bytes())
                binding = state["contractBinding"]
                assert "assetRootInput" not in binding and Path(binding["assetRootPath"]).samefile(owner)
                assert Path(state["context"]["target_skill_path"]).samefile(target)
                assert state["caseId"] and state["runId"] and another["can_resume"]
                assert state["workflowKind"] == "target_skill_enhancement"
                assert state["caseId"] != initial["case_id"] and state["caseId"] == another["case_id"]
                assert state["context"]["workflow_file"] == str(second.absolute())
                handoff_results.append(check_template(skill, second, another))
            for path, payload in ((workflow, initial), (second, another)):
                state = json.loads(path.read_text(encoding="utf-8"))
                assert payload["run_id"] == state["runId"]
                assert state["runId"] and not state["runId"].startswith("template:"), state["runId"]
                events = Path(f"{path}.events.jsonl").read_text(encoding="utf-8").splitlines()
                assert events and all(json.loads(line)["run_id"] == state["runId"] for line in events)
            assert initial["run_id"] != another["run_id"]
            assert initial["instance_id"] != another["instance_id"]
            assert template.read_bytes() == original
            handoff_results.append(check_template(skill, workflow, initial))
            assert Path(select(feed, "--workflow-file", workflow)) == app
            assert json.loads(workflow.read_text(encoding="utf-8"))["runtimeBinding"] == "rust-so"
            if skill == "loom-plan-execution":
                objective = "Deliver the reviewed plan"
                caller = root / "caller.json"
                caller.write_text(json.dumps({"plan": {"requested_business_outcome": objective}}),
                                  encoding="utf-8")
                # No caller objective must fail without consuming the wait. With
                # the objective present, the Lua scope predicate still applies.
                for case, scope in [("missing", "Review the plan"), ("blank", "   "), ("valid", "Review the plan")]:
                    if case != "missing":
                        workflow = root / f"{skill}--{case}-scope.json"
                        start[-1] = workflow
                        boundary([*start, "--context-file", caller])
                    for transition, payload in [
                        ("reacquire_runtime", {"resolved_so_runtime": {}, "runtime_preflight_result": "ready",
                            "published_package_workflow_evidence": "fixture://verified-package",
                            "runtime_package_identity_ref": ["package"], "runtime_extraction_directory_ref": "app",
                            "resolved_runtime_version_ref": version, "unmapped": "ignore"}),
                        ("capture_guide", {"resolved_guide_surface": {}, "resolved_guide_surface_ref": "guide"}),
                        ("collect_governance_scope", {"governanceScope": scope}),
                    ]:
                        state = json.loads(workflow.read_text(encoding="utf-8"))
                        assert "unmapped" not in state["context"]
                        pending = state["activeWaitGroups"][0]["entries"][0]
                        assert pending["transitionId"] == "transition." + transition
                        result = root / "result.json"
                        result.write_text(json.dumps({"transition_id": pending["transitionId"],
                            "wait_id": pending["waitId"], "payload": payload}), encoding="utf-8")
                        resume_command = [app, "skill", "resume", "--workflow-file", workflow, "--result-file", result]
                        if case == "missing" and transition == "collect_governance_scope":
                            before = workflow.read_bytes()
                            rejected = subprocess.run(resume_command, env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"}, capture_output=True, text=True, timeout=90)
                            assert rejected.returncode == 2
                            diagnostic = json.loads(rejected.stdout.splitlines()[1])["payload"]["diagnostic"]
                            assert diagnostic["code"] == "MISSING_REQUIRED_INPUT"
                            assert diagnostic["field"] == "plan.requested_business_outcome"
                            assert workflow.read_bytes() == before
                        else:
                            boundary(resume_command)
                    state = json.loads(workflow.read_text(encoding="utf-8"))
                    if case == "valid":
                        assert state["status"] == "waitingExternal" and state["currentNodeId"] == "state.review"
                        assert state["context"]["terminal_business_objective"] == objective
                    else:
                        assert "governanceScope" not in state["context"]
                        assert state["currentNodeId"] != "state.review"

        for test in ("skill_template_smoke.py", "mcp_smoke.py"):
            subprocess.run([sys.executable, Path(__file__).with_name(test), app], check=True, timeout=120)

        print(json.dumps({"handoff_templates": handoff_results}, indent=2))

        legacy = root / "legacy"
        legacy.mkdir()
        for path in feed.glob("Techne.Loom.Runtime.*.nupkg*"):
            if ".Rust." not in path.name:
                shutil.copyfile(path, legacy / path.name)
        for options in ([], ["--mcp", "agent"], ["--mcp", "skill"], ["--implementation", "dotnet"]):
            rejected = subprocess.run([*command, "--feed", legacy, *options], env=native, capture_output=True)
            assert rejected.returncode and not rejected.stdout, rejected
        package = next(feed.glob("Techne.Loom.Runtime.Rust.*.nupkg"))
        for bad in (b"", b"incorrect", b"not a package"):
            (legacy / package.name).write_bytes(bad)
            (legacy / (package.name + ".sha512")).write_text("invalid")
            rejected = subprocess.run([*command, "--feed", legacy], env=native, capture_output=True)
            assert rejected.returncode == 2 and not rejected.stdout and b"SHA-512" in rejected.stderr
        saved = root / "legacy-instance.json"
        saved.write_text(json.dumps(dict(instanceId="saved", runtimeBinding="dotnet-so",
                                         runtimeVersion=version, history=[{"step": 1}])))
        managed = Path(select(legacy, "--workflow-file", saved))
        assert "dotnet" in managed.parts
        for option in (["--mcp", "agent"], ["--implementation", "rust"], ["--skill-root", owner]):
            rejected = subprocess.run([*command, "--feed", legacy, "--workflow-file", saved, *option],
                                      env=native, capture_output=True)
            assert rejected.returncode == 2 and not rejected.stdout
        legacy.rename(root / "disconnected")
        assert Path(select(legacy, "--implementation", "dotnet", "--workflow-file", saved)) == managed


def reject_bad_starts(command, env, lock_file, template, version):
    output = Path(command[-1])
    lock_bytes, template_bytes = lock_file.read_bytes(), template.read_bytes()

    def reject(*extra):
        failed = subprocess.run([*command, *extra], env=env, capture_output=True)
        assert failed.returncode == 2 and not output.exists(), (failed.stdout, failed.stderr)

    try:
        for pin, bad in (("runtime_binding", "dotnet-so"), ("contract", "assets/so-workflow/missing.json"),
                         ("template", "../other.json"), ("expression_language", "csharp"),
                         ("expression_language_version", "5.3"), ("contract", None)):
            lock = json.loads(lock_bytes)
            lock["runtime_implementation_selection"]["new_beta_so_workflow"][pin] = bad
            lock_file.write_text(json.dumps(lock), encoding="utf-8")
            reject()
        for key, value in (("rust_absence_fallback", "dotnet"), ("new_cli_and_mcp", "auto"),
                           ("beta_new_cli_and_mcp", None), ("failure_is_absence", True)):
            lock = json.loads(lock_bytes)
            lock["runtime_implementation_selection"][key] = value
            lock_file.write_text(json.dumps(lock), encoding="utf-8")
            reject()
        lock = json.loads(lock_bytes)
        lock["resolved_version"] = version + ".wrong"
        lock_file.write_text(json.dumps(lock), encoding="utf-8")
        reject()
        lock_file.write_bytes(lock_bytes)
        for key, value in (("ownerSkillSlug", "other"), ("runtimeVersion", "0.0.0-wrong"),
                           ("runtimeBinding", "dotnet-so"), ("status", "waitingExternal")):
            graph = json.loads(template_bytes)
            graph[key] = value
            template.write_text(json.dumps(graph), encoding="utf-8")
            reject()
        template.write_bytes(template_bytes)
        for subject in [".", str(output.parent / "missing"), str(template)]:
            context = output.with_suffix(".bad-context")
            context.write_text(json.dumps({"target_skill_path": subject}), encoding="utf-8")
            reject("--context-file", context)
    finally:
        lock_file.write_bytes(lock_bytes)
        template.write_bytes(template_bytes)


def boundary(command):
    result = subprocess.run(command, capture_output=True, text=True, encoding="utf-8", timeout=90,
                            env={**os.environ, "PATH": "", "LOOM_NO_COMPAT_HINT": "1"})
    assert result.returncode == 3, (result.returncode, result.stdout, result.stderr)
    lines = result.stdout.splitlines()
    assert lines[0] == "<so_property>" and lines[2] == "</so_property>", lines
    frame = json.loads(lines[1])
    assert frame["type"] == "boundary" and frame["payload"]["status"] == "blocked"
    return frame["payload"]



def expected_fields(
    template: dict[str, Any],
    pending_transitions: list[dict[str, Any]],
    required_inputs: list[str],
) -> list[dict[str, Any]]:
    binding = template.get("contractBinding") or {}
    owner = Path(binding["assetRootPath"])
    assert owner.is_absolute() and owner.name == template["ownerSkillSlug"]
    contract_path = owner / binding["path"]
    contract = json.loads(contract_path.read_text(encoding="utf-8"))
    paths = set(required_inputs)
    for transition in pending_transitions:
        output_path = transition.get("outputPath")
        if isinstance(output_path, str):
            paths.add(output_path)
        bindings = (transition.get("command") or {}).get("parameters", {}).get("outputBindings") or {}
        paths.update(bindings)
    # Direct successors can consume fields through projection bindings.
    for transition in pending_transitions:
        target = template["nodes"][transition["targetNodeId"]]
        for group in target.get("groups", []):
            for tid in group["transitionIds"]:
                params = template["nodes"][tid].get("command", {}).get("parameters", {})
                for source in params.get("outputBindings", {}).values():
                    if isinstance(source, str) and source.startswith(("$context:", "$payload:")):
                        paths.add(source.split(":", 1)[1])
    fields = []
    for declaration in contract.get("context_fields", {}).get("fields", []):
        if declaration.get("path") not in paths:
            continue
        fields.append(
            {
                "path": declaration.get("path"),
                "type": declaration.get("type"),
                "nullable": declaration.get("nullable"),
                "owner": declaration.get("owner"),
                "description": declaration.get("description"),
                "item_type": declaration.get("item_type", declaration.get("itemType")),
                "value_type": declaration.get("value_type", declaration.get("valueType")),
                "minimum": declaration.get("minimum"),
                "maximum": declaration.get("maximum"),
                "allowed_values": declaration.get("allowed_values", declaration.get("allowedValues", [])),
                "suggested_values": declaration.get("suggested_values", declaration.get("suggestedValues", [])),
                "suggestion_reason": declaration.get("suggestion_reason", declaration.get("suggestionReason")),
                "consumer_expressions": None,
                "host_decision_guidance": (
                    "Collect this decision from the user; do not infer or override it."
                    if declaration.get("owner") == "user"
                    else None
                ),
            }
        )
    return sorted(fields, key=lambda field: field["path"])


def check_template(template_name, workflow_path, payload):
    relative_path = dict(TEMPLATES)[template_name]
    state = json.loads(workflow_path.read_text(encoding="utf-8"))
    groups = state.get("activeWaitGroups") or []
    if not groups:
        raise AssertionError(f"{template_name} did not persist a boundary wait")
    entries = groups[0].get("entries") or []
    pending_entries = [entry for entry in entries if not entry.get("completed")]
    pending_transitions = [state["nodes"][entry["transitionId"]] for entry in pending_entries]
    if not pending_transitions:
        raise AssertionError(f"{template_name} boundary has no pending transition")
    transition = pending_transitions[0]
    transition_id = transition["id"]
    assert payload["transition_id"] == transition_id
    assert payload["wait_id"] == pending_entries[0]["waitId"]
    assert payload["pending_waits"] == [
        {"transition_id": entry["transitionId"], "wait_id": entry["waitId"]}
        for group in groups for entry in group.get("entries", []) if not entry.get("completed")
    ]
    step_kind = transition.get("stepKind")
    if isinstance(step_kind, str) and step_kind:
        step_kind = step_kind[0].upper() + step_kind[1:]

    required_inputs = (
        (transition.get("command") or {}).get("parameters", {}).get("requiredInputs") or []
    )
    if payload.get("status") != "blocked":
        raise AssertionError(f"Expected a blocked SO property at external boundary, got {payload.get('status')!r}")
    expected = {
        "current_node_id": state.get("currentNodeId"),
        "current_step_kind": step_kind,
        "can_resume": True,
        "required_inputs": required_inputs,
        "projection_contract": {
            "required_inputs": required_inputs,
            "resume_output_key": (transition.get("command") or {}).get("parameters", {}).get("resumeOutputKey"),
            "output_path": transition.get("outputPath"),
            "projection_mode": (transition.get("command") or {}).get("parameters", {}).get("projectionMode"),
        },
    }
    for key, value in expected.items():
        if payload.get(key) != value:
            raise AssertionError(f"{template_name} handoff mismatch for {key}: expected {value!r}, got {payload.get(key)!r}")

    context = state.get("context") or {}
    expected_memory = {
        key: value
        for key, value in context.items()
        if any(part in key.lower() for part in ("memory", "summary", "note"))
    }
    if payload.get("memory_for_next_step") != expected_memory:
        raise AssertionError(f"{template_name} memory_for_next_step does not match the workflow context")
    if payload.get("context_field_warnings") not in ([], None):
        raise AssertionError(f"{template_name} context_field_warnings should be empty for the checked-in valid template")

    hint = transition.get("description") or transition.get("name")
    if hint and payload.get("skill_hint") != hint:
        raise AssertionError(f"{template_name} skill_hint does not match the active transition")
    fields = payload.get("context_fields")
    if not isinstance(fields, list):
        raise AssertionError(f"{template_name} handoff omitted context_fields")
    actual_paths = [field.get("path") for field in fields if isinstance(field, dict)]
    contract_fields = expected_fields(state, pending_transitions, required_inputs)
    expected_paths = [field["path"] for field in contract_fields]
    if actual_paths != expected_paths:
        raise AssertionError(f"{template_name} context fields do not match the active template contract: {actual_paths!r}")
    for actual, declared in zip(fields, contract_fields):
        for key in ("type", "nullable", "owner", "description", "item_type", "value_type", "minimum", "maximum", "allowed_values", "suggested_values", "suggestion_reason", "host_decision_guidance"):
            if actual.get(key) != declared[key]:
                raise AssertionError(f"{template_name} context field {actual.get('path')} mismatch for {key}")
        if not isinstance(actual.get("consumer_expressions"), list):
            raise AssertionError(f"{template_name} context field omitted consumer_expressions")

    return {
        "template": str(relative_path),
        "status": payload["status"],
        "pending_transition_id": transition_id,
        "pending_step_kind": step_kind,
        "context_field_paths": actual_paths,
        "skill_hint_present": bool(payload.get("skill_hint")),
    }




if __name__ == "__main__":
    main(Path(sys.argv[1]), sys.argv[2], Path(sys.argv[3]))
