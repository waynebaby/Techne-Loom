from __future__ import annotations

import unittest

from subtitle_measurement import SOURCE_SRT, aggregate_operations, compact_bytes, render_fixed_translation
from subtitle_measurement import short_audit_model_view, staged_material_view, validate_srt_translation


class SubtitleMeasurementTests(unittest.TestCase):
    def test_lifecycle_summary_preserves_registered_comparison_contract(self):
        from compare_subtitle import lifecycle_summary
        probes = {name: {host: {} for host in ("dotnet", "rust")}
                  for name in ("wrong-boolean", "null-object", "missing-run-id", "runtime-owner")}
        for result in probes["null-object"].values():
            result["recovery_status"] = "succeeded"
        summary = lifecycle_summary(probes)
        self.assertEqual((summary["operations"], summary["transition_count"]), (9, 8))
        self.assertEqual(summary["rejections"], dict.fromkeys(probes, "equal"))
        self.assertEqual(summary["rejection_details"]["null-object"]["recovery"], "succeeded")

    def test_fixed_two_cue_srt_translation_preserves_timecodes_and_glossary(self) -> None:
        translated = render_fixed_translation(SOURCE_SRT)
        evidence = validate_srt_translation(SOURCE_SRT, translated)
        self.assertEqual(evidence["cue_count"], 2)
        self.assertTrue(evidence["timecodes_preserved"])
        self.assertIn("阿特拉斯", translated)

    def test_short_view_preserves_all_non_audit_evidence_and_reports_candidate_bytes(self) -> None:
        frames = [{"type": "boundary", "payload": {
            "audit_artifacts": {"workflow_id": "w", "action": "resume", "sequence": 3, "step_directory": "audit/3", "workflow_backup_file": "audit/3/workflow.json"},
            "gate_evaluation": {"passed": True}, "must_show_to_user_files": ["proof.json"]}}]
        view, reason = short_audit_model_view(frames)
        self.assertIsNone(reason)
        self.assertEqual(view[0]["payload"]["gate_evaluation"], {"passed": True})
        self.assertEqual(view[0]["payload"]["must_show_to_user_files"], ["proof.json"])
        self.assertEqual(view[0]["payload"]["audit_artifacts"]["step_directory"], "audit/3")
        self.assertLess(compact_bytes(view), compact_bytes(frames))
        self.assertEqual(frames[0]["payload"]["audit_artifacts"]["sequence"], 3)

    def test_short_view_falls_back_for_unknown_or_error_evidence(self) -> None:
        for frame in (
            {"type": "boundary", "payload": {"audit_artifacts": {"workflow_id": "w", "action": "a", "sequence": 1, "step_directory": "audit/1", "receipt": "x"}}},
            {"type": "error", "payload": {"message": "failed"}},
        ):
            view, reason = short_audit_model_view([frame])
            self.assertEqual(view, [frame])
            self.assertTrue(reason)

    def test_staged_material_selects_only_required_current_and_referenced_blocks(self) -> None:
        materials = {"entry": "boundary", "approval": "approval", "design": "later", "resume": "recovery", "role": "role"}
        selected, reason = staged_material_view(materials, boundary="entry", role_contract="role", approval="approval",
                                                 stage=["design"], references=["resume"])
        self.assertIsNone(reason)
        self.assertEqual(set(selected), {"entry", "role", "approval", "design", "resume"})
        fallback, reason = staged_material_view(materials, boundary="entry", role_contract="role", approval="approval",
                                                 stage=["design"], references=["missing"])
        self.assertEqual(fallback, materials)
        self.assertIn("missing", reason or "")

    def test_model_tokens_remain_unknown_without_model_boundary(self) -> None:
        row = {"category": "normal", "latency_ms": 2.0, "stdout_bytes": 10, "stderr_bytes": 0, "frame_count": 1}
        summary = aggregate_operations([row])
        self.assertIsNone(summary["normal"]["model_tokens"])
        self.assertEqual(summary["normal"]["operation_count"], 1)


if __name__ == "__main__":
    unittest.main()
