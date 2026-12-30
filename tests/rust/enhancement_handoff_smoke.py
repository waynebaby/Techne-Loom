#!/usr/bin/env python3
"""Exercise the seven-step SO shared-review-context handoff with the Rust apphost."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
TEMPLATE = ROOT / ".agents/skills/loom-skill-enhancement/assets/so-workflow/loom-skill-enhancement--so-template.lua.json"

# These are the six historical result shapes, reconstructed with harmless fixture
# values. No historical paths, package identities, hashes, or endpoint values are used.
HISTORICAL_HANDOFFS: tuple[tuple[str, dict[str, Any]], ...] = (
    ("transition.classify_governance", {"governance_state": "already_so_enhanced"}),
    ("transition.inspect_existing_skill_markdown", {"existing_skill_markdown_review": {}}),
    ("transition.inspect_existing_package_lock", {"existing_package_lock_review": {}}),
    ("transition.inspect_existing_workflow_assets", {
        "internal_document_evidence": {
            "checkedInAssetRoot": "fixture://target-skill",
            "target_skill_contract_evidence": {"parsed": True},
        },
    }),
    ("transition.reacquire_runtime", {
        "published_package_workflow_evidence": "fixture://published-evidence",
        "runtime_preflight_result": "ready",
        "resolved_runtime_version_ref": "fixture-runtime-version",
        "runtime_bundle_packages_ref": ["fixture-package-identity"],
        "unified_runtime_directory_ref": "fixture-runtime-root",
        "resolved_so_runtime": {"resolved_runtime_version": "fixture-runtime-version"},
    }),
    ("transition.capture_guide", {
        "resolved_guide_surface_ref": "fixture://guide-surface",
        "resolved_guide_surface": {},
    }),
)


def invoke(apphost: Path, *arguments: str, expect_success: bool = True) -> subprocess.CompletedProcess[str]:
    result = subprocess.run([str(apphost), *arguments], env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"}, capture_output=True, text=True, check=False, timeout=30)
    blocked = result.returncode == 3
    if ((result.returncode == 0 or blocked) != expect_success):
        raise AssertionError(
            f"unexpected exit {result.returncode} for {' '.join(arguments)}\n"
            f"stdout:\n{result.stdout}\nstderr:\n{result.stderr}"
        )
    return result


def response_json(result: subprocess.CompletedProcess[str]) -> dict[str, Any]:
    decoded: list[dict[str, Any]] = []
    for line in result.stdout.splitlines():
        candidate = line.strip()
        if candidate in ("<so_property>", "</so_property>", "<ao_property>", "</ao_property>"):
            continue
        for tag in ("<so_property>", "<ao_property>"):
            if candidate.startswith(tag):
                candidate = candidate[len(tag):].strip()
            if candidate.endswith(tag.replace("<", "</")):
                candidate = candidate[:-len(tag.replace("<", "</"))].strip()
        try:
            value = json.loads(candidate)
        except json.JSONDecodeError:
            continue
        if isinstance(value, dict):
            decoded.append(value)
    for value in reversed(decoded):
        payload = value.get("payload")
        if value.get("type") in {"boundary", "progress", "result", "error", "status"} and isinstance(payload, dict):
            return payload
        if value.get("type") is None:
            return value
    raise AssertionError(f"No JSON response payload was emitted: {result.stdout}")


def pending_transition(workflow: dict[str, Any]) -> tuple[str, str]:
    matches: list[tuple[str, str]] = []
    for group in workflow.get("activeWaitGroups", []):
        if group.get("completed") or group.get("timedOut"):
            continue
        for entry in group.get("entries", []):
            if not entry.get("completed"):
                tid = entry.get("transitionId") or group.get("transitionId")
                if isinstance(tid, str) and isinstance(entry.get("waitId"), str):
                    matches.append((tid, entry["waitId"]))
    if len(matches) != 1:
        raise AssertionError(f"Expected exactly one pending handoff, found {len(matches)}")
    return matches[0]


class EnhancementHandoffSmoke(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.apphost = APPHOST
        if not cls.apphost.is_file():
            raise FileNotFoundError("Rust Loom apphost was not found")
        version = json.loads(invoke(cls.apphost, "--version").stdout)
        if version.get("implementation") != "rust":
            raise AssertionError("This smoke test requires the native Rust Loom apphost")
        cls.version = version["version"]

    def test_six_sanitized_inputs_reach_shared_context_and_resume_safely(self) -> None:
        template = json.loads(TEMPLATE.read_text(encoding="utf-8"))
        transition = template["nodes"]["transition.build_shared_review_context"]
        parameters = transition["command"]["parameters"]
        self.assertEqual(template["runtimeBinding"], "rust-so")
        self.assertEqual(template["templateKind"], "so-governed-target-skill")
        self.assertEqual(template["taskType"], "skill_enhancement")
        self.assertEqual(template["workflowKind"], "so_self_bootstrap")
        self.assertEqual(template["ownerSkillSlug"], "loom-skill-enhancement")
        self.assertEqual(template["expressionBinding"]["language"], "lua")
        self.assertEqual(template["expressionBinding"]["languageVersion"], "5.4")
        self.assertEqual(transition["stepKind"], "waitResume")
        self.assertEqual(transition["command"]["name"], "workflow.buildSharedReviewContext")
        self.assertEqual(parameters["hostStepKind"], "memoryRead")
        self.assertEqual(parameters["contextKind"], "shared_enhancement_review_context")
        self.assertTrue(parameters["boundedContext"])
        self.assertEqual(parameters["maxContentCharacters"], 16000)
        self.assertEqual(parameters["resumeOutputKey"], "shared_review_context")

        with tempfile.TemporaryDirectory(prefix="loom-enhancement-handoff-") as temporary:
            root = Path(temporary)
            target_root = root / "sanitized-target"
            target_root.mkdir()
            (target_root / "assets/so-workflow").mkdir(parents=True)
            # The target has its own catalog. Loading it as the owner's must fail.
            (target_root / "assets/so-workflow/contract.lua.json").write_text("{}", encoding="utf-8")
            for relative in parameters["checkedInAssets"]:
                path = target_root / relative
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text("Sanitized shared-review fixture.\n", encoding="utf-8")

            workflow = json.loads(json.dumps(template))
            workflow["runtimeVersion"] = self.version
            workflow["caseId"] = "case.enhancement-handoff-smoke"
            workflow["runId"] = "run.enhancement-handoff-smoke"
            workflow["context"] = {
                "target_skill_path": str(target_root),
                "goal": "Exercise the shared review context handoff.",
                "requested_target_skill_changes": "Use sanitized fixture inputs.",
                "workflow_file": "fixture://workflow-copy",
            }
            workflow["contractBinding"]["assetRootPath"] = str(TEMPLATE.parents[2])
            workflow_file = root / "loom-skill-enhancement--run.json"
            workflow["context"]["workflow_file"] = str(workflow_file)
            workflow_file.write_text(json.dumps(workflow), encoding="utf-8")

            run_id = "handoff-run"
            run_payload = response_json(invoke(
                self.apphost, "skill", "run", "--workflow-file", str(workflow_file),
                "--operation-id", run_id,
            ))
            self.assertEqual(run_payload.get("status"), "blocked")
            self.assertEqual(run_payload.get("current_node_id"), "state.start")
            self.assertEqual(pending_transition(json.loads(workflow_file.read_text()))[0], HISTORICAL_HANDOFFS[0][0])

            projected: dict[str, Any] = {}
            operation_ids = [run_id]
            for index, (expected_transition, payload) in enumerate(HISTORICAL_HANDOFFS, start=1):
                if "internal_document_evidence" in payload:
                    payload = {"internal_document_evidence": {
                        **payload["internal_document_evidence"], "checkedInAssetRoot": str(target_root)}}
                current = json.loads(workflow_file.read_text(encoding="utf-8"))
                actual_transition, wait_id = pending_transition(current)
                self.assertEqual(actual_transition, expected_transition)
                operation_id = f"handoff-resume-{index}"
                result_file = root / f"result-{index}.json"
                result_file.write_text(json.dumps({
                    "transition_id": actual_transition,
                    "wait_id": wait_id,
                    "correlation_key": None,
                    "result_id": f"fixture-result-{index}",
                    "payload": payload,
                }), encoding="utf-8")
                result = invoke(
                    self.apphost, "skill", "resume", "--workflow-file", str(workflow_file),
                    "--result-file", str(result_file), "--operation-id", operation_id,
                )
                self.assertEqual(result.returncode, 3)
                operation_ids.append(operation_id)
                projected.update(payload)
                after = json.loads(workflow_file.read_text(encoding="utf-8"))
                for key, value in payload.items():
                    self.assertEqual(after["context"].get(key), value, f"projection lost {key}")

            state = json.loads(workflow_file.read_text(encoding="utf-8"))
            self.assertEqual(state["status"], "waitingExternal")
            self.assertEqual(state["currentNodeId"], "state.shared_review_context")
            transition_id, wait_id = pending_transition(state)
            self.assertEqual(transition_id, "transition.build_shared_review_context")
            self.assertEqual(state["nodes"][transition_id]["command"]["kind"], "tool")
            self.assertEqual(state["nodes"][transition_id]["command"]["name"], "workflow.buildSharedReviewContext")
            self.assertEqual(state["nodes"][transition_id]["command"]["parameters"]["hostStepKind"], "memoryRead")
            self.assertEqual(state["nodes"][transition_id]["stepKind"], "waitResume")
            self.assertEqual(state["nodes"][transition_id]["outputPath"], "shared_review_context")
            self.assertEqual(state["nodes"][transition_id]["command"]["parameters"]["resumeOutputKey"], "shared_review_context")
            self.assertEqual(state["runtimeBinding"], "rust-so")
            self.assertEqual(state["templateKind"], "so-governed-target-skill")
            self.assertEqual(state["taskType"], "skill_enhancement")
            self.assertEqual(state["workflowKind"], "target_skill_enhancement")
            self.assertEqual(state["ownerSkillSlug"], "loom-skill-enhancement")
            self.assertEqual(state["caseId"], "case.enhancement-handoff-smoke")
            self.assertEqual(state["runId"], "run.enhancement-handoff-smoke")
            self.assertEqual(set(projected), {key for _, result in HISTORICAL_HANDOFFS for key in result})
            self.assertIn("transition.enter_shared_review_context", [entry.get("transitionId") for entry in state["history"]])

            before_failures = workflow_file.read_bytes()
            for suffix, payload, bad_wait in (
                ("missing-output", {"unexpected": True}, wait_id),
                ("stale-wait", {"shared_review_context": {"context_kind": "shared_enhancement_review_context"}}, f"{wait_id}-stale"),
            ):
                failed_file = root / f"{suffix}.json"
                failed_file.write_text(json.dumps({
                    "transition_id": transition_id,
                    "wait_id": bad_wait,
                    "correlation_key": None,
                    "result_id": f"fixture-{suffix}",
                    "payload": payload,
                }), encoding="utf-8")
                failed = invoke(
                    self.apphost, "skill", "resume", "--workflow-file", str(workflow_file),
                    "--result-file", str(failed_file), "--operation-id", f"handoff-{suffix}",
                    expect_success=False,
                )
                self.assertEqual(response_json(failed).get("status"), "failed")
                self.assertEqual(workflow_file.read_bytes(), before_failures)

            shared_context = {
                "context_kind": "shared_enhancement_review_context",
                "bounded": True,
                "context_hash": "fixture-hash",
                "source_manifest": [],
                "checkedInAssets": [],
            }
            success_file = root / "shared-context-result.json"
            success_file.write_text(json.dumps({
                "transition_id": transition_id,
                "wait_id": wait_id,
                "correlation_key": None,
                "result_id": "fixture-shared-context-result",
                "payload": {"shared_review_context": shared_context},
            }), encoding="utf-8")
            success_id = "handoff-resume-shared-context"
            invoke(
                self.apphost, "skill", "resume", "--workflow-file", str(workflow_file),
                "--result-file", str(success_file), "--operation-id", success_id,
            )
            completed = json.loads(workflow_file.read_text(encoding="utf-8"))
            self.assertEqual(completed["context"]["shared_review_context"], shared_context)
            self.assertEqual(completed["status"], "waitingExternal")

            event_path = Path(str(workflow_file) + ".events.jsonl")
            events = [json.loads(line) for line in event_path.read_text(encoding="utf-8").splitlines()]
            event_ids = [event["operation_id"] for event in events]
            self.assertEqual(event_ids, operation_ids + [success_id])
            self.assertEqual(completed["executionEvents"], events)
            self.assertEqual(events[-2]["transition_id"], "transition.build_shared_review_context")
            self.assertEqual(events[-1]["operation_id"], success_id)


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("Usage: enhancement_handoff_smoke.py <loom-rust-apphost>")
    APPHOST = Path(sys.argv.pop()).resolve()
    unittest.main()
