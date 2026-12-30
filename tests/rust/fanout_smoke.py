#!/usr/bin/env python3
"""Native CLI checks for the W01-W06 fan-out conformance cases."""

from __future__ import annotations

import json
import sys
import tempfile
from pathlib import Path
from typing import Any

from runtime_smoke import run


def build(apphost: Path, root: Path, version: str, *, strategy: str = "whenAnyPass",
          passes: tuple[str, str] = ("return (true) == true", "return (true) == true"),
          group_pass: str = "return (true) == true", outputs: tuple[str, str] = ("out.a", "out.b"),
          refs: tuple[bool, bool] = (False, False), steps: tuple[str, str] = ("waitResume", "waitResume"),
          command_kinds: tuple[str, str] = ("tool", "tool"), cancel: bool = True,
          max_retries: int = 1, timeout: bool = False) -> Path:
    path = root / f"workflow-{len(list(root.glob('workflow-*.json')))}.json"
    script = root / f"builder-{path.stem}.lua"
    input_file = root / "input.json"
    members = []
    transitions = []
    for index, (transition_id, passed, output, contract_ref, step, command_kind) in enumerate(zip(("a", "b"), passes, outputs, refs, steps, command_kinds)):
        ref_field = "contractRefs = loom.array({'ref'})," if contract_ref else "contractRefs = loom.array({}),"
        members.append(f"""['{transition_id}'] = loom.object({{
            ['$kind']='command', id='{transition_id}', name='Branch {transition_id}',
            stepKind='{step}', command=loom.object({{kind='{command_kind}', name='branch-{transition_id}'}}),
            targetNodeId='joined', outputPath='{output}', maxRetries={max_retries}, {ref_field}
            guardExpression=loom.object({{source='return (true) == true'}}),
            passExpression=loom.object({{source="{passed}"}})
        }})""")
        transitions.append(f"'{transition_id}'")
    timeout_field = "timeoutTargetStateId='timeout', groupTimeout='00:00:01'," if timeout else ""
    no_pass = "" if strategy in ("firstPass", "whenAnyResponse") else "noPassTargetStateId='no-pass',"
    join = "joinTargetStateId='joined'," if strategy in ("whenAllPass", "whenExpression") else ""
    error = "errorHandlingTargetStateId='error'," if strategy != "firstPass" else ""
    predicate = 'passExpression=loom.object({source="' + group_pass + '"})' if strategy == "whenExpression" else ""
    lua = f"""local function Build(input)
 return loom.object({{
  instanceId='workflow.fanout', runtimeBinding=input.runtimeBinding, runtimeVersion=input.runtimeVersion,
  contractBinding=input.contractBinding,
  expressionBinding=loom.object({{language='lua', languageVersion='5.4', contractId='loom.expression.lua', contractVersion='1', requiredExpressionCapabilities=loom.array({{}}), compileFeedbackContract='detailedCompileFeedbackV1'}}),
  startNodeId='start', currentNodeId='start', endNodeId='end', status='readyToStart',
  context=loom.object({{}}), history=loom.array({{}}), activeWaitGroups=loom.array({{}}),
  nodes=loom.object({{
   start=loom.object({{['$kind']='state', id='start', name='Start', groups=loom.array({{loom.object({{
    id='g', strategy='{strategy}', transitionIds=loom.array({{{','.join(transitions)}}}),
    {join} {no_pass} {error}
    cancelLosers={'true' if cancel else 'false'}, {timeout_field}
    {predicate}
   }})}})}}),
   {','.join(members)},
   ['end']=loom.object({{['$kind']='state', id='end', name='End', groups=loom.array({{}})}}),
   ['joined']=loom.object({{['$kind']='state', id='joined', name='Joined', groups=loom.array({{loom.object({{id='joined', strategy='firstPass', transitionIds=loom.array({{'mark.joined'}})}})}})}}),
   ['no-pass']=loom.object({{['$kind']='state', id='no-pass', name='No pass', groups=loom.array({{loom.object({{id='no-pass', strategy='firstPass', transitionIds=loom.array({{'mark.no-pass'}})}})}})}}),
   ['error']=loom.object({{['$kind']='state', id='error', name='Error', groups=loom.array({{loom.object({{id='error', strategy='firstPass', transitionIds=loom.array({{'mark.error'}})}})}})}}),
   ['timeout']=loom.object({{['$kind']='state', id='timeout', name='Timeout', groups=loom.array({{loom.object({{id='timeout', strategy='firstPass', transitionIds=loom.array({{'mark.timeout'}})}})}})}}),
   ['mark.joined']=loom.object({{['$kind']='expr', id='mark.joined', name='Mark joined', guardExpression=loom.object({{source='return (true) == true'}}), passExpression=loom.object({{source='return (true) == true'}}), targetNodeId='end'}}),
   ['mark.no-pass']=loom.object({{['$kind']='expr', id='mark.no-pass', name='Mark no pass', guardExpression=loom.object({{source='return (true) == true'}}), passExpression=loom.object({{source='return (true) == true'}}), targetNodeId='end'}}),
   ['mark.error']=loom.object({{['$kind']='expr', id='mark.error', name='Mark error', guardExpression=loom.object({{source='return (true) == true'}}), passExpression=loom.object({{source='return (true) == true'}}), targetNodeId='end'}}),
   ['mark.timeout']=loom.object({{['$kind']='expr', id='mark.timeout', name='Mark timeout', guardExpression=loom.object({{source='return (true) == true'}}), passExpression=loom.object({{source='return (true) == true'}}), targetNodeId='end'}})
  }})
 }})
end
"""
    script.write_text(lua, encoding="utf-8")
    contract = root / "contract.json"
    contract.write_text(json.dumps({"context_fields": {"fields": [
        {"path": "out.a", "type": "object", "nullable": True, "owner": "runtime", "description": "Fan-out output A."},
        {"path": "out.b", "type": "object", "nullable": True, "owner": "runtime", "description": "Fan-out output B."},
        {"path": "out.a.ok", "type": "boolean", "nullable": True, "owner": "runtime", "description": "Fan-out output A result."},
        {"path": "out.b.ok", "type": "boolean", "nullable": True, "owner": "runtime", "description": "Fan-out output B result."},
    ]}}), encoding="utf-8")
    input_file.write_text(json.dumps({"runtimeBinding": "rust-so", "runtimeVersion": version,
                                     "contractBinding": {"path": "contract.json", "assetRootPath": str(root)},
                                     "scriptBinding": {"language": "lua", "languageVersion": "5.4"}}), encoding="utf-8")
    run(apphost, "skill", "--workflow-script", "--mode", "build", "--script-file", str(script),
        "--input-file", str(input_file), "--output-file", str(path))
    return path


def state(path: Path) -> dict[str, Any]:
    return json.loads(path.read_text(encoding="utf-8"))


def entries(path: Path) -> list[dict[str, Any]]:
    return state(path)["activeWaitGroups"][0]["entries"]


def resume(apphost: Path, root: Path, path: Path, entry: dict[str, Any], *, payload: dict[str, Any] | None = None,
           error: str | None = None, expect_success: bool = True) -> None:
    result = {"transition_id": entry["transitionId"], "wait_id": entry["waitId"]}
    if error is not None:
        result["execution_error"] = error
        if payload is not None:
            result["payload"] = payload
    else:
        result["payload"] = payload or {"ok": True}
    result_file = root / "resume-result.json"
    result_file.write_text(json.dumps(result), encoding="utf-8")
    run(apphost, "skill", "resume", "--workflow-file", str(path), "--result-file", str(result_file), expect_success=expect_success)


def run_case(label: str, fn: Any, failures: list[str]) -> None:
    try:
        fn()
        print(f"{label}: PASS")
    except Exception as exc:  # Keep running to report all independent mismatches.
        failures.append(f"{label}: {exc}")
        print(f"{label}: FAIL: {exc}", file=sys.stderr)


def main() -> int:
    if len(sys.argv) != 2:
        raise SystemExit("usage: fanout_smoke.py <loom-apphost>")
    apphost = Path(sys.argv[1]).resolve()
    version = json.loads(run(apphost, "--version").stdout)["version"]
    failures: list[str] = []
    with tempfile.TemporaryDirectory(prefix="loom-rust-fanout-") as directory:
        root = Path(directory)

        def w01() -> None:
            mixed = build(apphost, root, version, command_kinds=("nativeCode", "tool"))
            run(apphost, "skill", "run", "--workflow-file", str(mixed))
            if {entry["transitionId"] for entry in entries(mixed)} != {"a", "b"}:
                raise AssertionError("both external branches must suspend regardless of command encoding")
            for kwargs in (
                {"command_kinds": ("commandLine", "tool")},
                {"command_kinds": ("http", "tool")},
                {"refs": (True, False)},
                {"outputs": ("shared", "shared.child")},
            ):
                try:
                    build(apphost, root, version, **kwargs)
                except AssertionError:
                    continue
                raise AssertionError(f"invalid fan-out accepted: {kwargs}")

        def w02() -> None:
            for cancel in (True, False):
                path = build(apphost, root, version, strategy="whenAnyResponse", passes=("return (false) == true", "return (true) == true"), cancel=cancel)
                run(apphost, "skill", "run", "--workflow-file", str(path))
                first, second = entries(path)
                resume(apphost, root, path, first, payload={"ok": False})
                saved = state(path)
                signals = saved.get("fanoutCancellationSignals", [])
                if len(signals) != 1 or signals[0].get("cancelRequested") is not cancel:
                    raise AssertionError(f"cancelLosers={cancel} signal mismatch: {signals}")
                if not any(item.get("transitionId") == "mark.joined" for item in saved["history"]) or saved["context"]["out"]["a"]["ok"] is not False:
                    raise AssertionError("first response did not select its own branch target and false output")
                before = path.read_bytes()
                resume(apphost, root, path, second, payload={"ok": True})
                if path.read_bytes() != before:
                    raise AssertionError("late canceled result changed persisted workflow")

        def w03() -> None:
            path = build(apphost, root, version, strategy="whenAnyPass", max_retries=1)
            run(apphost, "skill", "run", "--workflow-file", str(path))
            first, second = entries(path)
            resume(apphost, root, path, second, error="temporary")
            retry = next(entry for entry in entries(path) if entry["transitionId"] == second["transitionId"])
            if retry["waitId"] == second["waitId"]:
                raise AssertionError("retry reused wait_id")
            resume(apphost, root, path, retry, error="exhausted")
            current = next(entry for entry in entries(path) if entry["transitionId"] == first["transitionId"])
            resume(apphost, root, path, current, payload={"ok": True})
            if state(path)["status"] != "succeeded" or not any(item.get("transitionId") == "mark.joined" for item in state(path)["history"]):
                raise AssertionError("successful sibling did not win after retry exhaustion")

            all_failed = build(apphost, root, version, strategy="whenAnyPass", passes=("return (false) == true", "return (false) == true"))
            run(apphost, "skill", "run", "--workflow-file", str(all_failed))
            left, right = entries(all_failed)
            resume(apphost, root, all_failed, left, payload={"ok": False})
            resume(apphost, root, all_failed, right, payload={"ok": False})
            if state(all_failed)["status"] != "succeeded" or not any(item.get("transitionId") == "mark.no-pass" for item in state(all_failed)["history"]):
                raise AssertionError("whenAnyPass all-failed group did not route to no-pass target")

        def w04() -> None:
            path = build(apphost, root, version, strategy="whenAllPass", max_retries=1)
            run(apphost, "skill", "run", "--workflow-file", str(path))
            first, second = entries(path)
            resume(apphost, root, path, first, payload={"ok": False})
            assert state(path)["context"] == {}, "partial join published a branch output"
            resume(apphost, root, path, second, error="transient")
            retry = next(entry for entry in entries(path) if entry["transitionId"] == second["transitionId"])
            resume(apphost, root, path, retry, error="exhausted")
            if state(path)["status"] != "succeeded" or not any(item.get("transitionId") == "mark.error" for item in state(path)["history"]):
                raise AssertionError("all-pass error exhaustion did not route to error target")

        def w05() -> None:
            path = build(apphost, root, version, strategy="whenExpression", group_pass="return (ctx:has('out.a')) == true")
            run(apphost, "skill", "run", "--workflow-file", str(path))
            first, second = entries(path)
            resume(apphost, root, path, first, payload={"ok": True})
            before = path.read_bytes()
            resume(apphost, root, path, second, payload={"ok": True})
            if path.read_bytes() != before:
                raise AssertionError("late canceled result after expression join mutated workflow")
            if not any(item.get("transitionId") == "mark.joined" for item in state(path)["history"]):
                raise AssertionError("whenExpression did not choose join target")

            unknown = {**second, "waitId": "unknown"}
            resume(apphost, root, path, unknown, expect_success=False)
            assert path.read_bytes() == before
            # Once a branch exhausts its retries, even a true expression on a later
            # successful sibling must take the error edge and publish no outputs.
            for predicate in ("return (false) == true", "return (ctx:has('out.b')) == true"):
                failed = build(apphost, root, version, strategy="whenExpression",
                               group_pass=predicate, max_retries=0)
                run(apphost, "skill", "run", "--workflow-file", str(failed))
                left, right = entries(failed)
                resume(apphost, root, failed, left, error="exhausted")
                assert state(failed)["status"] == "waitingExternal"
                resume(apphost, root, failed, right)
                assert any(item.get("transitionId") == "mark.error" for item in state(failed)["history"])
                assert state(failed)["context"] == {}

        def w06() -> None:
            path = build(apphost, root, version, strategy="whenAnyPass", max_retries=1)
            run(apphost, "skill", "run", "--workflow-file", str(path))
            first, second = entries(path)
            resume(apphost, root, path, first, error="retry", payload={})
            replacement = next(entry for entry in entries(path) if entry["transitionId"] == first["transitionId"])
            resume(apphost, root, path, first, error="stale", expect_success=False)
            if not any(entry["waitId"] == replacement["waitId"] for entry in entries(path)):
                raise AssertionError("stale retry changed active wait")
            before_tick = path.read_bytes()
            run(apphost, "skill", "run", "--workflow-file", str(path))
            if path.read_bytes() != before_tick:
                raise AssertionError("pre-expiry run tick changed retry count or wait state")
            resume(apphost, root, path, second, error="bad", payload={"not": "empty"}, expect_success=False)
            nonfan = build(apphost, root, version, strategy="firstPass")
            run(apphost, "skill", "run", "--workflow-file", str(nonfan))
            only = entries(nonfan)[0]
            resume(apphost, root, nonfan, only, error="not fanout", expect_success=False)
            timed = build(apphost, root, version, strategy="whenAnyPass", timeout=True)
            run(apphost, "skill", "run", "--workflow-file", str(timed))
            time_before = state(timed)
            run(apphost, "skill", "run", "--workflow-file", str(timed))
            if state(timed)["activeWaitGroups"] != time_before["activeWaitGroups"]:
                raise AssertionError("pre-expiry tick changed active waits")
            import time
            time.sleep(1.1)
            run(apphost, "skill", "run", "--workflow-file", str(timed))
            if not any(item.get("transitionId") == "mark.timeout" for item in state(timed)["history"]):
                raise AssertionError("expired fan-out did not route to timeout target")

        for label, test in (("W01", w01), ("W02", w02), ("W03", w03), ("W04", w04), ("W05", w05), ("W06", w06)):
            run_case(label, test, failures)
    if failures:
        print("\nFan-out mismatches:", file=sys.stderr)
        for failure in failures:
            print(f"- {failure}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
