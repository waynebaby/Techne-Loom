#!/usr/bin/env python3
"""Compile and exercise the two native Rust SO Lua workflow templates."""

from __future__ import annotations

import hashlib
import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Any


ROOT = Path(__file__).resolve().parents[2]
TEMPLATES = (
    (
        "loom-skill-enhancement",
        Path(".agents/skills/loom-skill-enhancement/assets/so-workflow/loom-skill-enhancement--so-template.lua.json"),
        "governance_state",
    ),
    (
        "loom-plan-execution",
        Path(".agents/skills/loom-plan-execution/assets/so-workflow/loom-plan-execution--so-template.lua.json"),
        "resolved_so_runtime",
    ),
)


from runtime_smoke import response_json

def invoke(apphost: Path, *arguments: str, expect_success: bool = True) -> subprocess.CompletedProcess[str]:
    result = subprocess.run(
        [str(apphost), *arguments],
        env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"},
        text=True,
        capture_output=True,
        check=False,
        timeout=120,
    )
    blocked = result.returncode == 3
    if blocked and response_json(result).get("status") != "blocked":
        raise AssertionError(f"exit 3 lacked blocked response: {result.stdout}")
    if ((result.returncode == 0 or blocked) != expect_success):
        raise AssertionError(
            f"unexpected exit {result.returncode}: {apphost} {' '.join(arguments)}\n"
            f"stdout:\n{result.stdout}\nstderr:\n{result.stderr}"
        )
    return result


def guide_version(apphost: Path) -> str:
    payload = json.loads(invoke(apphost, "--guide").stdout)
    version = payload.get("version")
    if not isinstance(version, str) or not version:
        raise AssertionError(f"Rust apphost guide has no version: {payload!r}")
    return version


def validate_lua_fields(source_fields: list[dict[str, Any]], projected_fields: list[dict[str, Any]]) -> None:
    # Legacy sessions retain their catalog. Compare every shared field, then
    # account for the Rust evidence paths and typed projection destinations.
    allowed = {"path", "type", "itemType", "nullable", "owner", "description"}
    shared = [
        {key: value for key, value in field.items() if key in allowed}
        for field in source_fields if "/" not in field["path"]
    ]
    expected = {f["path"]: f for f in shared}
    evidence = [
        "existing_skill_markdown_review", "existing_package_lock_review", "resolved_guide_surface",
        "reference_pack_manifest", "workflow_design_evidence", "gate_failure_guidance_review",
        "reference_authority_decision", "layered_static_validation", "expression_audit", "projection_matrix",
        "gate_producer_route_matrix", "previous_runnable_reference_disposition", "weave_out_subagent_review",
        "workflow_compile_feedback",
    ]
    for name in ("batch_migration_evidence", "decision_evidence_manifest", "runtime_semantic_probe_evidence",
                 "review_fix_loop_evidence"):
        evidence.extend((name, "serial_validation_evidence." + name))
    for parent in evidence:
        if expected[parent]["type"] != "object":
            raise AssertionError(f"Evidence parent must accept an object: {parent}")
        path = parent + ".path"
        expected[path] = dict(path=path, type="string", nullable=False, owner="agent",
                              description="Path to the complete evidence in the external run directory.")
    for field in shared:
        path = field["path"]
        if path.startswith("scope_analysis."):
            dest = "aggregated_plan_findings." + path
        elif path.startswith("commit_report_ready."):
            dest = "serial_validation_evidence." + path
        else:
            continue
        expected[dest] = dict(field, path=dest)
    actual = {f["path"]: f for f in projected_fields}
    if len(actual) != len(projected_fields):
        raise AssertionError("Duplicate Lua field path")
    if actual != expected:
        drift = sorted(k for k in expected.keys() | actual.keys() if expected.get(k) != actual.get(k))
        raise AssertionError(f"Unexpected Lua field or projection drift: {drift}")


def verify_lua_contract_projection() -> dict[str, Any]:
    canonical_path = ROOT / ".agents/skills/loom-skill-enhancement/assets/so-workflow/contract.json"
    lua_path = ROOT / ".agents/skills/loom-skill-enhancement/assets/so-workflow/contract.lua.json"
    canonical = json.loads(canonical_path.read_text(encoding="utf-8"))
    lua_contract = json.loads(lua_path.read_text(encoding="utf-8"))
    source_fields = canonical.get("context_fields", {}).get("fields")
    projected_fields = lua_contract.get("context_fields", {}).get("fields")
    if not isinstance(source_fields, list) or not isinstance(projected_fields, list):
        raise AssertionError("Canonical and Lua contracts must both contain context_fields.fields arrays")
    validate_lua_fields(source_fields, projected_fields)
    return {
        "canonical_field_count": len(source_fields),
        "slash_path_count_filtered": sum(
            1 for field in source_fields if isinstance(field, dict) and isinstance(field.get("path"), str) and "/" in field["path"]
        ),
        "lua_field_count": len(projected_fields),
        "contract_sha256": hashlib.sha256(lua_path.read_bytes()).hexdigest(),
    }


def set_runtime_identity(workflow: dict[str, Any], version: str, skill_root: Path) -> dict[str, Any]:
    candidate = json.loads(json.dumps(workflow))
    if candidate.get("runtimeBinding") != "rust-so":
        raise AssertionError("Native SO template is not bound to rust-so")
    expression = candidate.get("expressionBinding", {})
    if expression.get("language") != "lua" or expression.get("languageVersion") != "5.4":
        raise AssertionError("Native SO template is not bound to Lua 5.4")
    candidate["runtimeVersion"] = version
    context = candidate.setdefault("context", {})
    context["target_skill_path"] = str(skill_root.resolve())
    binding = candidate.get("contractBinding")
    if not isinstance(binding, dict):
        raise AssertionError("Native SO template has no contractBinding")
    binding["assetRootPath"] = str(skill_root.resolve())
    return candidate


def initial_wait(workflow: dict[str, Any]) -> tuple[str, str]:
    groups = workflow.get("activeWaitGroups") or []
    if not groups:
        raise AssertionError(f"Template run did not persist an initial wait: {workflow.get('status')!r}")
    group = groups[0]
    entries = group.get("entries") or []
    pending = next((entry for entry in entries if not entry.get("completed")), None)
    if not pending:
        raise AssertionError("Initial template wait has no pending entry")
    return str(pending.get("transitionId", "")), str(pending.get("waitId", ""))


def payload_for(template_name: str) -> dict[str, Any]:
    if template_name == "loom-skill-enhancement":
        return {"governance_state": "already_so_enhanced"}
    return {
        "published_package_workflow_evidence": "smoke://published-package-evidence",
        "runtime_preflight_result": "smoke://runtime-preflight",
        "resolved_runtime_version_ref": "smoke://runtime-version",
        "runtime_package_identity_ref": ["smoke://runtime-package"],
        "runtime_extraction_directory_ref": "smoke://runtime-extraction",
        "resolved_so_runtime": {},
    }


def invalid_payload_for(template_name: str) -> dict[str, Any]:
    if template_name == "loom-skill-enhancement":
        return {"governance_state": {"invalid": "object instead of string"}}
    payload = payload_for(template_name)
    payload["runtime_preflight_result"] = {"invalid": "object instead of string"}
    return payload


def envelope(transition_id: str, wait_id: str, payload: dict[str, Any]) -> dict[str, Any]:
    return {
        "transition_id": transition_id,
        "wait_id": wait_id,
        "correlation_key": None,
        "result_id": f"template-smoke-{transition_id}",
        "payload": payload,
    }


def exercise_template(apphost: Path, version: str, template_name: str, template_relative: Path,
                      root: Path) -> dict[str, Any]:
    source_path = ROOT / template_relative
    if not source_path.is_file():
        raise FileNotFoundError(f"Native Rust workflow template is missing: {source_path}")
    source = json.loads(source_path.read_text(encoding="utf-8"))
    owner_slug = source.get("ownerSkillSlug")
    if owner_slug != template_name:
        raise AssertionError(f"Template owner mismatch for {source_path}: {owner_slug!r}")
    skill_root = ROOT / ".agents/skills" / template_name
    copy_file = root / f"{owner_slug}--so-template-smoke.json"
    candidate = set_runtime_identity(source, version, skill_root)
    copy_file.write_text(json.dumps(candidate, indent=2) + "\n", encoding="utf-8")
    invoke(apphost, "skill", "compile", "--workflow-file", str(copy_file))
    before_run = copy_file.read_bytes()
    run_payload = response_json(invoke(apphost, "skill", "run", "--workflow-file", str(copy_file),
                                    "--operation-id", f"{template_name}-run-1"))
    state_bytes = copy_file.read_bytes()
    state = json.loads(state_bytes)
    transition_id, wait_id = initial_wait(state)
    if not transition_id or not wait_id or state_bytes == before_run:
        raise AssertionError("Template run did not persist a new initial wait")

    invalid_file = root / f"{template_name}-invalid-resume.json"
    invalid_file.write_text(json.dumps(envelope(transition_id, wait_id, invalid_payload_for(template_name))), encoding="utf-8")
    invoke(
        apphost,
        "skill", "resume", "--workflow-file", str(copy_file), "--result-file", str(invalid_file),
        "--operation-id", f"{template_name}-invalid-resume-1", expect_success=False,
    )
    if copy_file.read_bytes() != state_bytes:
        raise AssertionError(f"Invalid {template_name} resume mutated the workflow")

    valid_file = root / f"{template_name}-valid-resume.json"
    valid_file.write_text(json.dumps(envelope(transition_id, wait_id, payload_for(template_name))), encoding="utf-8")
    invoke(
        apphost,
        "skill", "resume", "--workflow-file", str(copy_file), "--result-file", str(valid_file),
        "--operation-id", f"{template_name}-resume-1",
    )
    final_bytes = copy_file.read_bytes()
    final_state = json.loads(final_bytes)
    if final_bytes == state_bytes or len(final_state.get("history") or []) <= len(state.get("history") or []):
        raise AssertionError(f"Valid {template_name} resume did not advance persisted workflow state")
    if final_state.get("status") != "waitingExternal":
        raise AssertionError(f"Valid {template_name} resume did not stop at the next external wait")
    next_groups = final_state.get("activeWaitGroups") or []
    next_entries = next_groups[0].get("entries", []) if next_groups else []
    next_pending = next((entry for entry in next_entries if not entry.get("completed")), None)
    next_transition = next_pending.get("transitionId") if next_pending else None
    if not isinstance(next_transition, str) or next_transition == transition_id:
        raise AssertionError(f"Valid {template_name} resume did not advance to a new wait: {next_transition!r}")
    return {
        "template": str(template_relative),
        "workflow_copy": str(copy_file),
        "workflow_copy_sha256_after_resume": hashlib.sha256(final_bytes).hexdigest(),
        "runtime_version": version,
        "first_transition_id": transition_id,
        "first_wait_id": wait_id,
        "next_transition_id": next_transition,
        "initial_status": state.get("status"),
        "status_after_resume": final_state.get("status"),
        "invalid_resume_rejected_unchanged": True,
        "valid_resume_advanced": True,
        "run_result_type": run_payload.get("type"),
    }


def main() -> int:
    if len(sys.argv) != 2:
        raise SystemExit("Usage: skill_template_smoke.py <loom-apphost>")
    apphost = Path(sys.argv[1]).resolve()
    if not apphost.is_file():
        raise SystemExit(f"Loom apphost not found: {apphost}")
    version = guide_version(apphost)
    if not version.endswith("-beta"):
        raise AssertionError(f"Native SO template smoke expects a beta Rust apphost, got {version}")
    if json.loads(invoke(apphost, "--version").stdout).get("implementation") != "rust":
        raise AssertionError("Native SO template smoke requires the Rust apphost")
    projection = verify_lua_contract_projection()
    with tempfile.TemporaryDirectory(prefix="loom-rust-skill-template-smoke-") as temporary:
        root = Path(temporary)
        results = [exercise_template(apphost, version, name, relative, root) for name, relative, _ in TEMPLATES]
    print(json.dumps({"version": version, "contract_projection": projection, "templates": results}, indent=2))
    print("Native Rust SO template compile, initial wait/resume, and invalid-resume checks passed.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
