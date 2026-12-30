#!/usr/bin/env python3
"""Compare source and isolated candidate handoff behavior on one Rust apphost.

All workflow and contract writes are confined to temporary roots. The inputs are
sanitized fixture values derived from the real owned SO template.
"""
from __future__ import annotations

import argparse
import json
import os
import subprocess
import tempfile
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
SOURCE_TEMPLATE = ROOT / ".agents/skills/loom-skill-enhancement/assets/so-workflow/loom-skill-enhancement--so-template.lua.json"

HANDOFFS = (
    ("transition.classify_governance", {"governance_state": "already_so_enhanced"}),
    ("transition.inspect_existing_skill_markdown", {"existing_skill_markdown_review": {}}),
)


def pending(doc: dict[str, Any]) -> tuple[str, str]:
    found = []
    for group in doc.get("activeWaitGroups", []):
        if group.get("completed") or group.get("timedOut"):
            continue
        for entry in group.get("entries", []):
            if not entry.get("completed"):
                found.append((entry.get("transitionId") or group.get("transitionId"), entry.get("waitId")))
    if len(found) != 1 or not all(isinstance(v, str) for v in found[0]):
        raise AssertionError(f"expected one pending wait, found {found}")
    return found[0]


def call(host: Path, *args: str, success: bool | None = None) -> subprocess.CompletedProcess[str]:
    result = subprocess.run([str(host), *args], env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"}, text=True, capture_output=True, timeout=45, check=False)
    if success is True and result.returncode not in (0, 3):
        raise RuntimeError(f"unexpected apphost exit {result.returncode}: {result.stdout} {result.stderr}")
    if success is False and result.returncode in (0, 3):
        raise AssertionError(f"invalid resume was accepted: {result.stdout}")
    return result


def run_sample(host: Path, template_path: Path, label: str, parent: Path) -> dict[str, Any]:
    root = parent / label
    target = root / "sanitized-target"
    target.mkdir(parents=True)
    template = json.loads(template_path.read_text(encoding="utf-8"))
    if template.get("runtimeVersion") != json.loads(call(host, "--version", success=True).stdout)["version"]:
        raise ValueError("template must already be bound to the specified Rust version")
    params = template["nodes"]["transition.build_shared_review_context"]["command"]["parameters"]
    for relative in params["checkedInAssets"]:
        path = (target / relative).resolve()
        if not path.is_relative_to(target.resolve()) or path == target:
            raise ValueError("fixture path escapes the temporary target")
        path.parent.mkdir(parents=True, exist_ok=True)
        if relative.endswith("contract.lua.json"):
            path.write_bytes(template_path.with_name("contract.lua.json").read_bytes())
        else:
            path.write_text("Sanitized migration probe fixture.\n", encoding="utf-8")

    template["caseId"] = "case.r5-migration-probe"
    template["runId"] = "run.r5-migration-probe"
    template["context"] = {"target_skill_path": str(target), "goal": "Probe isolated handoff behavior.",
                           "requested_target_skill_changes": "Sanitized fixture values."}
    template["contractBinding"]["assetRootPath"] = str(target)
    if template.get("ownerSkillSlug") != "loom-skill-enhancement":
        raise ValueError("migration probe expects a loom-skill-enhancement template")
    # Exercise the failing historical spelling and three adjacent ownership rules
    # through the same public host before comparing valid copies.
    rejected_names = {
        "workflow.json": "ownerSkillSlug",
        "loom-plan-execution--migration-probe.json": "ownerSkillSlug",
        "loom-skill-enhancement--.json": "non-empty purpose",
        "loom-skill-enhancement--migration-probe.txt": ".json' extension",
    }
    for index, (name, diagnostic) in enumerate(rejected_names.items()):
        invalid_path = root / name
        template["context"]["workflow_file"] = str(invalid_path)
        original = json.dumps(template).encode("utf-8")
        invalid_path.write_bytes(original)
        result = call(host, "skill", "run", "--workflow-file", str(invalid_path),
                      "--operation-id", f"wrong-name-{index}", success=False)
        frame = json.loads(result.stdout.strip().removeprefix("<so_property>").removesuffix("</so_property>"))
        if (result.returncode != 2 or frame["type"] != "error"
                or diagnostic not in frame["payload"]["message"]):
            raise AssertionError(f"{label}: unexpected filename diagnostic for {name}: {result.stdout[:600]}")
        if invalid_path.read_bytes() != original:
            raise AssertionError(f"{label}: invalid filename modified {name}")
    workflow = root / "loom-skill-enhancement--migration-probe.json"
    template["context"]["workflow_file"] = str(workflow)
    workflow.write_text(json.dumps(template), encoding="utf-8")

    initial = call(host, "skill", "run", "--workflow-file", str(workflow), "--operation-id", "probe-run", success=True)
    state = json.loads(workflow.read_text(encoding="utf-8"))
    first, _ = pending(state)
    if first != HANDOFFS[0][0]:
        raise AssertionError(f"{label}: initial boundary was {first}")
    initial_status = state.get("status")
    for index, (expected, payload) in enumerate(HANDOFFS[:1], 1):
        current = json.loads(workflow.read_text(encoding="utf-8"))
        transition, active_wait = pending(current)
        if transition != expected:
            raise AssertionError(f"{label}: expected {expected}, reached {transition}")
        result_file = root / f"result-{index}.json"
        result_file.write_text(json.dumps({"transition_id": transition, "wait_id": active_wait,
            "correlation_key": None, "result_id": f"probe-valid-{index}", "payload": payload}), encoding="utf-8")
        call(host, "skill", "resume", "--workflow-file", str(workflow), "--result-file", str(result_file),
             "--operation-id", f"probe-resume-{index}", success=True)
        state = json.loads(workflow.read_text(encoding="utf-8"))
        for key, value in payload.items():
            if state.get("context", {}).get(key) != value:
                raise AssertionError(f"{label}: projection omitted {key}")

    state = json.loads(workflow.read_text(encoding="utf-8"))
    boundary, boundary_wait = pending(state)
    if boundary != HANDOFFS[1][0]:
        raise AssertionError(f"unexpected recovery boundary {boundary}")
    before = workflow.read_bytes()
    invalid = root / "invalid.json"
    invalid.write_text(json.dumps({"transition_id": boundary, "wait_id": boundary_wait,
        "correlation_key": None, "result_id": "probe-invalid", "payload": {"unexpected": True}}), encoding="utf-8")
    rejected = call(host, "skill", "resume", "--workflow-file", str(workflow), "--result-file", str(invalid),
                    "--operation-id", "probe-invalid", success=False)
    unchanged = workflow.read_bytes() == before
    if not unchanged:
        raise AssertionError(f"{label}: rejected payload changed workflow bytes")
    recovery = HANDOFFS[1][1]
    valid = root / "recovery.json"
    valid.write_text(json.dumps({"transition_id": boundary, "wait_id": boundary_wait,
        "correlation_key": None, "result_id": "probe-recovery", "payload": recovery}), encoding="utf-8")
    call(host, "skill", "resume", "--workflow-file", str(workflow), "--result-file", str(valid),
         "--operation-id", "probe-recovery", success=True)
    final = json.loads(workflow.read_text(encoding="utf-8"))
    if not all(final["context"].get(k) == v for k, v in recovery.items()):
        raise AssertionError("recovery result was not projected")
    if pending(final)[0] != "transition.inspect_existing_package_lock":
        raise AssertionError("unexpected wait after recovery")
    before_replay = workflow.read_bytes()
    call(host, "skill", "resume", "--workflow-file", str(workflow), "--result-file", str(valid),
         "--operation-id", "probe-recovery", success=True)
    if workflow.read_bytes() != before_replay:
        raise AssertionError("replay changed the workflow")
    return {"initialStatus": initial_status, "firstBoundary": first,
            "rejectedFilenamesUnchanged": list(rejected_names),
            "handoffTransitions": [row[0] for row in HANDOFFS[:1]], "rejectedPayload": True,
            "rejectedWorkflowUnchanged": unchanged, "recoveryProjected": True, "replayUnchanged": True,
            "nextBoundary": pending(final)[0], "initialExit": initial.returncode,
            "rejectedExit": rejected.returncode, "finalStatus": final.get("status")}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--apphost", required=True, type=Path)
    parser.add_argument("--candidate-dir", required=True, type=Path)
    args = parser.parse_args()
    host = args.apphost.resolve(strict=True)
    candidate = (args.candidate_dir / "assets/so-workflow/loom-skill-enhancement--so-template.lua.json").resolve(strict=True)
    for checked in (candidate, candidate.with_name("contract.lua.json")):
        if not checked.resolve(strict=True).is_relative_to(args.candidate_dir.resolve(strict=True)):
            raise ValueError("candidate path escapes the isolated skill root")
        if checked.read_bytes() != SOURCE_TEMPLATE.with_name(checked.name).read_bytes():
            raise ValueError("source and isolated template/contract bytes must match before this probe")
    version = json.loads(call(host, "--version", success=True).stdout)
    if version.get("implementation") != "rust" or version.get("lua") != "5.4":
        raise ValueError("probe requires the exact Rust Lua 5.4 host")
    with tempfile.TemporaryDirectory(prefix="loom-r5-migration-probe-") as temporary:
        parent = Path(temporary)
        source = run_sample(host, SOURCE_TEMPLATE, "source", parent)
        migrated = run_sample(host, candidate, "candidate", parent)
    if source != migrated:
        raise AssertionError(f"source/candidate behavior differs:\nsource={source}\ncandidate={migrated}")
    print(json.dumps({"hostVersion": version["version"], "candidateTemplate": str(candidate),
                      "sameHostSourceCandidateBehavior": True, "covered": source}, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
