#!/usr/bin/env python3
"""Check the ordinary CLI and script contracts against each packaged apphost."""

import json
import os
from pathlib import Path
import subprocess
import sys


def check(app, version, implementation):
    app = Path(app).resolve(strict=True)
    branch = "development" if "-" in version else "main"
    hint = (f"Skills + Designer {version} | Missing or mismatched? Update full skill: "
            f"https://github.com/waynebaby/Techne-Loom/tree/{branch}/.agents/skills\n")

    def invoke(*args, suppression=None):
        env = os.environ.copy()
        env.pop("LOOM_NO_COMPAT_HINT", None)
        if suppression is not None:
            env["LOOM_NO_COMPAT_HINT"] = suppression
        return subprocess.run([app, *args], env=env, input="", text=True, encoding="utf-8",
                              capture_output=True, timeout=45)

    for args in [(), ("--help",), ("--version",), ("--guide",), ("--capabilities",),
                 ("agent", "--help"), ("skill", "--help"), ("ask", "--help"),
                 ("progress", "--help"), ("unknown",), ("--version", "--no-compat-hint")]:
        default = invoke(*args)
        assert default.stdout.startswith(hint), (app, args, default)
        assert default.stdout.count(hint) == 1 and hint.strip() not in default.stderr
        body = default.stdout[len(hint):]
        assert default.returncode == (2 if args and args[-1] in {"unknown", "--no-compat-hint"} else 0), default
        if args in [("--version",), ("--guide",), ("--capabilities",)]:
            assert json.loads(body)["version"] == version
            if args == ("--guide",):
                guide_path = Path(json.loads(body)["guide_path"])
                guide = guide_path.read_text(encoding="utf-8-sig")
                assert f"Version: {version}" in guide.splitlines(), (app, guide[:300])
                if implementation == "dotnet":
                    for page in guide_path.parent.glob("*-guide*.md"):
                        lines = page.read_text(encoding="utf-8-sig").splitlines()
                        assert f"Version: {version}" in lines, page
                        assert f"Build: published package {version}" in lines, page
                else:
                    contracts = guide_path.parent / "contracts"
                    index = (contracts / "index.md").read_text(encoding="utf-8-sig")
                    for link in ("../loom-guide.md", "workflow-builder.lua"):
                        assert f"]({link})" in index and (contracts / link).is_file(), link
            if args == ("--capabilities",):
                caps = json.loads(body)["capabilities"]
                assert "--no-compat-hint" in caps["options"]
                assert caps["requiresPython"] is False
                assert ("runtime resolve" in caps["root"]) == (implementation == "rust")
                if implementation == "rust":
                    assert "start" in caps["skill"]
            if args != ("--guide",):
                assert json.loads(body)["implementation"] == implementation
            for raw in [invoke("--no-compat-hint", *args), invoke(*args, suppression="1")]:
                assert (raw.returncode, raw.stdout, raw.stderr) == (0, body, default.stderr), raw
        if not args:
            assert "--no-compat-hint" in body and "LOOM_NO_COMPAT_HINT=1" in body
    assert invoke("--version", suppression="0").stdout.startswith(hint)
    for args in [("unknown",), ("--bad-command",), ("ask", "unknown"), ("progress", "unknown")]:
        shown = invoke(*args)
        quiet = invoke("--no-compat-hint", *args)
        assert shown.returncode == quiet.returncode == 2
        assert shown.stdout == hint and quiet.stdout == ""
        assert shown.stderr == quiet.stderr and "Unknown" in quiet.stderr
        assert "LOOM_NO_COMPAT_HINT" not in quiet.stderr
    for module in ["agent", "skill"]:
        for command in ["mcp", "--mcp"]:
            for extra in [(), ("invalid",)]:
                result = invoke(module, command, "stdio", *extra)
                assert result.stdout == "", result
    worker = invoke("--ask-user-worker")
    assert hint.strip() not in worker.stdout + worker.stderr
    print(f"{implementation} {version} compatibility hint, script output and protocol isolation passed")


if __name__ == "__main__":
    check(sys.argv[1], sys.argv[2], sys.argv[3])
