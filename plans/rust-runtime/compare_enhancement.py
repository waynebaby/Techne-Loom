#!/usr/bin/env python3
"""Compare .NET and Rust SO shared-context handoffs from sanitized historical inputs."""

from __future__ import annotations

import argparse
import copy
import json
import os
import subprocess
import sys
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
TEMPLATE = ROOT / ".agents/skills/loom-skill-enhancement/assets/so-workflow/loom-skill-enhancement--so-template.lua.json"
CONTRACT = ROOT / ".agents/skills/loom-skill-enhancement/assets/so-workflow/contract.lua.json"
FIXTURE_ROOT = ROOT / "tests/rust"
sys.path.insert(0, str(FIXTURE_ROOT))
from enhancement_handoff_smoke import HISTORICAL_HANDOFFS  # noqa: E402
sys.path.insert(0, str(Path(__file__).parent))
from cli_output import decode, normalize_output, same  # noqa: E402
from compare_workflows import expression, make_transition, make_workflow  # noqa: E402


HANDOFF_IDS = [transition_id for transition_id, _ in HISTORICAL_HANDOFFS]


def app_version(apphost: Path) -> str:
    request = {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": "2025-06-18", "capabilities": {},
        "clientInfo": {"name": "enhancement-pair-compare", "version": "1"}}}
    result = subprocess.run([str(apphost), "skill", "mcp", "stdio"], input=json.dumps(request) + "\n",
                            capture_output=True, text=True, check=True, timeout=20)
    return json.loads(result.stdout.splitlines()[0])["result"]["serverInfo"]["version"]


def write_assets(target_root: Path, checked_in_assets: list[str]) -> None:
    for relative in checked_in_assets:
        path = target_root / relative
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text("Sanitized paired enhancement fixture.\n", encoding="utf-8")


def reduced_workflow(runtime: str, version: str, template: dict[str, Any], owner_root: Path) -> dict[str, Any]:
    """Keep the six real template transition contracts and the seventh command in a true-expression fixture."""
    all_transition_ids = [*HANDOFF_IDS, "transition.build_shared_review_context"]
    transitions: list[dict[str, Any]] = []
    for transition_id in all_transition_ids:
        authored = copy.deepcopy(template["nodes"][transition_id])
        true_transition = make_transition(runtime, transition_id, authored.get("outputPath", "result.output"))
        authored.pop("satisfiesGateIds", None)
        authored["command"]["parameters"]["projectionMode"] = "canonical"
        authored["guardExpression"] = true_transition["guardExpression"]
        authored["passExpression"] = true_transition["passExpression"]
        authored["targetNodeId"] = "state.placeholder"
        transitions.append(authored)

    # Six results advance through their historical sequence, then enter the real seventh boundary.
    state_ids = ["state.start", *(f"state.after_{index}" for index in range(1, 7)),
                 "state.shared_review_context", "state.done"]
    for index, transition in enumerate(transitions[:6]):
        transition["targetNodeId"] = state_ids[index + 1]
    transitions[6]["targetNodeId"] = "state.done"
    expression_node = copy.deepcopy(template["nodes"]["transition.enter_shared_review_context"])
    true_expression = expression(runtime, True)
    expression_node["guardExpression"] = true_expression
    expression_node["passExpression"] = true_expression

    workflow = make_workflow(runtime, "skill", "enhancement-handoff", "firstPass", transitions,
                             version=version, contract_root=owner_root)
    workflow["instanceId"] = "workflow.enhancement-paired-handoff"
    workflow["caseId"] = "case.enhancement-paired-handoff"
    workflow["runId"] = "run.enhancement-paired-handoff"
    # This reduced graph covers handoff DTOs. The complete governed template is
    # exercised separately by enhancement_handoff_smoke.py.
    workflow["taskType"] = template["taskType"]
    workflow["workflowKind"] = template["workflowKind"]
    workflow["ownerSkillSlug"] = template["ownerSkillSlug"]
    workflow["contractBinding"]["path"] = "assets/so-workflow/contract.lua.json"
    workflow["contractBinding"]["assetRootPath"] = str(owner_root)
    workflow["context"] = {
        "target_skill_path": "fixture://target-skill",
        "goal": "Compare the shared review context handoff.",
        "requested_target_skill_changes": "Use sanitized historical payload shapes.",
    }
    states: dict[str, Any] = {}
    for index, state_id in enumerate(state_ids[:-2]):
        if state_id == "state.after_6":
            next_transition_ids = ["transition.enter_shared_review_context"]
        elif state_id == "state.shared_review_context":
            next_transition_ids = ["transition.build_shared_review_context"]
        else:
            next_transition_ids = [all_transition_ids[index]]
        states[state_id] = {
            "$kind": "state", "id": state_id, "name": state_id,
            "workflowPhase": f"{index + 1:02} Handoff",
            "groups": [{"id": f"group.{index}", "strategy": "firstPass", "transitionIds": next_transition_ids}],
        }
    states["state.shared_review_context"] = {
        "$kind": "state", "id": "state.shared_review_context", "name": "Shared Review Context",
        "workflowPhase": "07 Shared Review Context",
        "groups": [{"id": "group.shared-review", "strategy": "firstPass",
                    "transitionIds": ["transition.build_shared_review_context"]}],
    }
    states["state.done"] = {"$kind": "state", "id": "state.done", "name": "Done", "groups": [], "workflowPhase": "08 Done"}
    workflow["nodes"] = {**states, **{transition["id"]: transition for transition in transitions},
                         expression_node["id"]: expression_node}
    workflow["nodes"]["transition.enter_shared_review_context"]["targetNodeId"] = "state.shared_review_context"
    workflow["startNodeId"] = "state.start"
    workflow["currentNodeId"] = "state.start"
    workflow["endNodeId"] = "state.done"
    workflow["status"] = "readyToStart"
    workflow["history"] = []
    workflow["executionEvents"] = []
    workflow["activeWaitGroups"] = []
    workflow["operationLedger"] = {}
    workflow["fanoutCancellationSignals"] = []
    return workflow


def redact_host_paths(value: Any, host_root: Path) -> Any:
    if isinstance(value, str):
        return value.replace(str(host_root), "<host>")
    if isinstance(value, list):
        return [redact_host_paths(item, host_root) for item in value]
    if isinstance(value, dict):
        return {key: redact_host_paths(item, host_root) for key, item in value.items()}
    return value


def first_difference(left: Any, right: Any, path: str = "$") -> str | None:
    if type(left) is not type(right):
        return f"{path}: {left!r} != {right!r}"
    if isinstance(left, dict):
        if left.keys() != right.keys():
            return f"{path}.keys: {sorted(left)} != {sorted(right)}"
        for key in left:
            difference = first_difference(left[key], right[key], f"{path}.{key}")
            if difference:
                return difference
    elif isinstance(left, list):
        if len(left) != len(right):
            return f"{path}.length: {len(left)} != {len(right)}"
        for index, (a, b) in enumerate(zip(left, right)):
            difference = first_difference(a, b, f"{path}[{index}]")
            if difference:
                return difference
    elif left != right:
        return f"{path}: {left!r} != {right!r}"
    return None

def run_host(apphost: Path, artifact_root: Path, runtime: str, version: str,
             template: dict[str, Any]) -> tuple[list[dict[str, Any]], dict[str, Any]]:
    host_root = (artifact_root / runtime).resolve()
    host_root.mkdir(parents=True)
    target_root = host_root / "sanitized-target"
    target_root.mkdir()
    build_parameters = template["nodes"]["transition.build_shared_review_context"]["command"]["parameters"]
    write_assets(target_root, build_parameters["checkedInAssets"])
    workflow_file = host_root / f"{template['ownerSkillSlug']}--run.json"
    owner_root = host_root / template["ownerSkillSlug"]
    contract = json.loads(CONTRACT.read_bytes())
    contract.update(name="paired-enhancement", inputs={}, outputs={}, default_assumptions={})
    path = owner_root / template["contractBinding"]["path"]
    path.parent.mkdir(parents=True)
    path.write_text(json.dumps(contract), encoding="utf-8")
    workflow = reduced_workflow(runtime, version, template, owner_root)
    workflow_file.write_text(json.dumps(workflow), encoding="utf-8")

    outputs: list[dict[str, Any]] = []
    wait_ids: dict[str, str] = {}

    def call(action: str, operation_id: str, result_file: Path | None = None) -> dict[str, Any]:
        # Keep the CLI input relative in CI, but require an absolute path in every returned frame.
        args = [str(apphost), "skill", action, "--workflow-file", str(artifact_root / runtime / workflow_file.name),
                "--operation-id", operation_id, "--audit-output", str(host_root / "audit" / operation_id)]
        if result_file is not None:
            args.extend(["--result-file", str(result_file)])
        process = subprocess.run(args, env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"}, capture_output=True, check=False, timeout=60)
        (host_root / f"{operation_id}.stdout").write_bytes(process.stdout)
        (host_root / f"{operation_id}.stderr").write_bytes(process.stderr)
        if process.returncode not in (0, 3):
            raise ValueError(f"{runtime} {operation_id} failed {process.stdout[:800]} {process.stderr[:120]}")
        state = json.loads(workflow_file.read_text(encoding="utf-8"))
        normalized = normalize_output(process, "skill", action, workflow_file, state, wait_ids, runtime, version)
        normalized = redact_host_paths(normalized, host_root)
        (host_root / f"{operation_id}.normalized.json").write_text(
            json.dumps(normalized, indent=2) + "\n", encoding="utf-8")
        outputs.append(normalized)
        return state

    run_state = call("run", "paired-handoff-run")
    if run_state["status"] != "waitingExternal":
        raise AssertionError(f"{runtime} did not reach the first historical boundary")

    for index, (expected_transition, payload) in enumerate(HISTORICAL_HANDOFFS, start=1):
        state = json.loads(workflow_file.read_text(encoding="utf-8"))
        pending = next((entry for group in state["activeWaitGroups"] for entry in group["entries"]
                        if not group.get("completed") and not entry.get("completed")), None)
        if pending is None:
            raise AssertionError(f"{runtime} has no pending historical transition {expected_transition}")
        transition_id = pending.get("transitionId") or state["activeWaitGroups"][0].get("transitionId")
        if transition_id != expected_transition:
            raise AssertionError(f"{runtime} expected {expected_transition}, reached {transition_id}")
        result_file = host_root / f"historical-result-{index}.json"
        result_file.write_text(json.dumps({
            "transition_id": transition_id,
            "wait_id": pending["waitId"],
            "correlation_key": None,
            "result_id": f"fixture-result-{index}",
            "payload": payload,
        }), encoding="utf-8")
        state = call("resume", f"paired-handoff-resume-{index}", result_file)
        if state["status"] != "waitingExternal":
            raise AssertionError(f"{runtime} historical resume {index} failed to reach the next handoff")

    state = json.loads(workflow_file.read_text(encoding="utf-8"))
    pending_pair = next((group, entry) for group in state["activeWaitGroups"] for entry in group["entries"]
                        if not group.get("completed") and not entry.get("completed"))
    pending_group, pending = pending_pair
    pending_transition = pending.get("transitionId") or pending_group.get("transitionId")
    if state["currentNodeId"] != "state.shared_review_context" or pending_transition != "transition.build_shared_review_context":
        raise AssertionError(f"{runtime} failed to reach the seventh build_shared_review_context handoff: {pending_transition}")
    expected_operations = ["paired-handoff-run", *(f"paired-handoff-resume-{index}" for index in range(1, 7))]
    if "executionEvents" in state:
        if [event.get("operation_id") for event in state["executionEvents"]] != expected_operations:
            raise AssertionError(f"{runtime} execution event operation IDs are incorrect")
        if not all((event.get("instance_id"), event.get("case_id"), event.get("run_id")) ==
                   (state["instanceId"], state["caseId"], state["runId"]) for event in state["executionEvents"]):
            raise AssertionError(f"{runtime} execution event identity does not match workflow")
    else:
        # Managed .NET persists node history and the event sidecar, while Rust
        # additionally persists operation-correlated executionEvents in workflow JSON.
        if not state.get("history") or not Path(str(workflow_file) + ".events.jsonl").is_file():
            raise AssertionError(f"{runtime} did not persist history/event evidence")
        if (state.get("instanceId"), state.get("caseId"), state.get("runId")) != (
                "workflow.enhancement-paired-handoff", "case.enhancement-paired-handoff", "run.enhancement-paired-handoff"):
            raise AssertionError(f"{runtime} persisted workflow event identity is incorrect")

    # Invalid output key must fail without mutating canonical workflow state.
    before_failure = workflow_file.read_bytes()
    invalid_file = host_root / "invalid-shared-context-result.json"
    invalid_file.write_text(json.dumps({
        "transition_id": "transition.build_shared_review_context",
        "wait_id": pending["waitId"], "correlation_key": None,
        "result_id": "fixture-invalid-shared-context", "payload": {"unexpected": True},
    }), encoding="utf-8")
    failure = subprocess.run([str(apphost), "skill", "resume", "--workflow-file", str(workflow_file),
                              "--operation-id", "paired-invalid-shared-context", "--result-file", str(invalid_file)],
                             env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"},
                             capture_output=True, text=True, check=False, timeout=60)
    if failure.returncode in (0, 3) or workflow_file.read_bytes() != before_failure:
        raise AssertionError(f"{runtime} accepted or persisted an invalid shared-context result")
    (host_root / "invalid-shared-context.stdout").write_text(failure.stdout, encoding="utf-8")
    (host_root / "invalid-shared-context.stderr").write_text(failure.stderr, encoding="utf-8")
    error_frames = decode(failure.stdout.encode(), "skill", failure.returncode, "failed", "resume")
    if failure.stderr or error_frames[0]["payload"]["diagnostic"] != dict(
            code="MISSING_REQUIRED_INPUT", field="shared_review_context", expected="present", actual="missing"):
        raise AssertionError(f"{runtime} did not identify the missing shared context output")
    error_frames = redact_host_paths(error_frames, host_root)
    outputs.append({"exit": failure.returncode, "frames": error_frames})

    context_result = host_root / "shared-context-result.json"
    context_result.write_text(json.dumps({
        "transition_id": "transition.build_shared_review_context",
        "wait_id": pending["waitId"], "correlation_key": None,
        "result_id": "fixture-shared-context", "payload": {
            "shared_review_context": {
                "context_kind": "shared_enhancement_review_context", "bounded": True,
                "context_hash": "fixture-hash", "source_manifest": [], "checkedInAssets": [],
            },
        },
    }), encoding="utf-8")
    final_state = call("resume", "paired-shared-context-resume", context_result)
    (host_root / "final-workflow.json").write_text(json.dumps(final_state, indent=2) + "\n", encoding="utf-8")
    if final_state["context"].get("shared_review_context", {}).get("context_kind") != "shared_enhancement_review_context":
        raise AssertionError(f"{runtime} did not project the seventh handoff output")
    return outputs, final_state


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--dotnet-apphost", required=True, type=Path)
    parser.add_argument("--rust-apphost", required=True, type=Path)
    parser.add_argument("--artifacts", required=True, type=Path)
    args = parser.parse_args()
    dotnet = args.dotnet_apphost.resolve()
    rust = args.rust_apphost.resolve()
    if not dotnet.is_file() or not rust.is_file():
        raise FileNotFoundError("Both apphost paths must point to existing executables")
    template = json.loads(TEMPLATE.read_text(encoding="utf-8"))
    args.artifacts.mkdir(parents=True, exist_ok=True)
    versions = {"dotnet": app_version(dotnet), "rust": app_version(rust)}
    dotnet_outputs, dotnet_state = run_host(dotnet, args.artifacts, "dotnet", versions["dotnet"], template)
    rust_outputs, rust_state = run_host(rust, args.artifacts, "rust", versions["rust"], template)
    if not same(dotnet_outputs, rust_outputs):
        failure = {"versions": versions, "dotnet": dotnet_outputs, "rust": rust_outputs}
        (args.artifacts / "comparison-failure.json").write_text(json.dumps(failure, indent=2) + "\n", encoding="utf-8")
        raise ValueError("SO handoff CLI DTOs or audited outputs differ: " + str(first_difference(dotnet_outputs, rust_outputs)))
    stable_state_fields = ("instanceId", "caseId", "runId", "status", "currentNodeId", "context")
    dotnet_projection = {key: dotnet_state.get(key) for key in stable_state_fields}
    rust_projection = {key: rust_state.get(key) for key in stable_state_fields}
    if not same(dotnet_projection, rust_projection):
        failure = {"versions": versions, "dotnet": dotnet_projection, "rust": rust_projection}
        (args.artifacts / "state-comparison-failure.json").write_text(json.dumps(failure, indent=2) + "\n", encoding="utf-8")
        raise ValueError("SO handoff context/status projection differs; see state-comparison-failure.json")
    report = {
        "versions": versions,
        "matched_transitions": [*HANDOFF_IDS, "transition.build_shared_review_context"],
        "cli_calls_per_runtime": len(dotnet_outputs),
        "normalized_full_cli_outputs": True,
        "audit_outputs_validated": True,
        "final_shared_context_projected": True,
        "limitations": "Reduced true-expression topology uses current template transition contracts; it does not execute every unrelated governance node.",
    }
    (args.artifacts / "comparison.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(report, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
