#!/usr/bin/env python3
"""Resume the shared context, parallel reviews and strategy gate on the packaged Rust host."""
from __future__ import annotations

import hashlib
import json
import sys
import tempfile
import unittest
from pathlib import Path

from enhancement_handoff_smoke import HISTORICAL_HANDOFFS, TEMPLATE, invoke, pending_transition, response_json

REVIEWS = {
    "transition.compare_skill_markdown_against_latest_guide": "reenhancement_skill_markdown_gap_review",
    "transition.compare_package_lock_against_latest_guide": "reenhancement_package_lock_gap_review",
    "transition.compare_workflow_governance_against_latest_guide": "reenhancement_workflow_gap_review",
}


class StrategyResumeSmoke(unittest.TestCase):
    def test_fanout_rejects_overlapping_binding_targets(self) -> None:
        guide = json.loads(invoke(APPHOST, "--guide").stdout)
        template = json.loads(TEMPLATE.read_bytes())
        template["runtimeVersion"] = guide["version"]
        template["contractBinding"]["assetRootPath"] = str(TEMPLATE.parents[2])
        first, second, _ = REVIEWS
        parameters = template["nodes"][first]["command"]["parameters"]
        for destination in (REVIEWS[first] + ".child", REVIEWS[second]):
            with self.subTest(path=destination), tempfile.TemporaryDirectory() as tmp:
                parameters["outputBindings"] = {destination: "$result"}
                workflow = Path(tmp) / "loom-skill-enhancement--conflict.json"
                workflow.write_text(json.dumps(template), encoding="utf-8")
                result = invoke(APPHOST, "skill", "compile", "--workflow-file", str(workflow),
                                expect_success=False)
                diagnostic = response_json(result)["compile_feedback"]["diagnostics"][0]
                self.assertEqual(diagnostic["rule_id"], "SO1000")
                self.assertIn(first, diagnostic["message"])
                self.assertIn(destination, diagnostic["message"])

    def test_nonempty_manifest_then_same_step_bindings(self) -> None:
        guide = json.loads(invoke(APPHOST, "--guide").stdout)
        self.assertEqual(guide["implementation"], "rust")
        skill = TEMPLATE.parents[2]
        template = json.loads(TEMPLATE.read_bytes())
        template["runtimeVersion"] = guide["version"]
        template["contractBinding"]["assetRootPath"] = str(skill)
        template["context"].update(target_skill_path=str(skill), goal="Validate projections.",
                                   requested_target_skill_changes="Review the candidate.")
        assets = template["nodes"]["transition.build_shared_review_context"]["command"]["parameters"]["checkedInAssets"]
        # Resolve the self-review inventory from this target, beyond the common entry points.
        paths = [*assets, str(TEMPLATE.relative_to(skill)), template["contractBinding"]["path"]]
        paths.extend(p.relative_to(skill).as_posix() for p in sorted((skill / "assets/agents").glob("*.md")))
        manifest = [{"path": path, "sha256": hashlib.sha256((skill / path).read_bytes()).hexdigest()}
                    for path in paths[:15]]
        self.assertEqual(len({record["path"] for record in manifest}), 15)

        with tempfile.TemporaryDirectory(prefix="loom-review-") as tmp:
            workflow = Path(tmp) / "loom-skill-enhancement--strategy.json"
            workflow.write_text(json.dumps(template), encoding="utf-8")

            def state():
                return json.loads(workflow.read_bytes())

            def resume(tid, wait, payload, operation, valid=True):
                envelope = {"transition_id": tid, "wait_id": wait, "payload": payload}
                result = Path(tmp) / (operation + ".json")
                result.write_text(json.dumps(envelope), encoding="utf-8")
                return invoke(APPHOST, "skill", "resume", "--workflow-file", str(workflow),
                              "--result-file", str(result), "--operation-id", operation,
                              expect_success=valid)

            def advance(expected, payload):
                tid, wait = pending_transition(state())
                self.assertEqual(tid, expected)
                resume(tid, wait, payload, tid)

            invoke(APPHOST, "skill", "compile", "--workflow-file", str(workflow))
            invoke(APPHOST, "skill", "run", "--workflow-file", str(workflow), "--operation-id", "start")
            for tid, payload in HISTORICAL_HANDOFFS:
                if "internal_document_evidence" in payload:
                    payload = {"internal_document_evidence": {
                        **payload["internal_document_evidence"], "checkedInAssetRoot": str(skill)}}
                advance(tid, payload)

            shared = {"bounded": True, "source_manifest": manifest}
            advance("transition.build_shared_review_context", {"shared_review_context": shared})
            current = state()
            self.assertEqual(current["context"]["shared_review_context"], shared)
            entries = current["activeWaitGroups"][0]["entries"]
            self.assertCountEqual([entry["transitionId"] for entry in entries], REVIEWS)
            aggregate = {}
            for entry in reversed(entries):
                tid = entry["transitionId"]
                self.assertTrue(set(REVIEWS.values()).isdisjoint(state()["context"]))
                aggregate[REVIEWS[tid]] = tid + " checked"
                resume(tid, entry["waitId"], {"summary": aggregate[REVIEWS[tid]]}, tid)
            self.assertEqual({path: state()["context"][path] for path in aggregate}, aggregate)
            advance("transition.aggregate_reenhancement_findings", {"result": aggregate})

            tid, wait = pending_transition(state())
            self.assertEqual(tid, "transition.judge_reenhancement_template_strategy")
            before = workflow.read_bytes()
            for operation, invalid, code in [
                ("wrong-type", {"strategy": 42}, "CONTEXT_TYPE_MISMATCH"),
                ("missing-source", {"summary": "missing strategy"}, "MISSING_REQUIRED_INPUT"),
            ]:
                rejected = resume(tid, wait, {"result": invalid}, operation, valid=False)
                self.assertEqual(response_json(rejected)["diagnostic"]["code"], code)
                self.assertEqual(workflow.read_bytes(), before)

            review = {"strategy": "structural_refactor", "summary": "Retain both workflow templates."}
            accepted = resume(tid, wait, {"result": review}, "recover")
            after = workflow.read_bytes()
            saved = json.loads(after)
            self.assertEqual(saved["currentNodeId"], "state.plan")
            context = saved["context"]
            self.assertEqual(context["reenhancement_template_strategy_review"], review)
            self.assertEqual(context["reenhancement_template_change_strategy"], review["strategy"])
            self.assertEqual(context["reenhancement_template_change_evidence"], review)
            replay = resume(tid, wait, {"result": review}, "recover")
            self.assertEqual(replay.stdout, accepted.stdout)
            self.assertEqual(workflow.read_bytes(), after)


if __name__ == "__main__":
    APPHOST = Path(sys.argv.pop()).resolve()
    unittest.main()
