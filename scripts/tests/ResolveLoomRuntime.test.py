import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch
from urllib.error import HTTPError

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import ResolveLoomRuntime as runtime

VERSION = "0.5.14-beta"
ID = "Techne.Loom.Runtime.Rust.linux-x64"


class ConsumerTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)

    def test_selection_and_pins(self):
        self.assertEqual(runtime.choices(VERSION, "auto", None, None), ["rust", "dotnet"])
        self.assertEqual(runtime.choices("0.5.14", "auto", None, None), ["dotnet"])
        path = self.root / "workflow.json"
        for owner in ("rust", "dotnet"):
            path.write_text(json.dumps({"runtimeBinding": owner + "-so", "runtimeVersion": VERSION}))
            self.assertEqual(runtime.choices(VERSION, "auto", path, "skill"), [owner])
            for version, kind, module in [("0.5.13-beta", "auto", None), (VERSION, "auto", "agent"),
                                          (VERSION, "rust" if owner == "dotnet" else "dotnet", None)]:
                with self.assertRaises(ValueError):
                    runtime.choices(version, kind, path, module)
        path.write_text("{}")
        self.assertEqual(runtime.choices(VERSION, "auto", path, None), ["dotnet"])

    @patch.object(runtime, "fetch")
    def test_only_missing_registration_allows_fallback(self, fetch):
        missing = HTTPError("url", 404, "missing", {}, None)
        fetch.side_effect = missing
        self.assertIsNone(runtime.nuget(ID, VERSION))
        fetch.side_effect = HTTPError("url", 403, "denied", {}, None)
        with self.assertRaises(HTTPError):
            runtime.nuget(ID, VERSION)
        leaf = json.dumps({"catalogEntry": runtime.NUGET + "/catalog0/item.json"})
        fetch.side_effect = [leaf, missing]
        with self.assertRaises(HTTPError):
            runtime.nuget(ID, VERSION)

    @patch.object(runtime, "fetch")
    def test_exact_nuget_sha_and_offline_cache(self, fetch):
        pin = runtime.packages.sha512_sidecar(b"package")
        fetch.side_effect = [json.dumps({"catalogEntry": runtime.NUGET + "/catalog0/item.json"}),
                             json.dumps({"id": ID, "version": VERSION, "packageHashAlgorithm": "SHA512",
                                         "packageHash": pin}), b"package"]
        result = runtime.acquire(None, self.root, ID, VERSION, False)
        self.assertEqual(result[1], pin)
        self.assertEqual(runtime.acquire(None, self.root, ID, VERSION, True), result)
        self.assertEqual(fetch.call_count, 3)
        self.assertIn(f"https://api.nuget.org/v3-flatcontainer/{ID.lower()}/{VERSION}/", fetch.call_args.args[0])
        self.assertIsNone(runtime.acquire(None, self.root, ID, "0.5.13-beta", True))

    @patch.object(runtime, "acquire", return_value=None)
    def test_offline_miss_cannot_establish_absence(self, acquire):
        with self.assertRaisesRegex(FileNotFoundError, "offline cache miss"):
            runtime.resolve(VERSION, runtime.host_rid(), self.root, offline=True)
        self.assertEqual(acquire.call_count, 1)

    def test_bad_package_cannot_trigger_fallback(self):
        rid = runtime.host_rid()
        path = runtime.packages.package_path(self.root, "Techne.Loom.Runtime.Rust." + rid, VERSION)
        path.write_bytes(b"tampered")
        runtime.packages.sidecar_path(path).write_text("wrong")
        with self.assertRaisesRegex(ValueError, "SHA-512"):
            runtime.resolve(VERSION, rid, self.root / "cache", self.root)
        self.assertIsNone(runtime.acquire(None, self.root / "cache/packages", ID, VERSION, True))


if __name__ == "__main__":
    unittest.main()
