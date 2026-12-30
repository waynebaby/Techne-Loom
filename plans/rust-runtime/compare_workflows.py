#!/usr/bin/env python3
"""Run matched workflow traces through the .NET and Rust Loom apphosts."""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import time
from pathlib import Path
from typing import Any

from compare_mcp import capture as capture_mcp
from cli_output import check_replay, decode, normalize_output, same


REPO = Path(__file__).resolve().parents[2]
CONTRACT_ROOT = REPO / "plans" / "rust-runtime" / "fixtures"
CONTRACT_PATH = "workflow_context_contract.json"


def expression(runtime: str, value: bool) -> dict[str, Any]:
    literal = "true" if value else "false"
    source = f"return ({literal}) == true" if runtime == "rust" else literal
    return {"kind": "predicate", "source": source, "resultType": "bool"}


def make_transition(
    runtime: str,
    identifier: str,
    output: str,
    *,
    guard: bool = True,
    passed: bool = True,
    step_kind: str = "waitResume",
) -> dict[str, Any]:
    return {
        "$kind": "command",
        "id": identifier,
        "name": identifier,
        "description": f"Paired transition {identifier}",
        "workflowPhase": "01 Execute",
        "stepKind": step_kind,
        "command": {
            "kind": "tool",
            "name": "paired-trace",
            "parameters": {"requiredInputs": ["value"], "resumeOutputKey": "value"},
        },
        "guardExpression": expression(runtime, guard),
        "passExpression": expression(runtime, passed),
        "targetNodeId": "state.end",
        "outputPath": output,
    }


def make_workflow(
    runtime: str,
    module: str,
    case_id: str,
    strategy: str,
    transitions: list[dict[str, Any]],
    *,
    timeout: bool = False,
    version: str,
    contract_root: Path,
) -> dict[str, Any]:
    ids = [transition["id"] for transition in transitions]
    group: dict[str, Any] = {"id": "group.main", "strategy": strategy, "transitionIds": ids}
    if strategy in ("whenAllPass", "whenExpression"):
        group.update({"joinTargetStateId": "state.end", "noPassTargetStateId": "state.end"})
    elif strategy == "whenAnyPass":
        group["noPassTargetStateId"] = "state.end"
    if strategy == "whenExpression":
        group["passExpression"] = expression(runtime, True)
    if timeout:
        group.update({"groupTimeout": "00:00:01", "timeoutTargetStateId": "state.end"})

    binding: dict[str, Any] = {
        "path": CONTRACT_PATH,
        "format": "json",
        "assetRootPath": str(contract_root),
    }
    expression_binding = {
        "language": "lua" if runtime == "rust" else "csharp",
        "languageVersion": "5.4" if runtime == "rust" else "12",
        "contractId": "loom.expression.lua" if runtime == "rust" else "loom.expression.csharp",
        "contractVersion": "1",
        "requiredExpressionCapabilities": [],
        "compileFeedbackContract": "detailedCompileFeedbackV1",
    }
    workflow: dict[str, Any] = {
        "instanceId": f"workflow.paired-{case_id.lower()}",
        "caseId": f"case.paired-{case_id.lower()}",
        "runId": f"run.paired-{case_id.lower()}",
        "startNodeId": "state.start",
        "currentNodeId": "state.start",
        "endNodeId": "state.end",
        "status": "readyToStart",
        "context": {},
        "history": [],
        "version": 0,
        "activeWaitGroups": [],
        "fanoutCancellationSignals": [],
        "contractBinding": binding,
        "expressionBinding": expression_binding,
        "nodes": {
            "state.start": {
                "$kind": "state",
                "id": "state.start",
                "name": "Start",
                "description": f"Paired {case_id} start",
                "workflowPhase": "01 Execute",
                "groups": [group],
            },
            "state.end": {
                "$kind": "state",
                "id": "state.end",
                "name": "End",
                "description": f"Paired {case_id} end",
                "workflowPhase": "02 Complete",
                "groups": [],
            },
        },
    }
    for transition in transitions:
        workflow["nodes"][transition["id"]] = transition
    workflow["runtimeBinding"] = runtime + ("-so" if module == "skill" else "-ao")
    workflow["runtimeVersion"] = version
    return workflow


STRATEGIES = dict(S01="firstPass", S02="firstPass", S03="firstPass", W01="whenAllPass",
                  W02="whenAnyResponse", W03="whenAnyPass", W04="whenAllPass",
                  W05="whenExpression", W06="whenAnyResponse")


def require(condition, diagnostic):
    if not condition:
        raise ValueError(diagnostic)


def pending(state):
    return {entry.get("transitionId") or group["transitionId"]: entry["waitId"]
            for group in state["activeWaitGroups"] for entry in group["entries"]
            if not entry.get("completed") and not group.get("completed")}


def normalize(state, ids):
    waits = pending(state)
    for transition, wait in waits.items():
        require(wait and ids.setdefault(transition, wait) == wait, "wait identity changed")
    require(len(ids) == len(set(ids.values())), "duplicate wait identity")
    cancelled = {}
    for item in state["fanoutCancellationSignals"]:
        tid = item["transitionId"]
        require(ids[tid] == item["waitId"] and tid not in cancelled, "invalid cancellation")
        cancelled[tid] = [item.get("cancellationRequested", item.get("cancelRequested")),
                          item["lateResultsIgnored"], item["reason"]]
    results = []
    for entry in state["history"]:
        if "passed" in entry:
            results.append([entry["transitionId"], entry["passed"]])
        elif entry.get("nodeId") in ("first", "second") and entry["status"] in ("succeeded", "failed"):
            if entry["nodeId"] not in cancelled:
                results.append([entry["nodeId"], entry["status"] == "succeeded"])
    return dict(status=state["status"], node=state["currentNodeId"], case=state["caseId"],
                run=state["runId"], context=state["context"], pending=sorted(waits),
                cancelled=cancelled, results=results)


def check_events(path, state, audit, runtime, module, op, before):
    rows = [json.loads(line) for line in Path(str(path) + ".events.jsonl").read_text(
        encoding="utf-8-sig").splitlines()]
    if runtime == "dotnet" and module == "skill":
        require([(e["nodeId"], e["status"]) for e in rows] ==
                [(e["nodeId"], e["status"]) for e in state["history"]], "SO event drift")
        views = [json.loads(f.read_bytes()) for f in audit.rglob("workflow.json")]
        require(any(all(v[k] == state[k] for k in ("status", "currentNodeId", "context", "instanceId"))
                    for v in views), f"{op} SO audit missing or stale")
    else:
        event = rows[-1]
        require(event["operation_id"] == op and event["instance_id"] == state["instanceId"]
                and event["from_status"].lower() == before.lower()
                and event["to_status"].lower() == state["status"].lower()
                and event["current_node_id"] == state["currentNodeId"], f"{op} event drift")
        if runtime == "rust":
            require(rows == state["executionEvents"] and
                    event == json.loads((audit / f"{op}.execution.json").read_bytes()), "Rust audit drift")


def capture(key, app, runtime, version, root):
    folder = root / key / runtime
    folder.mkdir(parents=True)
    module = "agent" if key == "S02" else "skill"
    steps = [make_transition(runtime, tid, f"result.{tid}.value",
                             guard=not (key == "S02" and tid == "first"),
                             passed=not (tid == "first" and key in ("S01", "W02", "W03")),
                             step_kind="modelThink" if key.startswith("W") else "waitResume")
             for tid in ("first", "second")]
    if key == "W01":
        steps[1]["outputPath"] = steps[0]["outputPath"]
    # Managed reads create a lock next to the contract. Keep both files in the trace.
    (folder / CONTRACT_PATH).write_bytes((CONTRACT_ROOT / CONTRACT_PATH).read_bytes())
    state = make_workflow(runtime, module, key, STRATEGIES[key], steps, timeout=key == "W06",
                          version=version, contract_root=folder)
    path = folder / "workflow.json"
    path.write_text(json.dumps(state), encoding="utf-8")
    trace, ids = [], {}

    def compile_valid():
        before = path.read_bytes()
        proc = subprocess.run([app, module, "compile", "--workflow-file", path], env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"}, capture_output=True, timeout=60)
        (folder / "compile.stdout").write_bytes(proc.stdout)
        require(proc.returncode == 0 and before == path.read_bytes(), "compile altered input or failed")
        doc = json.loads(proc.stdout)
        (folder / "compile.stderr").write_bytes(proc.stderr)
        require(proc.stderr.decode().splitlines() == [f"Validation artifacts: {doc['compile_audit_path']}"],
                "wrong compile stderr receipt")
        require(list(doc) == ["status", "workflow_json_file", "workflow_json_bytes", "compile_audit_path"]
                and doc["status"] == "succeeded", "wrong compile receipt")
        backup = Path(doc["workflow_json_file"]).resolve(strict=True)
        require(backup.parent == Path(doc["compile_audit_path"]).resolve(strict=True)
                and backup != path and doc["workflow_json_bytes"] == backup.stat().st_size
                and json.loads(backup.read_bytes())["instanceId"] == state["instanceId"], "stale compile audit")

    def stale_resume():
        before = path.read_bytes()
        result = folder / "stale.json"
        result.write_text(json.dumps({"transition_id": "first", "wait_id": "stale",
                                      "payload": {"value": "bad"}}), encoding="utf-8")
        proc = subprocess.run([app, module, "resume", "--workflow-file", path, "--result-file", result],
                              env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"},
                              capture_output=True, timeout=60)
        (folder / "stale.stdout").write_bytes(proc.stdout)
        require(proc.stderr == b"", "stale resume leaked stderr")
        require(before == path.read_bytes(), "invalid resume changed workflow")
        error = decode(proc.stdout, module, proc.returncode, "failed", "resume")[0]
        payload = error["payload"]
        require(payload["workflow_file"] == str(path) and payload["message"], "unrelated resume error")
        for item in payload["must_show_to_user_files"]:
            require(item in [path.as_uri(), result.as_uri(), Path(str(path) + ".events.jsonl").as_uri()],
                    "unrelated resume evidence")
        trace.append(dict(operation="stale", output=json.loads(json.dumps(error).replace(str(folder), "<dir>"))))

    def invoke(action, tid=None, replay=False):
        nonlocal state
        before = path.read_bytes()
        op = f"{key}-{action}-{tid or 'start'}"
        if action == "status":
            op += "-" + state["status"]
        audit = folder / op
        command = [app, module, action, "--workflow-file", path]
        if action in ("run", "resume"):
            command.extend(["--operation-id", op])
            if module == "skill" or runtime == "rust":
                command.extend(["--audit-output", audit])
        if tid:
            result = folder / f"{op}.json"
            envelope = {"transition_id": tid, "payload": {"value": tid}}
            # Serial consumers can identify one pending entry by transition alone.
            if key not in ("S02", "S03"):
                envelope["wait_id"] = ids[tid]
            result.write_text(json.dumps(envelope), encoding="utf-8")
            command.extend(["--result-file", result])
        process = subprocess.run(command, env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"}, capture_output=True, timeout=60)
        label = op + ("-replay" if replay else "")
        (folder / (label + ".stdout")).write_bytes(process.stdout)
        (folder / (label + ".stderr")).write_bytes(process.stderr)
        after = json.loads(path.read_bytes())
        if action == "compile":
            require(process.returncode != 0 and before == path.read_bytes()
                    and b"overlapping output" in process.stdout + process.stderr, f"{runtime} overlap preflight")
        else:
            if action == "status":
                require(before == path.read_bytes(), f"{op} status mutated workflow")
            elif replay:
                check_replay((folder / (op + ".stdout")).read_bytes(), process.stdout)
                require(before == path.read_bytes(), f"{op} replay mutated workflow")
            else:
                check_events(path, after, audit, runtime, module, op, state["status"])
        state = after
        snapshot = normalize(state, ids)
        output = normalize_output(process, module, action, path, state, ids, runtime, version)
        trace.append(dict(operation=label, **snapshot, output=output))
        (folder / (label + ".state.json")).write_bytes(path.read_bytes())

    if key == "W01":
        invoke("compile")
        return trace
    if key in ("S02", "S03"):
        compile_valid()
    invoke("run")
    require(state["status"] == "waitingExternal" and ids, f"{key} missing initial wait")
    if key in ("S02", "S03"):
        invoke("status")
        stale_resume()
    if key == "W04":
        before = path.read_bytes()
        result = folder / "missing-wait.json"
        result.write_text(json.dumps({"transition_id": "first", "payload": {"value": "first"}}), encoding="utf-8")
        proc = subprocess.run([app, module, "resume", "--workflow-file", path, "--result-file", result],
                              env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"},
                              capture_output=True, timeout=60)
        error = decode(proc.stdout, module, proc.returncode, "failed", "resume")[0]
        require(not proc.stderr and path.read_bytes() == before and
                error["payload"]["diagnostic"] == dict(code="MISSING_REQUIRED_INPUT", field="wait_id",
                                                        expected="present", actual="missing"),
                "fan-out accepted an ambiguous result or returned the wrong diagnostic")
    if key == "W06":
        time.sleep(1.1)
    invoke("resume", "second" if key == "S02" else "first")
    if key in ("W03", "W04"):
        require(list(pending(state)) == ["second"] and not state["context"], f"{key} premature publication")
        invoke("resume", "second")
    if key == "S03":
        invoke("resume", "first", replay=True)
    if key in ("S02", "S03"):
        invoke("status")
    if key == "S01":
        require(list(pending(state)) == ["first"] and trace[-1]["results"] == [["first", False]],
                "false pass did not retain the selected wait")
    else:
        require(state["status"] == "succeeded", f"{key} did not reach terminal state")
    return trace


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for option in ("dotnet-apphost", "rust-apphost", "artifacts"):
        parser.add_argument("--" + option, type=Path, required=True)
    args = parser.parse_args()
    root = args.artifacts.resolve()
    root.mkdir(parents=True, exist_ok=True)
    apps = {"dotnet": args.dotnet_apphost.resolve(), "rust": args.rust_apphost.resolve()}
    # A standalone dotnet publish has no NuGet documentation tree for --guide.
    # Query each actual module before pinning the workflow to its host version.
    versions = {}
    for host, app in apps.items():
        module_versions = {capture_mcp(app, case)[2]["version"] for case in ("X04", "X05")}
        require(len(module_versions) == 1, f"{host} AO and SO versions disagree")
        versions[host] = module_versions.pop()
    reports = []
    for key in STRATEGIES:
        traces, differences = {}, []
        for host, app in apps.items():
            try:
                traces[host] = capture(key, app, host, versions[host], root)
            except (OSError, ValueError, KeyError, AssertionError, TypeError, subprocess.SubprocessError) as error:
                differences.append(f"{host} {error}")
        if len(traces) == 2 and not same(traces["dotnet"], traces["rust"]):
            differences.append("normalized workflow traces differ")
        reports.append(dict(id=key, status="different" if differences else "passed",
                            differences=differences, runtimes=traces))
        print(key, differences or "matched", flush=True)
        (root / "comparison.json").write_text(json.dumps(dict(versions=versions, cases=reports), indent=2),
                                              encoding="utf-8")
    return int(any(r["differences"] for r in reports))


if __name__ == "__main__":
    raise SystemExit(main())
