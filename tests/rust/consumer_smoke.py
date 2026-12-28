"""Run the documented resolver against the exact packages built on this runner."""
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]


class ConsumerDirectory(tempfile.TemporaryDirectory):
    def cleanup(self):
        # Windows can briefly retain a sharing lock after the apphost exits.
        # Repeat only cleanup, leaving the test and permanent failures intact.
        for delay in (0.05, 0.1, 0.2, 0.4, 0.8, 1.6):
            try:
                return super().cleanup()
            except PermissionError as error:
                if getattr(error, "winerror", None) != 32:
                    raise
                time.sleep(delay)
        super().cleanup()


def main(feed, version):
    with ConsumerDirectory() as directory:
        root = Path(directory)
        command = [sys.executable, ROOT / "scripts/ResolveLoomRuntime.py", "--version", version,
                   "--cache", root / "cache", "--offline"]

        def select(source, *options):
            return subprocess.check_output([*command, "--feed", source, *options], text=True, timeout=90).strip()

        app = Path(select(feed))
        assert app.is_absolute() and "rust" in app.parts
        assert json.loads(subprocess.check_output([app, "--version"]))["version"] == version
        for module, product in (("agent", "ao"), ("skill", "so")):
            config = json.loads(select(feed, "--mcp", module))
            server = config["mcpServers"][f"loom-{product}-{version}"]
            assert server == {"command": str(app), "args": [module, "mcp", "stdio"]}
        for skill in ("loom-plan-execution", "loom-skill-enhancement"):
            workflow = root / f"{skill}.json"
            start = [sys.executable, ROOT / "scripts/StartLoomSkill.py", skill, workflow, "--version", version,
                     "--cache", root / "cache", "--feed", feed, "--offline"]
            assert json.loads(subprocess.check_output(start, timeout=90))["status"] == "waitingExternal"
            assert Path(select(feed, "--workflow-file", workflow)) == app
            assert json.loads(workflow.read_text(encoding="utf-8"))["runtimeBinding"] == "rust-so"
            if skill == "loom-plan-execution":
                # Check mapped preflight evidence survives across waits and the Lua scope
                # predicate rejects whitespace. Use separate runs for pass and failure.
                for index, scope in enumerate(("   ", "Review the plan")):
                    if index:
                        workflow = root / "valid-scope.json"
                        start[3] = workflow
                        subprocess.check_output(start, timeout=90)
                    for transition, payload in [
                        ("reacquire_runtime", {"resolved_so_runtime": {}, "runtime_preflight_result": "ready",
                            "runtime_package_identity_ref": ["package"], "runtime_extraction_directory_ref": "app",
                            "resolved_runtime_version_ref": version, "unmapped": "ignore"}),
                        ("capture_guide", {"resolved_guide_surface": {}, "resolved_guide_surface_ref": "guide"}),
                        ("collect_governance_scope", {"governanceScope": scope}),
                    ]:
                        state = json.loads(workflow.read_text(encoding="utf-8"))
                        assert "unmapped" not in state["context"]
                        pending = state["activeWaitGroups"][0]["entries"][0]
                        assert pending["transitionId"] == "transition." + transition
                        result = root / "result.json"
                        result.write_text(json.dumps({"transition_id": pending["transitionId"],
                            "wait_id": pending["waitId"], "payload": payload}), encoding="utf-8")
                        subprocess.run([app, "skill", "resume", "--workflow-file", workflow,
                                        "--result-file", result], check=True, timeout=30)
                    state = json.loads(workflow.read_text(encoding="utf-8"))
                    if index:
                        assert state["status"] == "waitingExternal" and state["currentNodeId"] == "state.review"
                    else:
                        assert "governanceScope" not in state["context"]
                        assert state["currentNodeId"] != "state.review"
        for test in ("skill_template_smoke.py", "mcp_smoke.py"):
            subprocess.run([sys.executable, Path(__file__).with_name(test), app], check=True, timeout=120)

        legacy = root / "legacy"
        legacy.mkdir()
        for path in feed.glob("Techne.Loom.Runtime.*.nupkg*"):
            if ".Rust." not in path.name:
                shutil.copyfile(path, legacy / path.name)
        managed = Path(select(legacy))
        assert "dotnet" in managed.parts
        legacy.rename(root / "disconnected")
        assert Path(select(legacy, "--implementation", "dotnet")) == managed


if __name__ == "__main__":
    main(Path(sys.argv[1]), sys.argv[2])
