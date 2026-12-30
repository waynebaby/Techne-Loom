"""Exercise row identity, source ownership and executed-test evidence offline."""
import sys
import tempfile
import unittest
from pathlib import Path
from xml.etree import ElementTree

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from CheckRustTestParity import HEADER, validate


class ParityTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.managed = self.root / "tests/dotnet/Project/Suite.cs"
        self.native = self.root / "src/rust/script-engine/tests/real.rs"
        for path in [self.managed, self.native]:
            path.parent.mkdir(parents=True)
        self.managed.write_text("public void Check(bool option) {}")
        self.native.write_text("#[test]\nfn check_values() { assert!(true); }")
        self.matrix = self.root / "table.tsv"
        self.log = self.root / "run.log"
        self.log.write_text("test module::check_values ... ok\n")
        self.cases = ["Suite.Check(option: True)", "Suite.Check(option: False)"]
        self.mapping(self.cases)
        self.trx(self.cases)

    def mapping(self, cases, status="native", evidence="check_values"):
        self.matrix.write_text(HEADER + "\n" + "".join(
            f"{case}\tProject/Suite.cs\t{status}\t{evidence}\tVerify both boolean input values.\n"
            for case in cases))

    def trx(self, cases, outcome="Passed"):
        doc = ElementTree.Element("TestRun", xmlns="urn:test")
        for index, name in enumerate(cases):
            unit = ElementTree.SubElement(doc, "UnitTest", id=str(index))
            ElementTree.SubElement(unit, "TestMethod", codeBase="C:\\tests\\Project.dll")
            ElementTree.SubElement(doc, "UnitTestResult", testId=str(index), testName=name, outcome=outcome)
        ElementTree.ElementTree(doc).write(self.root / "test.trx")

    def check(self):
        return validate(self.matrix, root=self.root, trx=self.root, rust_log=self.log, baseline=2)

    def test_distinct_theory_rows_can_share_the_same_native_loop(self):
        self.assertEqual(self.check(), dict(cases=2, methods=1, rust_assertions=1, native=2))

    def test_missing_duplicate_new_or_failed_results_are_not_coverage(self):
        for cases in [[], self.cases[:1], self.cases * 2, self.cases + ["Suite.New"]]:
            self.trx(cases)
            with self.assertRaises(ValueError):
                self.check()
        for outcome in ["Failed", "NotExecuted", "Inconclusive"]:
            self.trx(self.cases, outcome)
            with self.assertRaises(ValueError):
                self.check()

    def test_gate_requires_a_real_unique_executed_test(self):
        for text in ["fn check_values() {}", self.native.read_text() * 2, "#[test]\nfn other(){}"]:
            self.native.write_text(text)
            with self.assertRaisesRegex(ValueError, "ambiguous"):
                self.check()
        self.native.write_text("#[test]\nfn check_values() {}")
        for log in ["", "test check_values ... ignored", "test check_values ... FAILED"]:
            self.log.write_text(log)
            with self.assertRaisesRegex(ValueError, "did not pass"):
                self.check()

    def test_duplicate_mappings_gaps_and_orphans_fail_closed(self):
        for status, evidence in [("partial", "check_values"), ("gap", "-"), ("native", "-")]:
            self.mapping(self.cases, status, evidence)
            with self.assertRaises(ValueError):
                self.check()
        self.mapping(self.cases * 2)
        with self.assertRaisesRegex(ValueError, "Duplicate"):
            self.check()
        self.mapping(self.cases)
        self.managed.write_text("public void Gone() {}")
        with self.assertRaisesRegex(ValueError, "Missing Check"):
            self.check()


if __name__ == "__main__":
    unittest.main()
