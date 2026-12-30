"""Failure propagation and isolation for the offline CI driver."""
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import RunOfflineTests as runner


class OfflineTests(unittest.TestCase):
    def setUp(self):
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.root = Path(scratch.name)
        replace = patch.object(runner, "ROOT", self.root)
        replace.start()
        self.addCleanup(replace.stop)

    def test_isolated_directories_are_removed_even_after_failures(self):
        suite = self.root / "probe.py"
        suite.write_text("import tempfile, sys\nprint(tempfile.gettempdir())\nsys.exit(7)\n")
        first, second = runner.run(suite), runner.run(suite)
        self.assertNotEqual(first.stdout, second.stdout)
        for result in (first, second):
            self.assertEqual(result.returncode, 7)
            self.assertFalse(Path(result.stdout.strip()).exists())

    def test_missing_suite_group_blocks_the_gate(self):
        with self.assertRaisesRegex(SystemExit, "Missing offline suites"):
            runner.main()

    def test_one_failure_does_not_hide_later_suites(self):
        for name in ("plans/rust-runtime/validate-registry.py", "scripts/tests/a.test.py",
                     "scripts/tests/test_b.py", "plans/rust-runtime/test_c.py", "plans/loom-efficiency/test_d.py"):
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text("raise SystemExit(1)" if "a.test" in name else
                            f"from pathlib import Path\nPath({path.stem!r}).touch()")
        with patch("builtins.print"), self.assertRaisesRegex(SystemExit, "a.test.py"):
            runner.main()
        self.assertTrue((self.root / "test_d").exists())


if __name__ == "__main__":
    unittest.main()
