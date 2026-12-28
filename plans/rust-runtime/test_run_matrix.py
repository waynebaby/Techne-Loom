"""Focused tests for the matrix runner's per-pin TRX acceptance gate."""

from __future__ import annotations

import unittest

from run_matrix import verify_pinned_test_results


class PinnedTrxResultsTests(unittest.TestCase):
    def test_global_namespace_theory_name(self) -> None:
        results = [{"test_name": 'UnifiedLoomCliTests.Help(module: "skill")', "outcome": "Passed"}]
        verify_pinned_test_results(["UnifiedLoomCliTests.Help"], results)
        with self.assertRaises(ValueError):
            verify_pinned_test_results(["UnifiedLoomCliTests.Hel"], results)

    def test_rejects_pinned_method_missing_from_trx(self) -> None:
        results = [{
            "test_name": "Example.Tests.WorkflowTests.RunAndResume",
            "outcome": "Passed",
        }]
        with self.assertRaisesRegex(ValueError, "did not appear in TRX:.*ExpectedMethod"):
            verify_pinned_test_results(
                ["ExpectedTests.ExpectedMethod"],
                results,
            )

    def test_rejects_skipped_pinned_method_even_when_another_passed(self) -> None:
        results = [
            {
                "test_name": "Example.Tests.WorkflowTests.RunAndResume",
                "outcome": "Passed",
            },
            {
                "test_name": "Example.Tests.WorkflowTests.ResumeAfterRestart",
                "outcome": "NotExecuted",
            },
        ]
        with self.assertRaisesRegex(ValueError, "non-passed TRX results:.*ResumeAfterRestart"):
            verify_pinned_test_results(
                [
                    "WorkflowTests.RunAndResume",
                    "WorkflowTests.ResumeAfterRestart",
                ],
                results,
            )

    def test_accepts_class_pin_only_when_class_has_passed_results(self) -> None:
        results = [{
            "test_name": "Example.Tests.WorkflowFileExecutionServiceTests.RunAsync_Executes",
            "outcome": "Passed",
        }]
        self.assertEqual(
            [{
                "pinned": "WorkflowFileExecutionServiceTests",
                "matched_count": 1,
                "passed_count": 1,
            }],
            verify_pinned_test_results(["WorkflowFileExecutionServiceTests"], results),
        )


if __name__ == "__main__":
    unittest.main()
