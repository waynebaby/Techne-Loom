"""Check the actual beta DAG without invoking any provider, credential or upload action."""
import re
import unittest
from pathlib import Path

WORKFLOWS = Path(__file__).resolve().parents[2] / ".github/workflows"
BETA = (WORKFLOWS / "publish-development.yml").read_text()
RUST = (WORKFLOWS / "rust-runtime-ci.yml").read_text()


def job(text, name):
    body = text.split(f"\n  {name}:\n", 1)[1]
    return re.split(r"\n  [a-z0-9-]+:\n", body, maxsplit=1)[0]


class BetaWorkflowTests(unittest.TestCase):
    def test_dependency_failure_prevents_login(self):
        body = job(BETA, "publish")
        headers, steps = body.split("    steps:\n", 1)
        # A normal Actions job with no explicit conditional requires success of all needs.
        self.assertNotRegex(headers, r"(?m)^    if:")
        needs = re.search(r"(?m)^    needs: \[(.+)\]$", headers).group(1).split(", ")
        expected = {"version", "managed-tests", "rust-candidate", "runtime-packages", "abstractions-package"}
        self.assertEqual(set(needs), expected)
        for failed in expected:
            with self.subTest(failed=failed):
                results = {name: name != failed for name in expected}
                self.assertFalse(all(results[n] for n in needs))
        self.assertEqual(BETA.count("uses: NuGet/login@"), 1)
        self.assertLess(steps.index("scripts/PublicationGate.py"), steps.index("uses: NuGet/login@"))
        self.assertEqual(steps.count("if: steps.preflight.outputs.required == 'true'"), 2)
        self.assertIn("contents: read", job(BETA, "managed-tests"))
        self.assertNotIn("id-token:", BETA.split("\n  publish:\n")[0])
        self.assertIn("needs: version", job(BETA, "managed-tests"))
        self.assertIn("dotnet test Techne.Loom.sln", job(BETA, "managed-tests"))

    def test_candidate_origin_and_promotion_order(self):
        self.assertNotIn("dotnet pack ", BETA)
        self.assertIn("candidate-pair-${{ matrix.rid }}", job(BETA, "runtime-packages"))
        self.assertIn("candidate-pair-linux-x64", job(BETA, "abstractions-package"))
        self.assertIn("scripts/PublicationResume.py prepare", job(RUST, "closure"))
        publish = job(BETA, "publish")
        ordering = ["name: package-evidence", "--previous artifacts/previous", "NuGet/login@",
                    ">> artifacts/publication/attempted.txt", "dotnet nuget push",
                    "done < artifacts/publication/preflight/missing.txt", "--require-complete",
                    "gh release create", "gh release download", 'cmp "$original"', "Refresh README"]
        indices = [publish.index(part) for part in ordering]
        self.assertEqual(indices, sorted(indices))
        self.assertEqual(publish.count("dotnet nuget push"), 1)
        self.assertNotIn("--skip-duplicate", publish)
        self.assertIn("beta-attempt-${{ github.run_attempt }}", publish)


if __name__ == "__main__":
    unittest.main()
