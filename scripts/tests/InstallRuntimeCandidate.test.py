import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from InstallRuntimeCandidate import install, packages


class CandidateCacheTests(unittest.TestCase):
    def test_version_switch_rollback_and_corruption(self):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            binary = root / "loom"
            feed, cache = root / "feed", root / "cache"
            args = (feed, cache, "rust", "linux-x64")
            def prepare(version):
                binary.write_text(version)
                path = packages.pack("linux-x64", version, binary, feed)
                return version, packages.sidecar_path(path).read_text()
            first, second = prepare("0.1.0-beta"), prepare("0.2.0-beta")
            first_host = install(*args, *first)
            second_host = install(*args, *second)
            self.assertNotEqual(first_host, second_host)
            self.assertEqual(install(*args, *first).read_text(), first[0])
            self.assertEqual(second_host.read_text(), second[0])
            with self.assertRaisesRegex(ValueError, "SHA-512"):
                install(*args, first[0], second[1])
            first_host.write_text("changed")
            with self.assertRaisesRegex(ValueError, "modified"):
                install(*args, *first)
            self.assertEqual(install(*args, *second).read_text(), second[0])


if __name__ == "__main__":
    unittest.main()
