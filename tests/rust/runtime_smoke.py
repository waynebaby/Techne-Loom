#!/usr/bin/env python3
"""Exercise Lua workflow scripts through the native Loom apphost."""

from __future__ import annotations

import json
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Any


def run(apphost: Path, *arguments: str, expect_success: bool = True) -> subprocess.CompletedProcess[str]:
    result = subprocess.run(
        [str(apphost), *arguments],
        check=False,
        capture_output=True,
        text=True,
    )
    if expect_success and result.returncode != 0:
        raise AssertionError(
            f"command failed ({result.returncode}): {apphost} {' '.join(arguments)}\n"
            f"stdout:\n{result.stdout}\nstderr:\n{result.stderr}"
        )
    if not expect_success and result.returncode == 0:
        raise AssertionError(f"command unexpectedly succeeded: {apphost} {' '.join(arguments)}")
    return result


def version_from_json(payload: Any) -> str:
    if isinstance(payload, dict):
        for key in ("version", "Version", "runtimeVersion", "runtime_version"):
            value = payload.get(key)
            if isinstance(value, str) and value:
                return value
        for value in payload.values():
            nested = version_from_json(value)
            if nested:
                return nested
    elif isinstance(payload, list):
        for value in payload:
            nested = version_from_json(value)
            if nested:
                return nested
    elif isinstance(payload, str) and payload:
        return payload
    return ""


def write_builder(path: Path, guard: str, passed: str, include_no_pass: bool = False) -> None:
    no_pass = "noPassTargetStateId = 'end'," if include_no_pass else ""
    path.write_text(
        f"""local function Build(input)
    return loom.object({{
        instanceId = 'workflow.lua-native-smoke',
        runtimeBinding = input.runtimeBinding,
        runtimeVersion = input.runtimeVersion,
        expressionBinding = loom.object({{
            language = 'lua', languageVersion = '5.4',
            contractId = 'loom.expression.lua', contractVersion = '1',
            requiredExpressionCapabilities = loom.array({{}}),
            compileFeedbackContract = 'detailedCompileFeedbackV1'
        }}),
        startNodeId = 'start', currentNodeId = 'start', endNodeId = 'end',
        status = 'readyToStart', context = loom.object({{}}),
        history = loom.array({{}}), activeWaitGroups = loom.array({{}}),
        nodes = loom.object({{
            start = loom.object({{
                ['$kind'] = 'state', id = 'start', name = 'Start',
                description = 'Lua native runtime smoke start', workflowPhase = 'phase.01',
                groups = loom.array({{
                    loom.object({{
                        id = 'group', strategy = 'firstPass',
                        transitionIds = loom.array({{'go'}}), {no_pass}
                    }})
                }})
            }}),
            go = loom.object({{
                ['$kind'] = 'command', id = 'go', name = 'Wait for result',
                description = 'Lua native runtime smoke wait', workflowPhase = 'phase.01',
                stepKind = 'waitResume', command = loom.object({{kind = 'external', name = 'smoke'}}),
                guardExpression = loom.object({{kind = 'predicate', source = '{guard}', resultType = 'bool'}}),
                passExpression = loom.object({{kind = 'predicate', source = '{passed}', resultType = 'bool'}}),
                targetNodeId = 'end', outputPath = 'answer'
            }}),
            ['end'] = loom.object({{
                ['$kind'] = 'state', id = 'end', name = 'End',
                description = 'Lua native runtime smoke end', workflowPhase = 'phase.02',
                groups = loom.array({{}})
            }})
        }})
    }})
end
""",
        encoding="utf-8",
    )


def build_workflow(
    apphost: Path,
    module: str,
    root: Path,
    version: str,
    guard: str,
    passed: str,
    include_no_pass: bool = False,
    expect_success: bool = True,
) -> Path:
    script = root / f"{module}-{guard.replace(' ', '-')}-{passed.replace(' ', '-')}.lua"
    input_file = root / f"{module}-input.json"
    workflow_file = root / f"{module}-{script.stem}.json"
    write_builder(script, guard, passed, include_no_pass)
    input_file.write_text(
        json.dumps({
            "runtimeBinding": "rust-ao" if module == "agent" else "rust-so",
            "runtimeVersion": version,
            "scriptBinding": {"language": "lua", "languageVersion": "5.4"},
        }),
        encoding="utf-8",
    )
    run(
        apphost,
        module,
        "--workflow-script", "--mode", "build",
        "--script-file", str(script),
        "--input-file", str(input_file),
        "--output-file", str(workflow_file),
        expect_success=expect_success,
    )
    return workflow_file


def workflow_status(path: Path) -> dict[str, Any]:
    return json.loads(path.read_text(encoding="utf-8"))


def main() -> int:
    if len(sys.argv) != 2:
        raise SystemExit("usage: runtime_smoke.py <loom-apphost>")
    apphost = Path(sys.argv[1]).resolve()
    if not apphost.is_file():
        raise SystemExit(f"apphost not found: {apphost}")

    version_result = run(apphost, "--version")
    version_payload = json.loads(version_result.stdout)
    version = version_from_json(version_payload)
    if not version:
        raise AssertionError(f"--version JSON did not contain a version: {version_payload!r}")

    with tempfile.TemporaryDirectory(prefix="loom-rust-runtime-smoke-") as temporary:
        root = Path(temporary)

        # Both independent module routes must execute a Lua builder script.
        agent_workflow = build_workflow(apphost, "agent", root, version, "return true", "return true")
        skill_workflow = build_workflow(apphost, "skill", root, version, "return true", "return true")
        run(apphost, "agent", "compile", "--workflow-file", str(agent_workflow))
        run(apphost, "skill", "compile", "--workflow-file", str(skill_workflow))

        # A false guard makes the transition ineligible; rebuilding with a true guard
        # then exercises the wait/resume lifecycle on the same native Lua route.
        false_guard = build_workflow(apphost, "skill", root, version, "return false", "return true")
        run(apphost, "skill", "compile", "--workflow-file", str(false_guard))
        run(apphost, "skill", "run", "--workflow-file", str(false_guard), expect_success=False)
        if workflow_status(false_guard).get("status") != "readyToStart":
            raise AssertionError("false guard unexpectedly advanced the workflow")
        run(apphost, "skill", "run", "--workflow-file", str(skill_workflow))
        blocked = workflow_status(skill_workflow)
        active_groups = blocked.get("activeWaitGroups") or blocked.get("active_wait_groups") or []
        wait_id = active_groups[0]["entries"][0].get("waitId", active_groups[0]["entries"][0].get("wait_id"))
        if not wait_id:
            raise AssertionError(f"run did not persist a wait id: {blocked!r}")

        result_file = root / "resume-result.json"
        resume_payload = {"transition_id": "go", "wait_id": wait_id, "payload": {"ok": True}}
        stale_payload = {**resume_payload, "wait_id": "stale-wait-id"}
        stale_file = root / "stale-result.json"
        stale_file.write_text(json.dumps(stale_payload), encoding="utf-8")
        before_stale = skill_workflow.read_bytes()
        run(apphost, "skill", "resume", "--workflow-file", str(skill_workflow), "--result-file", str(stale_file), expect_success=False)
        if skill_workflow.read_bytes() != before_stale:
            raise AssertionError("stale resume changed the workflow file")

        result_file.write_text(json.dumps(resume_payload), encoding="utf-8")
        run(apphost, "skill", "resume", "--workflow-file", str(skill_workflow), "--result-file", str(result_file))
        succeeded = skill_workflow.read_bytes()
        run(apphost, "skill", "resume", "--workflow-file", str(skill_workflow), "--result-file", str(result_file), expect_success=False)
        if skill_workflow.read_bytes() != succeeded:
            raise AssertionError("duplicate resume changed the workflow file")
        run(apphost, "skill", "status", "--workflow-file", str(skill_workflow))
        if workflow_status(skill_workflow).get("status") != "succeeded":
            raise AssertionError("workflow did not finish in Succeeded status")

        # A false pass result follows the group's no-pass route. A firstPass group
        # without that route must fail compilation.
        false_pass = build_workflow(apphost, "skill", root, version, "return true", "return false")
        run(apphost, "skill", "compile", "--workflow-file", str(false_pass))
        run(apphost, "skill", "run", "--workflow-file", str(false_pass))
        false_pass_state = workflow_status(false_pass)
        false_wait_id = false_pass_state["activeWaitGroups"][0]["entries"][0]["waitId"]
        false_result = root / "false-pass-result.json"
        false_result.write_text(
            json.dumps({"transition_id": "go", "wait_id": false_wait_id, "payload": {"ok": True}}),
            encoding="utf-8",
        )
        run(apphost, "skill", "resume", "--workflow-file", str(false_pass), "--result-file", str(false_result))
        if workflow_status(false_pass).get("status") != "failed":
            raise AssertionError("false pass expression did not fail the workflow")
        build_workflow(
            apphost, "skill", root, version, "return true", "return false",
            include_no_pass=True, expect_success=False,
        )

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
