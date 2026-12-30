#!/usr/bin/env python3
"""Exercise Lua workflow scripts through the native Loom apphost."""

from __future__ import annotations

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Any


def run(apphost: Path, *arguments: str, expect_success: bool = True) -> subprocess.CompletedProcess[str]:
    result = subprocess.run(
        [str(apphost), *arguments],
        env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"},
        check=False,
        timeout=30,
        capture_output=True,
        text=True,
    )
    blocked = result.returncode == 3
    if blocked:
        payload = response_json(result)
        if payload.get("status") != "blocked":
            raise AssertionError(f"exit 3 lacked a blocked workflow payload: {result.stdout}")
    if expect_success and result.returncode not in (0, 3):
        raise AssertionError(
            f"command failed ({result.returncode}): {apphost} {' '.join(arguments)}\n"
            f"stdout:\n{result.stdout}\nstderr:\n{result.stderr}"
        )
    if not expect_success and result.returncode in (0, 3):
        raise AssertionError(f"command unexpectedly succeeded: {apphost} {' '.join(arguments)}")
    return result


def response_json(result: subprocess.CompletedProcess[str]) -> dict[str, Any]:
    """Decode a plain JSON response or a tagged Loom property frame."""
    decoded: list[dict[str, Any]] = []
    for line in result.stdout.splitlines():
        candidate = line.strip()
        if candidate in ("<so_property>", "</so_property>", "<ao_property>", "</ao_property>"):
            continue
        if candidate.startswith("<so_property>"):
            candidate = candidate[len("<so_property>"):].strip()
        if candidate.endswith("</so_property>"):
            candidate = candidate[:-len("</so_property>")].strip()
        if candidate.startswith("<ao_property>"):
            candidate = candidate[len("<ao_property>"):].strip()
        if candidate.endswith("</ao_property>"):
            candidate = candidate[:-len("</ao_property>")].strip()
        try:
            item = json.loads(candidate)
        except json.JSONDecodeError:
            continue
        if isinstance(item, dict):
            decoded.append(item)
    supported = {"boundary", "status", "progress", "result", "error"}
    property_payload = next((item.get("payload") for item in reversed(decoded)
                             if item.get("type") in supported and isinstance(item.get("payload"), dict)), None)
    if isinstance(property_payload, dict):
        for item in decoded:
            if item.get("type") == "ask_user":
                endpoints = item.get("payload", {}).get("endpoints", [])
                if isinstance(endpoints, dict):
                    endpoints = [endpoints]
                if endpoints:
                    property_payload["ask"] = endpoints[0]
            if item.get("type") == "ask_user_endpoints":
                endpoints = item.get("payload", {}).get("endpoints", [])
                if isinstance(endpoints, dict):
                    endpoints = [endpoints]
                if endpoints:
                    property_payload["ask"] = endpoints[0]
        return property_payload
    for item in reversed(decoded):
        if isinstance(item, dict):
            return item
    raise AssertionError(f"CLI emitted no JSON response: {result.stdout!r}")


def ask_property_json(
    result: subprocess.CompletedProcess[str],
    *,
    expected_type: str = "result",
    action: str | None = None,
) -> dict[str, Any]:
    """Require the canonical three-line standalone Ask AO property frame."""
    lines = result.stdout.splitlines()
    if len(lines) != 3 or lines[0] != "<ao_property>" or lines[2] != "</ao_property>":
        raise AssertionError(f"standalone Ask did not emit one three-line AO property: {result.stdout!r}")
    try:
        frame = json.loads(lines[1])
    except json.JSONDecodeError as error:
        raise AssertionError(f"standalone Ask emitted invalid frame JSON: {lines[1]!r}") from error
    if not isinstance(frame, dict) or frame.get("type") != expected_type:
        raise AssertionError(f"unexpected standalone Ask frame type: {frame!r}")
    payload = frame.get("payload")
    if not isinstance(payload, dict):
        raise AssertionError(f"standalone Ask frame payload is not an object: {frame!r}")
    if expected_type == "result":
        if action not in ("start", "result", "wait") or payload.get("action") != action:
            raise AssertionError(f"unexpected standalone Ask action payload: {payload!r}")
        if action == "start" and not all(
            isinstance(payload.get(key), str) and payload[key]
            for key in ("askId", "url", "expiresAtUtc")
        ):
            raise AssertionError(f"standalone Ask start payload is incomplete: {payload!r}")
        if action in ("result", "wait") and not isinstance(payload.get("result"), dict):
            raise AssertionError(f"standalone Ask {action} payload is missing result: {payload!r}")
    elif expected_type == "error" and not payload:
        raise AssertionError(f"standalone Ask error payload is empty: {frame!r}")
    return frame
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
        caseId = 'case.lua-native-smoke', runId = 'run.lua-native-smoke',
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
                stepKind = 'waitResume', command = loom.object({{kind = 'tool', name = 'smoke'}}),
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


def build_s01_fallback(apphost: Path, root: Path, version: str, *, first_guard: str, first_pass: str) -> Path:
    script = root / f"s01-{first_guard.replace(' ', '-')}-{first_pass.replace(' ', '-')}.lua"
    input_file = root / "s01-input.json"
    output_file = root / f"{script.stem}.json"
    script.write_text(
        f"""local function Build(input)
 return loom.object({{
  instanceId='workflow.s01', runtimeBinding=input.runtimeBinding, runtimeVersion=input.runtimeVersion,
  expressionBinding=loom.object({{language='lua', languageVersion='5.4', contractId='loom.expression.lua', contractVersion='1', requiredExpressionCapabilities=loom.array({{}}), compileFeedbackContract='detailedCompileFeedbackV1'}}),
  startNodeId='start', currentNodeId='start', endNodeId='end', status='readyToStart', context=loom.object({{}}), history=loom.array({{}}), activeWaitGroups=loom.array({{}}),
  nodes=loom.object({{
   start=loom.object({{['$kind']='state', id='start', name='Start', groups=loom.array({{loom.object({{id='g', strategy='firstPass', transitionIds=loom.array({{'first','fallback'}})}})}})}}),
   first=loom.object({{['$kind']='command', id='first', name='First', stepKind='waitResume', command=loom.object({{kind='tool',name='first'}}), targetNodeId='end', outputPath='first', guardExpression=loom.object({{source="{first_guard}"}}), passExpression=loom.object({{source="{first_pass}"}})}}),
   fallback=loom.object({{['$kind']='command', id='fallback', name='Fallback', stepKind='waitResume', command=loom.object({{kind='tool',name='fallback'}}), targetNodeId='end', outputPath='fallback', guardExpression=loom.object({{source='return (true) == true'}}), passExpression=loom.object({{source='return (true) == true'}})}}),
   ['end']=loom.object({{['$kind']='state',id='end',name='End',groups=loom.array({{}})}})
  }})
 }})
end
""",
        encoding="utf-8",
    )
    input_file.write_text(json.dumps({"runtimeBinding": "rust-so", "runtimeVersion": version,
                                      "scriptBinding": {"language": "lua", "languageVersion": "5.4"}}), encoding="utf-8")
    run(apphost, "skill", "--workflow-script", "--mode", "build", "--script-file", str(script),
        "--input-file", str(input_file), "--output-file", str(output_file))
    return output_file


def build_handoff(apphost: Path, root: Path, version: str, module: str) -> Path:
    script = root / f"{module}-handoff.lua"
    input_file = root / f"{module}-handoff-input.json"
    output_file = root / f"{module}-handoff.json"
    script.write_text(
        """local function Build(input)
 return loom.object({
  instanceId='workflow.handoff', runtimeBinding=input.runtimeBinding, runtimeVersion=input.runtimeVersion,
  expressionBinding=loom.object({language='lua',languageVersion='5.4',contractId='loom.expression.lua',contractVersion='1',requiredExpressionCapabilities=loom.array({}),compileFeedbackContract='detailedCompileFeedbackV1'}),
  startNodeId='start',currentNodeId='start',endNodeId='end',status='readyToStart',context=loom.object({}),history=loom.array({}),activeWaitGroups=loom.array({}),
  nodes=loom.object({
   start=loom.object({['$kind']='state',id='start',name='Start',groups=loom.array({loom.object({id='g1',strategy='firstPass',transitionIds=loom.array({'decision'})})})}),
   decision=loom.object({['$kind']='expr',id='decision',name='Decision',guardExpression=loom.object({source='return (true) == true'}),passExpression=loom.object({source='return (true) == true'}),targetNodeId='handoff'}),
   handoff=loom.object({['$kind']='state',id='handoff',name='Handoff',groups=loom.array({loom.object({id='g2',strategy='firstPass',transitionIds=loom.array({'external'})})})}),
   external=loom.object({['$kind']='command',id='external',name='External',stepKind='waitResume',command=loom.object({kind='tool',name='external'}),guardExpression=loom.object({source='return (true) == true'}),passExpression=loom.object({source='return (true) == true'}),targetNodeId='end',outputPath='answer'}),
   ['end']=loom.object({['$kind']='state',id='end',name='End',groups=loom.array({})})
  })
 })
end
""",
        encoding="utf-8",
    )
    input_file.write_text(json.dumps({"runtimeBinding": "rust-ao" if module == "agent" else "rust-so",
                                      "runtimeVersion": version,
                                      "scriptBinding": {"language": "lua", "languageVersion": "5.4"}}), encoding="utf-8")
    run(apphost, module, "--workflow-script", "--mode", "build", "--script-file", str(script),
        "--input-file", str(input_file), "--output-file", str(output_file))
    return output_file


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
        agent_workflow = build_workflow(apphost, "agent", root, version, "return (true) == true", "return (true) == true")
        skill_workflow = build_workflow(apphost, "skill", root, version, "return (true) == true", "return (true) == true")
        for module, workflow in (("agent", agent_workflow), ("skill", skill_workflow)):
            compiled = response_json(run(apphost, module, "compile", "--workflow-file", str(workflow)))
            if compiled.get("status") != "succeeded" or not compiled.get("workflow_json_file"):
                raise AssertionError(f"{module} compile response is missing success/workflow_json_file: {compiled!r}")

        # A false guard makes the transition ineligible; rebuilding with a true guard
        # then exercises the wait/resume lifecycle on the same native Lua route.
        false_guard = build_workflow(apphost, "skill", root, version, "return (false) == true", "return (true) == true")
        run(apphost, "skill", "compile", "--workflow-file", str(false_guard))
        run(apphost, "skill", "run", "--workflow-file", str(false_guard))
        if workflow_status(false_guard).get("status") != "blocked":
            raise AssertionError("no eligible transition should block the workflow")
        started = response_json(run(apphost, "skill", "run", "--workflow-file", str(skill_workflow), "--operation-id", "s03-run"))
        if started.get("status") != "blocked" or "required_inputs" not in started or not started.get("current_step_kind"):
            raise AssertionError(f"run envelope omitted blocked/input/step fields: {started!r}")
        after_run = skill_workflow.read_bytes()
        run(apphost, "skill", "run", "--workflow-file", str(skill_workflow), "--operation-id", "s03-run")
        if skill_workflow.read_bytes() != after_run:
            raise AssertionError("replayed run operation changed workflow state")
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

        result_file.write_text(json.dumps({**resume_payload, "payload": {}}), encoding="utf-8")
        run(apphost, "skill", "resume", "--workflow-file", str(skill_workflow), "--result-file", str(result_file), expect_success=False)
        if skill_workflow.read_bytes() != before_stale:
            raise AssertionError("empty output changed the workflow file")
        result_file.write_text(json.dumps(resume_payload), encoding="utf-8")
        run(apphost, "skill", "resume", "--workflow-file", str(skill_workflow), "--result-file", str(result_file), "--operation-id", "s03-resume", "--audit-output", str(root / "audit"))
        succeeded = skill_workflow.read_bytes()
        sidecar = Path(str(skill_workflow) + ".events.jsonl")
        original = sidecar.read_bytes()
        events = [json.loads(line) for line in original.splitlines()]
        assert events == json.loads(succeeded)["executionEvents"]
        assert [e["operation_id"] for e in events] == ["s03-run", "s03-resume"]
        assert [e["to_status"] for e in events] == ["waitingExternal", "succeeded"]
        assert events[0]["wait_id"] == wait_id
        # Simulate losing the derived view after the canonical commit.
        audit = root / "audit/s03-resume.execution.json"
        assert json.loads(audit.read_bytes()) == events[-1]
        audit.unlink()
        sidecar.write_bytes(b'{"interrupted":')
        run(apphost, "skill", "resume", "--workflow-file", str(skill_workflow), "--result-file", str(result_file), "--operation-id", "s03-resume", "--audit-output", str(root / "audit"))
        if skill_workflow.read_bytes() != succeeded:
            raise AssertionError("replayed resume operation changed workflow state")
        assert json.loads(audit.read_bytes()) == events[-1]
        assert sidecar.read_bytes() == original, "replay did not repair event projection"
        run(apphost, "skill", "resume", "--workflow-file", str(skill_workflow), "--result-file", str(result_file), expect_success=False)
        if skill_workflow.read_bytes() != succeeded:
            raise AssertionError("duplicate resume changed the workflow file")
        status_payload = response_json(run(apphost, "skill", "status", "--workflow-file", str(skill_workflow)))
        if status_payload.get("status") != "completed":
            raise AssertionError(f"status envelope did not report completed: {status_payload!r}")
        if workflow_status(skill_workflow).get("status") != "succeeded":
            raise AssertionError("workflow did not finish in Succeeded status")
        final_workflow = workflow_status(skill_workflow)
        if final_workflow.get("caseId") != "case.lua-native-smoke" or final_workflow.get("runId") != "run.lua-native-smoke":
            raise AssertionError("caseId or runId changed across run/resume replay")

        projected = workflow_status(agent_workflow)
        projected["nodes"]["go"]["command"]["parameters"] = {"resumeOutputKey": "decision.allowed"}
        agent_workflow.write_text(json.dumps(projected), encoding="utf-8")
        run(apphost, "agent", "run", "--workflow-file", str(agent_workflow))
        pending = agent_workflow.read_bytes()
        waiting = json.loads(pending)["activeWaitGroups"][0]["entries"][0]
        for valid in (False, True):
            payload = {"decision": {"allowed": False}} if valid else {"decision": {}}
            result_file.write_text(json.dumps({"transition_id": "go", "wait_id": waiting["waitId"],
                                               "payload": payload}), encoding="utf-8")
            run(apphost, "agent", "resume", "--workflow-file", str(agent_workflow),
                "--result-file", str(result_file), expect_success=valid)
            if not valid:
                assert agent_workflow.read_bytes() == pending
        assert workflow_status(agent_workflow)["context"]["answer"] is False

        # S01: firstPass evaluates the next candidate when the first guard is false;
        # a selected command whose pass expression is false fails without fallback.
        false_first = build_s01_fallback(apphost, root, version, first_guard="return (false) == true", first_pass="return (true) == true")
        run(apphost, "skill", "run", "--workflow-file", str(false_first))
        if workflow_status(false_first)["activeWaitGroups"][0]["entries"][0]["transitionId"] != "fallback":
            raise AssertionError("firstPass did not continue after a false first guard")
        false_pass_first = build_s01_fallback(apphost, root, version, first_guard="return (true) == true", first_pass="return (false) == true")
        run(apphost, "skill", "run", "--workflow-file", str(false_pass_first))
        selected = workflow_status(false_pass_first)["activeWaitGroups"][0]["entries"][0]
        if selected["transitionId"] != "first":
            raise AssertionError("firstPass did not select the first eligible transition")
        selected_result = root / "s01-selected-result.json"
        selected_result.write_text(json.dumps({"transition_id": "first", "wait_id": selected["waitId"], "payload": {"ok": True}}), encoding="utf-8")
        run(apphost, "skill", "resume", "--workflow-file", str(false_pass_first), "--result-file", str(selected_result))
        failed = workflow_status(false_pass_first)
        if (failed.get("status") != "waitingExternal" or failed["history"][-1]["passed"] is not False
                or failed["activeWaitGroups"][0]["entries"][0] != selected or failed["context"]):
            raise AssertionError("false pass expression fell through instead of failing")

        # S02: both hosts advance through local decisions to the next external wait.
        agent_handoff = build_handoff(apphost, root, version, "agent")
        run(apphost, "agent", "run", "--workflow-file", str(agent_handoff))
        agent_state = workflow_status(agent_handoff)
        if (agent_state.get("currentNodeId") != "handoff" or agent_state.get("status") != "waitingExternal"
                or agent_state["activeWaitGroups"][0]["entries"][0]["transitionId"] != "external"):
            raise AssertionError("AO did not continue to its external wait")
        skill_handoff = build_handoff(apphost, root, version, "skill")
        run(apphost, "skill", "run", "--workflow-file", str(skill_handoff))
        skill_state = workflow_status(skill_handoff)
        if skill_state.get("status") != "waitingExternal" or not skill_state.get("activeWaitGroups"):
            raise AssertionError("SO did not continue to its external wait")

        # SO keeps the failed firstPass wait for repair and forbids a no-pass target.
        false_pass = build_workflow(apphost, "skill", root, version, "return (true) == true", "return (false) == true")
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
        if workflow_status(false_pass)["history"][-1]["passed"] is not False:
            raise AssertionError("false pass expression did not fail the workflow")
        build_workflow(
            apphost, "skill", root, version, "return (true) == true", "return (false) == true",
            include_no_pass=True, expect_success=False,
        )

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
