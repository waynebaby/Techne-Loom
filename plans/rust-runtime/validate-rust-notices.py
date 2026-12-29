#!/usr/bin/env python3
"""Check that the Rust third-party notice inventory matches Cargo.lock."""

from __future__ import annotations

import re
import sys
import tomllib
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
LOCK_FILE = ROOT / "src/rust/Cargo.lock"
NOTICE_FILE = ROOT / "src/rust/THIRD-PARTY-NOTICES.md"
ENTRY = re.compile(r"^\| `([^`]+)` ([^|]+) \|", re.MULTILINE)


def validate(lock_text: str, notice_text: str) -> list[str]:
    lock = tomllib.loads(lock_text)
    expected = {
        (package["name"], package["version"])
        for package in lock["package"]
        if package.get("source", "").startswith("registry+")
    }
    entries = [(name, version.strip()) for name, version in ENTRY.findall(notice_text)]
    actual = set(entries)
    problems: list[str] = []
    if len(entries) != len(actual):
        problems.append("third-party notice inventory contains duplicate package/version rows")
    missing = sorted(expected - actual)
    stale = sorted(actual - expected)
    if missing:
        problems.append("missing locked packages: " + ", ".join(f"{name} {version}" for name, version in missing))
    if stale:
        problems.append("stale notice rows: " + ", ".join(f"{name} {version}" for name, version in stale))
    if "Lua.org, PUC-Rio" not in notice_text or "Copyright © 1994–2017" not in notice_text:
        problems.append("PUC-Rio Lua attribution is missing")
    return problems


def main() -> int:
    problems = validate(LOCK_FILE.read_text(encoding="utf-8"), NOTICE_FILE.read_text(encoding="utf-8"))
    texts = NOTICE_FILE.with_name("THIRD-PARTY-LICENSES.txt").read_text(encoding="utf-8")
    listed = re.findall(r"^([a-z0-9_-]+) ([^\s]+)\nCargo.toml license: ", texts, re.MULTILINE)
    expected = ENTRY.findall(NOTICE_FILE.read_text(encoding="utf-8"))
    if sorted(listed) != sorted(expected):
        problems.append("License text sections must match the locked notice inventory exactly")
    if problems:
        print("Rust third-party notice validation failed:", file=sys.stderr)
        for problem in problems:
            print(f"- {problem}", file=sys.stderr)
        return 1
    lock = tomllib.loads(LOCK_FILE.read_text(encoding="utf-8"))
    package_count = sum(
        package.get("source", "").startswith("registry+")
        for package in lock["package"]
    )
    print(f"Rust third-party notices match all {package_count} locked registry packages and include PUC-Rio attribution.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
