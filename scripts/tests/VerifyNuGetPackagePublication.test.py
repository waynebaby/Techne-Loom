#!/usr/bin/env python3
"""Check stable-default and Rust candidate NuGet publication closures."""

from __future__ import annotations

import importlib.util
from pathlib import Path
import unittest


MODULE_PATH = Path(__file__).parents[1] / "VerifyNuGetPackagePublication.py"
SPEC = importlib.util.spec_from_file_location("verify_nuget_package_publication", MODULE_PATH)
assert SPEC is not None and SPEC.loader is not None
MODULE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(MODULE)


class VerifyNuGetPackagePublicationTests(unittest.TestCase):
    def test_default_publication_closure_remains_nine_dotnet_packages(self) -> None:
        package_ids = MODULE.expected_package_ids()
        self.assertEqual(9, len(package_ids))
        self.assertIn("Techne.Loom.Runtime.linux-x64", package_ids)
        self.assertIn("Techne.Loom.Abstractions", package_ids)
        self.assertFalse(any(package_id.startswith("Techne.Loom.Runtime.Rust.") for package_id in package_ids))

    def test_opt_in_candidate_closure_has_all_seventeen_packages(self) -> None:
        package_ids = MODULE.expected_package_ids(include_rust_candidate=True)
        self.assertEqual(17, len(package_ids))
        self.assertEqual(8, len([package_id for package_id in package_ids if package_id.startswith("Techne.Loom.Runtime.Rust.")]))
        self.assertIn("Techne.Loom.Runtime.Rust.linux-musl-arm64", package_ids)


if __name__ == "__main__":
    unittest.main()
