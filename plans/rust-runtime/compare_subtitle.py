"""Compare published eight-transition SO output behavior across .NET and Rust hosts."""
from __future__ import annotations

import argparse
import hashlib
import json
import os
import subprocess
import sys
import time
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
RUST_TESTS = ROOT / "tests" / "rust"
PLAN = Path(__file__).resolve().parent
sys.path.insert(0, str(RUST_TESTS))
sys.path.insert(0, str(PLAN))
sys.path.insert(0, str(ROOT / "scripts"))

import subtitle_smoke as fixture  # noqa: E402
from cli_output import check, decode, normalize_output, same  # noqa: E402
from compare_mcp import capture as capture_mcp  # noqa: E402
from subtitle_measurement import (SOURCE_SRT, action, aggregate_operations, compact_bytes, file_snapshot,
                                  render_fixed_translation, validate_srt_translation)  # noqa: E402
from subtitle_measurement import operation_record, parse_frames, short_audit_model_view, staged_material_view  # noqa: E402

import LoomHandoff  # noqa: E402


def app_version(app: Path, runtime: str) -> str:
    if runtime == "dotnet":
        # X04's versioned MCP handshake is the repository's existing .NET version probe.
        return capture_mcp(app, "X04")[2]["version"]
    proc = subprocess.run([str(app), "--version"], env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"}, capture_output=True, text=True, timeout=15, check=False)
    if proc.returncode != 0 or proc.stderr:
        raise ValueError(f"Rust version probe failed: {proc.stderr}{proc.stdout}")
    payload = json.loads(proc.stdout)
    check(payload.get("implementation") == "rust" and isinstance(payload.get("version"), str),
          f"invalid Rust version response: {payload}")
    return payload["version"]


def make_contract(root: Path, negative_runtime_owner: bool = False) -> Path:
    fields = []
    for path, kind in fixture.FIELD_TYPES.items():
        owner = "caller" if path == "run_id" else "agent"
        if negative_runtime_owner and path == "normalized_request":
            owner = "runtime"
        fields.append({"path": path, "type": kind, "nullable": False, "owner": owner,
                       "description": f"Paired subtitle contract field {path}."})
        if kind == "object":
            fields.append({"path": f"{path}.evidence", "type": "string", "nullable": False,
                           "owner": "agent", "description": f"Evidence reference inside {path}."})
    fields.extend([
        {"path": "request_kind", "type": "string", "nullable": False, "owner": "caller",
         "description": "Sanitized request kind."},
        {"path": "mode", "type": "string", "nullable": False, "owner": "caller",
         "description": "Sanitized execution mode."},
        {"path": "target_language", "type": "string", "nullable": False, "owner": "caller",
         "description": "Sanitized target language."},
    ])
    contract = {"name": "paired-subtitle-output-contract", "inputs": {}, "outputs": {},
                "default_assumptions": {},
                "context_fields": {"schemaVersion": "loom.context-fields.v1", "fields": fields}}
    path = root / "contract.json"
    path.write_text(json.dumps(contract, indent=2) + "\n", encoding="utf-8")
    return path


PROGRESS = {2: 4, 4: 1, 6: 1}


def workflow_for(root: Path, runtime: str, version: str) -> dict[str, Any]:
    value = fixture.workflow(root, version)
    value["runtimeBinding"] = f"{runtime}-so"
    value["runtimeVersion"] = version
    # run_id must arrive with the first payload, including in negative cases.
    value["context"] = {}
    for node in value["nodes"].values():
        node["workflowPhase"] = "01 Subtitle execution"

    if runtime == "dotnet":
        value["expressionBinding"] = {"language": "csharp", "languageVersion": "12",
            "contractId": "loom.expression.csharp", "contractVersion": "1",
            "requiredExpressionCapabilities": [], "compileFeedbackContract": "detailedCompileFeedbackV1"}
        for node in value["nodes"].values():
            if node.get("$kind") == "command":
                node["guardExpression"] = {"kind": "predicate", "source": "true", "resultType": "bool"}
                node["passExpression"] = {"kind": "predicate", "source": "true", "resultType": "bool"}
    # The historical host also ran automatic conditions between external waits.
    nodes = value["nodes"]
    for index, count in PROGRESS.items():
        source = nodes["transition." + fixture.TRANSITIONS[index][0]]
        for tick in range(count):
            state, tid = f"state.route_{index}_{tick}", f"transition.route_{index}_{tick}"
            nodes[state] = {"$kind": "state", "id": state, "name": state, "workflowPhase": "01 Subtitle execution",
                            "groups": [{"id": "group." + tid, "strategy": "firstPass", "transitionIds": [tid]}]}
            nodes[tid] = {"$kind": "expr", "id": tid, "name": tid, "description": "Advance subtitle processing.",
                          "workflowPhase": "01 Subtitle execution", "stepKind": "conditionBranch",
                          "guardExpression": source["guardExpression"], "passExpression": source["passExpression"],
                          "targetNodeId": source["targetNodeId"]}
            source["targetNodeId"] = state
            source = nodes[tid]
    return value


def pending_entry(state: dict[str, Any]) -> tuple[str, str]:
    for group in state.get("activeWaitGroups", []):
        for entry in group.get("entries", []):
            if not entry.get("completed"):
                transition = entry.get("transitionId") or group.get("transitionId")
                if transition and entry.get("waitId"):
                    return transition, entry["waitId"]
    raise ValueError("workflow has no active wait entry")


def pending_ids(state: dict[str, Any]) -> dict[str, str]:
    result = {}
    for group in state.get("activeWaitGroups", []):
        group_transition = group.get("transitionId")
        for entry in group.get("entries", []):
            if not entry.get("completed"):
                transition = entry.get("transitionId") or group_transition
                if transition and entry.get("waitId"):
                    result[transition] = entry["waitId"]
    return result


def invoke(app: Path, args: tuple[str, ...], *, env: dict[str, str], trace: list[dict[str, Any]] | None = None,
           host: str = "unknown", category: str = "probe", files: tuple[Path, ...] = (),
           actions: list[dict[str, Any]] | None = None) -> subprocess.CompletedProcess[bytes]:
    before = file_snapshot(files)
    started = time.perf_counter_ns()
    process = subprocess.run([str(app), *args], capture_output=True, timeout=180, check=False, env={**env, "LOOM_NO_COMPAT_HINT": "1"})
    elapsed = time.perf_counter_ns() - started
    after = file_snapshot(files)
    if trace is not None:
        operation_id = next((args[i + 1] for i, value in enumerate(args[:-1]) if value == "--operation-id"), args[1])
        trace.append(operation_record(
            host=host, operation_id=operation_id, category=category,
            command=[args[0], *args[1:]], exit_code=process.returncode, elapsed_ns=elapsed,
            stdout=process.stdout, stderr=process.stderr, files_before=before, files_after=after,
            actions=actions,
        ))
    return process


def monitored_files(workflow: Path, *extra: Path) -> tuple[Path, ...]:
    return (workflow, Path(str(workflow) + ".events.jsonl"), Path(str(workflow) + ".operations.jsonl"), *extra)


def paired_env(runtime: str) -> dict[str, str]:
    # Runtime dependency paths are supplied by the caller's verified CI environment.
    return dict(os.environ)


def rejection_frame(proc: subprocess.CompletedProcess[bytes], module: str, workflow_path: Path) -> dict[str, Any]:
    frames = decode(proc.stdout, module, proc.returncode, "failed", "resume")
    check(len(frames) == 1 and frames[0]["type"] == "error", "rejection did not return one error frame")
    payload = frames[0]["payload"]
    check(not proc.stderr, "error escaped the SO frame")
    check(payload["run_id"] == "published", "lost run identity on rejection")
    check(payload.get("can_resume") is True and payload.get("fresh_instance_required") is False,
          "rejection did not preserve resumable workflow status")
    check(payload.get("workflow_file") == str(workflow_path), "rejection named another workflow")
    check(payload.get("event_log_file") == str(workflow_path) + ".events.jsonl", "rejection named another event log")
    payload["workflow_file"] = "<workflow>"
    payload["event_log_file"] = "<events>"
    return json.loads(json.dumps(frames[0]).replace(str(workflow_path.parent), "<directory>"))


def run_pair(app: Path, runtime: str, version: str, base: Path) -> dict[str, Any]:
    folder = base / runtime / "valid"
    folder.mkdir(parents=True)
    make_contract(folder)
    graph = workflow_for(folder, runtime, version)
    workflow_path = folder / "run.json"
    workflow_path.write_text(json.dumps(graph, indent=2) + "\n", encoding="utf-8")
    module = "skill"
    env = paired_env(runtime)
    operations: list[dict[str, Any]] = []
    preflights: list[dict[str, Any]] = []
    compile_proc = invoke(app, (module, "compile", "--workflow-file", str(workflow_path)), env=env,
                          trace=operations, host=runtime, category="probe", files=monitored_files(workflow_path))
    check(compile_proc.returncode == 0,
          f"{runtime} compile failed: {compile_proc.stderr.decode(errors='replace')} {compile_proc.stdout.decode(errors='replace')}")
    compile_payload = json.loads(compile_proc.stdout)
    check(compile_payload.get("status") == "succeeded" and compile_payload.get("workflow_json_file"),
          f"{runtime} compile omitted success backup: {compile_payload}")

    context_file = folder / "context.json"
    context_file.write_text(json.dumps({"request_kind": "single", "mode": "cli", "target_language": "zh"}), encoding="utf-8")
    audit_root = folder / "audit"
    run_args = (module, "run", "--workflow-file", str(workflow_path), "--context-file", str(context_file),
                "--operation-id", "start", "--audit-output", str(audit_root))
    started_proc = invoke(app, run_args, env=env, trace=operations, host=runtime, category="normal",
                          files=monitored_files(workflow_path, context_file, audit_root))
    state = json.loads(workflow_path.read_text(encoding="utf-8"))
    state.setdefault("fanoutCancellationSignals", [])
    started_norm = normalize_output(started_proc, module, "run", workflow_path, state, pending_ids(state), runtime, version)
    check(started_proc.returncode == 3, f"{runtime} first handoff did not exit 3")
    outputs = [started_norm]
    previous_proc = started_proc
    operations[-1]["actions"].append(action("read_current_workflow", "derive active waits after run",
                                              source=str(workflow_path), bytes_read=workflow_path.stat().st_size))
    check(started_norm["frames"][-1]["payload"]["required_inputs"][0] == "result", "lost transport input")
    for index, (row, result) in enumerate(zip(fixture.TRANSITIONS, fixture.RESULTS)):
        name, _kind, _out, _target, _required, _bindings, _type = row
        state_bytes = workflow_path.read_bytes()
        state = json.loads(state_bytes)
        state.setdefault("fanoutCancellationSignals", [])
        transition_id, wait_id = pending_entry(state)
        check(transition_id == f"transition.{name}", f"{runtime} reached unexpected transition {transition_id}")
        payload = dict(result)
        if index == 0:
            payload["run_id"] = "published"
        result_file = folder / f"result-{index}.json"
        candidate = {"transition_id": transition_id, "wait_id": wait_id, "payload": payload}
        host_actions = [action("read_current_workflow", "verify instance identity and active wait",
                               source=str(workflow_path), bytes_read=len(state_bytes)),
                        action("select_active_wait", "match transition and wait IDs from current instance",
                               source="activeWaitGroups")]
        preflight_started = time.perf_counter_ns()
        envelope = LoomHandoff.preflight(
            parse_frames(previous_proc.stdout),
            previous_proc.returncode, state, candidate)
        preflight_ns = time.perf_counter_ns() - preflight_started
        preflights.append({"host": runtime, "operation_id": f"resume-{index}", "status": "passed",
                           "latency_ms": preflight_ns / 1_000_000, "submission": envelope})
        host_actions.append(action("preflight_submission", "check returned boundary against current instance",
                                   source="LoomHandoff.preflight"))
        write_started = time.perf_counter_ns()
        result_file.write_text(json.dumps(envelope), encoding="utf-8")
        host_actions.append({**action("write_submission_file", "materialize complete CLI input before submit",
                                      source=str(result_file), bytes_read=result_file.stat().st_size),
                             "latency_ms": (time.perf_counter_ns() - write_started) / 1_000_000})
        args = (module, "resume", "--workflow-file", str(workflow_path), "--result-file", str(result_file),
                "--operation-id", f"resume-{index}", "--audit-output", str(audit_root))
        proc = invoke(app, args, env=env, trace=operations, host=runtime, category="normal",
                      files=monitored_files(workflow_path, result_file, audit_root), actions=host_actions)
        state = json.loads(workflow_path.read_text(encoding="utf-8"))
        state.setdefault("fanoutCancellationSignals", [])
        if proc.returncode not in (0, 3):
            raise ValueError(f"{runtime} resume {index} failed unexpectedly: {proc.stdout.decode(errors='replace')} {proc.stderr.decode(errors='replace')}")
        outputs.append(normalize_output(proc, module, "resume", workflow_path, state, pending_ids(state), runtime, version))
        previous_proc = proc
        operations[-1]["actions"].append(action("read_current_workflow", "verify post-operation state",
                                                  source=str(workflow_path), bytes_read=workflow_path.stat().st_size))
        expected_frames = ["progress"] * PROGRESS.get(index, 0) + (
            ["progress", "result"] if index == 7 else ["boundary"])
        observed = outputs[-1]["frames"]
        check([f["type"] for f in observed] == expected_frames, f"{runtime} wrong step {index} frame order")
        if index < 7:
            evaluation = observed[-1]["payload"]["gate_evaluation"]
            check(evaluation and evaluation["passed"] is True and
                  evaluation["transitionId"] == (f"transition.route_{index}_{PROGRESS[index] - 1}"
                                                if index in PROGRESS else transition_id),
                  f"{runtime} missing or unrelated gate result at step {index}")
        if index == 0:
            after = workflow_path.read_bytes()
            replay = invoke(app, args, env=env, trace=operations, host=runtime, category="replay",
                            files=monitored_files(workflow_path, result_file, audit_root), actions=[action("replay_identical_submission", "verify idempotent same-ID replay", source=str(result_file))])
            replay_norm = normalize_output(replay, module, "resume", workflow_path, state, pending_ids(state), runtime, version)
            check(after == workflow_path.read_bytes(), f"{runtime} replay changed workflow")
            check(same(replay_norm, outputs[-1]) and replay.stdout == proc.stdout, f"{runtime} resume replay output changed")
        if index == 7:
            final = workflow_path.read_bytes()
            replay = invoke(app, args, env=env, trace=operations, host=runtime, category="replay",
                            files=monitored_files(workflow_path, result_file, audit_root), actions=[action("replay_identical_submission", "verify terminal replay", source=str(result_file))])
            replay_norm = normalize_output(replay, module, "resume", workflow_path, state, pending_ids(state), runtime, version)
            check(final == workflow_path.read_bytes(), f"{runtime} final replay changed workflow")
            check(same(replay_norm, outputs[-1]) and replay.stdout == proc.stdout, f"{runtime} final replay output changed")
    final_state = json.loads(workflow_path.read_text(encoding="utf-8"))
    final_state.setdefault("fanoutCancellationSignals", [])
    check(final_state["status"] == "succeeded" and final_state["currentNodeId"] == "state.done", f"{runtime} did not complete")
    check("result" not in final_state["context"] and "gate_outputs_present" not in final_state["context"],
          f"{runtime} leaked transport or internal validation state into context")
    check(final_state["context"].get("final_subtitle_path") == "translated.zh.srt", f"{runtime} final path differs")
    srt_evidence_root = folder / "srt-evidence"
    srt_evidence_root.mkdir()
    source_srt = srt_evidence_root / "source.srt"
    expected_srt = srt_evidence_root / "expected.zh.srt"
    delivered_srt = folder / final_state["context"]["final_subtitle_path"]
    source_srt.write_text(SOURCE_SRT, encoding="utf-8")
    fixed_translation = render_fixed_translation(source_srt.read_text(encoding="utf-8"))
    expected_srt.write_text(fixed_translation, encoding="utf-8")
    # This deterministic fixture materialization occurs only after the workflow's terminal handoff.
    delivered_srt.write_text(fixed_translation, encoding="utf-8")
    srt_validation = validate_srt_translation(source_srt.read_text(encoding="utf-8"),
                                              delivered_srt.read_text(encoding="utf-8"))
    srt_evidence = {**srt_validation, "source_file": str(source_srt), "expected_file": str(expected_srt),
                    "delivered_file": str(delivered_srt), "generated_after_terminal_handoff": True,
                    "model_translation": False}
    execution = final_state.get("executionEvents", [])
    if execution:
        observed_operations = [event.get("operation_id") for event in execution]
        expected_operations = ["start", *(f"resume-{i}" for i in range(8))]
        check(observed_operations == expected_operations,
              f"{runtime} event operation order differs: {observed_operations!r} != {expected_operations!r}")
        check(all((event.get("instance_id"), event.get("case_id"), event.get("run_id")) ==
                  ("published", "subtitle-extractslator", "published") for event in execution),
              f"{runtime} event identity differs")
    else:
        event_file = Path(str(workflow_path) + ".events.jsonl")
        event_rows = [json.loads(line) for line in event_file.read_text(encoding="utf-8").splitlines() if line.strip()]
        check(bool(event_rows) and len(final_state.get("history", [])) >= len(fixture.TRANSITIONS),
              f"{runtime} did not persist workflow history/events")
        check(final_state.get("caseId") == "subtitle-extractslator" and final_state.get("runId") == "published",
              f"{runtime} persisted event identity differs")
    return {"outputs": outputs, "final_status": final_state["status"],
            "final_path": final_state["context"]["final_subtitle_path"], "event_count": len(execution) if execution else len(final_state.get("history", [])),
            "srt_evidence": srt_evidence, "operations": operations, "preflights": preflights}


def rejection_pair(app: Path, runtime: str, version: str, base: Path, kind: str) -> dict[str, Any]:
    folder = base / runtime / "rejections" / kind
    folder.mkdir(parents=True)
    runtime_owner = kind == "runtime-owner"
    make_contract(folder, negative_runtime_owner=runtime_owner)
    graph = workflow_for(folder, runtime, version)

    workflow_path = folder / "run.json"
    workflow_path.write_text(json.dumps(graph, indent=2) + "\n", encoding="utf-8")
    module = "skill"
    env = paired_env(runtime)
    operations: list[dict[str, Any]] = []
    preflights: list[dict[str, Any]] = []
    compile_before = workflow_path.read_bytes()
    compile_proc = invoke(app, (module, "compile", "--workflow-file", str(workflow_path)), env=env,
                          trace=operations, host=runtime, category="probe", files=monitored_files(workflow_path))
    if runtime_owner:
        check(compile_proc.returncode == 2 and compile_proc.stderr == b"",
              f"{runtime}/{kind} compile did not reject runtime-owned projection: "
              f"{compile_proc.stderr.decode(errors='replace')} {compile_proc.stdout.decode(errors='replace')}")
        compile_frames = decode(compile_proc.stdout, module, compile_proc.returncode, "failed", "compile")
        check(len(compile_frames) == 1 and compile_frames[0]["type"] == "error",
              f"{runtime}/{kind} compile rejection did not return one error frame")
        feedback = compile_frames[0]["payload"].get("compile_feedback")
        diagnostics = feedback.get("diagnostics") if isinstance(feedback, dict) else None
        check(isinstance(diagnostics, list) and any(
            isinstance(item, dict) and item.get("code") == "LOOM.CONTEXT.PROJECTION.RUNTIME_OWNED"
            and item.get("severity") == "error" for item in diagnostics),
            f"{runtime}/{kind} compile omitted runtime-owned diagnostic: {compile_frames[0]}")
        check(workflow_path.read_bytes() == compile_before,
              f"{runtime}/{kind} compile rejection mutated workflow")
        payload = compile_frames[0]["payload"]
        rejection = {"type": "error", "status": payload["status"], "instance_id": payload["instance_id"],
                     "diagnostic": payload["diagnostic"], "compile_status": feedback["status"],
                     "errors": sorted(item["code"] for item in diagnostics if item.get("severity") == "error")}
        return {"rejection": rejection, "compile_rejection": compile_frames[0], "recovery_status": "not attempted",
                "recovery_reason": "runtime-owned projection remains invalid; no run or resume was submitted",
                "operations": operations, "preflights": preflights, "preflight_probes": []}
    check(compile_proc.returncode == 0, f"{runtime}/{kind} compile failed: {compile_proc.stderr}")
    context_file = folder / "context.json"
    context_file.write_text(json.dumps({"request_kind": "single", "mode": "cli", "target_language": "zh"}), encoding="utf-8")
    audit_root = folder / "audit"
    started = invoke(app, (module, "run", "--workflow-file", str(workflow_path), "--context-file", str(context_file),
                           "--operation-id", "start", "--audit-output", str(audit_root)), env=env,
                     trace=operations, host=runtime, category="probe", files=monitored_files(workflow_path, context_file, audit_root))
    check(started.returncode == 3, f"{runtime}/{kind} did not reach a valid boundary")
    state = json.loads(workflow_path.read_text(encoding="utf-8"))
    pending_transition, pending_wait = pending_entry(state)
    payload: dict[str, Any] = {"result": {"evidence": "normalize_request.json"},
                               "input_extension": ".srt", "mux_requested": False}
    if kind != "missing-run-id":
        payload["run_id"] = "published"
    if kind == "wrong-boolean":
        payload["result"] = False
    if kind == "null-object":
        payload["result"] = None
    result_file = folder / f"{kind}.json"
    result_file.write_text(json.dumps({"transition_id": pending_transition, "wait_id": pending_wait,
                                       "payload": payload}), encoding="utf-8")
    preflight_probe_started = time.perf_counter_ns()
    try:
        LoomHandoff.preflight(parse_frames(started.stdout), started.returncode, state,
                              {"transition_id": pending_transition, "wait_id": pending_wait, "payload": payload})
    except ValueError as error:
        preflight_probe = {"host": runtime, "probe": kind, "status": "rejected", "error": str(error),
                           "latency_ms": (time.perf_counter_ns() - preflight_probe_started) / 1_000_000}
    else:
        raise ValueError(f"{runtime}/{kind} invalid submission passed handoff preflight")
    before = workflow_path.read_bytes()
    rejected = invoke(app, (module, "resume", "--workflow-file", str(workflow_path), "--result-file", str(result_file),
                            "--operation-id", f"reject-{kind}", "--audit-output", str(audit_root)), env=env,
                      trace=operations, host=runtime, category="probe", files=monitored_files(workflow_path, result_file, audit_root),
                      actions=[action("submit_invalid_probe", f"verify runtime rejection for {kind}", source=str(result_file))])
    frame = rejection_frame(rejected, module, workflow_path)
    code, field, expected, actual = {
        "wrong-boolean": ("CONTEXT_TYPE_MISMATCH", "normalized_request", "object", "boolean"),
        "null-object": ("CONTEXT_TYPE_MISMATCH", "normalized_request", "object", "null"),
        "missing-run-id": ("MISSING_REQUIRED_INPUT", "run_id", "present", "missing"),
    }[kind]
    check(frame["payload"]["diagnostic"] == dict(code=code, field=field, expected=expected, actual=actual),
          f"{runtime}/{kind} wrong diagnostic: {frame}")
    check(workflow_path.read_bytes() == before, f"{runtime}/{kind} rejection mutated workflow")
    if kind != "null-object":
        reason = "rejected snapshot retained for non-mutation evidence"
        return {"rejection": frame, "preflight_rejection": preflight_probe,
                "recovery_status": "not attempted", "recovery_reason": reason,
                "operations": operations, "preflights": preflights, "preflight_probes": [preflight_probe]}
    recovered_state = json.loads(workflow_path.read_text(encoding="utf-8"))
    recovered_transition, recovered_wait = pending_entry(recovered_state)
    valid_payload = dict(fixture.RESULTS[0])
    valid_payload["run_id"] = "published"
    recovery_candidate = {"transition_id": recovered_transition, "wait_id": recovered_wait, "payload": valid_payload}
    # The runtime-owner case is rejected before a wait exists. Exercise an
    # independent live-boundary failure with the otherwise valid recovery data.
    stale = {**recovery_candidate, "wait_id": recovered_wait + "-stale"}
    start_ns = time.perf_counter_ns()
    try:
        LoomHandoff.preflight(parse_frames(started.stdout), started.returncode, recovered_state, stale)
    except ValueError as error:
        check("wait_id is stale" in str(error), f"{runtime}: unexpected stale-wait diagnostic: {error}")
        stale_probe = {"host": runtime, "probe": "stale-wait-id", "status": "rejected",
                       "error": str(error), "latency_ms": (time.perf_counter_ns() - start_ns) / 1_000_000}
    else:
        raise ValueError(f"{runtime}: stale wait accepted before recovery")
    check(json.loads(workflow_path.read_bytes()) == recovered_state, f"{runtime}: preflight mutated state")
    recovery_envelope = LoomHandoff.preflight(
        parse_frames(started.stdout), started.returncode,
        recovered_state, recovery_candidate)
    preflights.append({"host": runtime, "operation_id": f"recover-{kind}", "status": "passed",
                       "submission": recovery_envelope})
    recovery_file = folder / "recovery.json"
    recovery_file.write_text(json.dumps(recovery_envelope), encoding="utf-8")
    recovery = invoke(app, (module, "resume", "--workflow-file", str(workflow_path), "--result-file", str(recovery_file),
                            "--operation-id", f"recover-{kind}", "--audit-output", str(audit_root)), env=env,
                      trace=operations, host=runtime, category="recovery", files=monitored_files(workflow_path, recovery_file, audit_root),
                      actions=[action("recover_after_rejection", "submit a valid payload after non-mutating rejection", source=str(recovery_file))])
    check(recovery.returncode == 3, f"{runtime}/{kind} valid recovery did not reach next boundary")
    check(json.loads(workflow_path.read_text(encoding="utf-8"))["status"] == "waitingExternal",
          f"{runtime}/{kind} recovery did not persist resumable state")
    return {"rejection": frame, "preflight_rejection": preflight_probe,
            "recovery_status": "succeeded", "recovery_exit": recovery.returncode,
            "operations": operations, "preflights": preflights, "preflight_probes": [preflight_probe, stale_probe]}


def instruction_trial() -> dict[str, Any]:
    """Independent skill document sample. No assumption that B04 actually sends these."""
    skill = ROOT / ".agents" / "skills" / "loom-skill-enhancement"
    sources = {"boundary": skill / "SKILL.md",
               "role": skill / "assets/agents/loom-skill-enhancement-workflow-designer.agent.md",
               "approval": skill / "reference/review-and-evidence-contract.md",
               "runtime": skill / "reference/runtime-and-dispatch.md",
               "current": skill / "reference/planning-and-validation.md",
               "execution": skill / "reference/execution-contract.md",
               "migration": skill / "reference/runtime-semantic-migration.md"}
    sources.update({p.name: p for p in (skill / "assets/agents").glob("workflow-designer-*.md")})
    material = {name: path.read_text(encoding="utf-8") for name, path in sources.items() if path.is_file()}
    selected, reason = staged_material_view(
        material, boundary="boundary", role_contract="role", approval="approval",
        stage=["current"], required=[name for name in sources if name != "migration"])
    size = lambda docs: sum(len(value.encode("utf-8")) for value in docs.values())
    return {"scope": "offline designer document sample only", "fallback": reason,
            "full_bytes": size(material), "stage_bytes": size(selected),
            "with_later_migration_read_bytes": size(material), "adopted": False}


def experiment_report(paired: dict[str, Any], *, short_view: bool, staged_reading: bool) -> dict[str, Any]:
    report: dict[str, Any] = {
        "default_frames_changed": False,
        "model_usage": "unobserved; this deterministic harness has no model request boundary",
        "actual_tokens": None,
        "staged_documents": instruction_trial() if staged_reading else None,
        "toggles": {"short_model_view": short_view, "staged_optional_reading": staged_reading},
        "hosts": {},
    }
    for host, result in paired.items():
        frames = [frame for row in result["outputs"] for frame in row["frames"]]
        full_bytes = sum(compact_bytes(frame) for frame in frames)
        candidate_bytes = full_bytes
        fallbacks: list[str] = []
        if short_view:
            candidate_bytes = 0
            for frame in frames:
                view, reason = short_audit_model_view([frame])
                candidate_bytes += compact_bytes(view[0])
                if reason:
                    fallbacks.append(reason)
        trial = report["staged_documents"]
        report["hosts"][host] = {
            "candidate_model_input_frame_bytes": candidate_bytes,
            "reference_frame_bytes": full_bytes,
            "candidate_delta_bytes": full_bytes - candidate_bytes,
            "short_view_fallbacks": fallbacks,
            "staged_reading_result": "offline only" if staged_reading else "not run",
            "staged_reading_reason": "no observed role injection in B04",
            "variants": {mode: {"frame_bytes": count, "document_bytes": docs, "actual_tokens": None}
                         for mode, count, docs in (
                             ("baseline", full_bytes, trial and trial["full_bytes"]),
                             ("view", candidate_bytes, trial and trial["full_bytes"]),
                             ("stage", full_bytes, trial and trial["stage_bytes"]),
                             ("both", candidate_bytes, trial and trial["stage_bytes"]))},
            "candidate_only": True,
        }
    return report

def lifecycle_summary(rejections: dict) -> dict:
    """Keep v1 CLI evidence stable. Recovery measurements are additive."""
    details = {}
    for kind, hosts in rejections.items():
        outcomes = {hosts[host].get("recovery_status", "not attempted") for host in ("dotnet", "rust")}
        check(len(outcomes) == 1, f"{kind} recovery results differ")
        details[kind] = {"frames": "equal", "recovery": outcomes.pop()}
    return {"operations": 9, "normal_operations_per_host": 9, "transition_count": 8,
            "frames": "normalized-and-exact", "valid_pair": "equal",
            "rejections": {kind: "equal" for kind in rejections}, "rejection_details": details}


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--dotnet-apphost", type=Path, required=True)
    parser.add_argument("--rust-apphost", type=Path, required=True)
    parser.add_argument("--artifacts", type=Path, required=True)
    parser.add_argument("--short-model-view", action="store_true",
                        help="measure an opt-in short audit reference without changing CLI output")
    parser.add_argument("--staged-optional-reading", action="store_true",
                        help="exercise staged material selection; full fallback applies without real materials")
    args = parser.parse_args()
    dotnet, rust = args.dotnet_apphost.resolve(strict=True), args.rust_apphost.resolve(strict=True)
    output_root = args.artifacts.resolve()
    output_root.mkdir(parents=True, exist_ok=False)
    versions = {"dotnet": app_version(dotnet, "dotnet"), "rust": app_version(rust, "rust")}
    paired = {runtime: run_pair(app, runtime, versions[runtime], output_root)
              for runtime, app in (("dotnet", dotnet), ("rust", rust))}
    rejection_kinds = ("wrong-boolean", "null-object", "missing-run-id", "runtime-owner")
    rejections = {kind: {runtime: rejection_pair(app, runtime, versions[runtime], output_root, kind)
                         for runtime, app in (("dotnet", dotnet), ("rust", rust))}
                  for kind in rejection_kinds}
    (output_root / "traces.json").write_text(json.dumps(paired, indent=2), encoding="utf-8")
    check(same(paired["dotnet"]["outputs"], paired["rust"]["outputs"]),
          f"subtitle output frames differ, see the comparison traces under {output_root}")
    for kind, values in rejections.items():
        check(same(values["dotnet"]["rejection"], values["rust"]["rejection"]), f"{kind} rejection frames differ: {values}")
    operations = [row for result in paired.values() for row in result["operations"]]
    operations.extend(row for host_values in rejections.values() for result in host_values.values() for row in result["operations"])
    preflights = [row for result in paired.values() for row in result["preflights"]]
    preflights.extend(row for host_values in rejections.values() for result in host_values.values() for row in result["preflights"])
    preflights.extend(row for host_values in rejections.values() for result in host_values.values() for row in result["preflight_probes"])
    experiment = experiment_report(paired, short_view=args.short_model_view, staged_reading=args.staged_optional_reading)
    (output_root / "host-operations.jsonl").write_text("".join(json.dumps(row, ensure_ascii=False) + "\n" for row in operations), encoding="utf-8")
    (output_root / "preflight.jsonl").write_text("".join(json.dumps(row, ensure_ascii=False) + "\n" for row in preflights), encoding="utf-8")
    (output_root / "experiments.json").write_text(json.dumps(experiment, indent=2) + "\n", encoding="utf-8")
    report = {"versions": versions, **lifecycle_summary(rejections),
              "host_operation_categories": aggregate_operations(operations),
              "preflight_count": sum(row.get("status") == "passed" for row in preflights),
              "preflight_rejection_count": sum(row.get("status") == "rejected" for row in preflights),
              "model_input_tokens": None,
              "model_usage": "unobserved; no model boundary in harness",
              "subtitle_evidence": {"fixture": str((RUST_TESTS / "subtitle_smoke.py").relative_to(ROOT)),
                  "fixture_sha256": hashlib.sha256((RUST_TESTS / "subtitle_smoke.py").read_bytes()).hexdigest(),
                  "real_b04_source_and_translation_srt_supplied": False,
                  "per_host_fixed_two_cue_srt_evidence": {host: result["srt_evidence"] for host, result in paired.items()},
                  "timing_translation_quality_validation": "synthetic fixed text and timecode checks only; no real B04 or model quality claim"},
              "experiments": str(output_root / "experiments.json"),
              "comparison_markdown": str(output_root / "comparison.md"),
              "host_operations": str(output_root / "host-operations.jsonl"),
              "preflights": str(output_root / "preflight.jsonl"), "artifacts": str(output_root)}
    (output_root / "comparison.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    category_lines = [f"- `{name}`: {row['operation_count']} calls, {row['elapsed_ms']:.3f} ms observed total, "
                      f"{row['stdout_bytes']} stdout bytes, {row['frame_count']} frames."
                      for name, row in sorted(report["host_operation_categories"].items())]
    markdown = "\n".join([
        "# Subtitle host measurement",
        "",
        "This is one deterministic B04b harness run per host. It is not a repeated latency benchmark.",
        "No real model request boundary or token accounting is present in this harness.",
        "",
        f"Host versions: .NET `{versions['dotnet']}`, Rust `{versions['rust']}`.",
        f"Preflight: {report['preflight_count']} valid submissions accepted; {report['preflight_rejection_count']} invalid probes rejected.",
        "",
        "## Recorded CLI categories",
        "",
        *category_lines,
        "",
        "## Evidence and limits",
        "",
        f"- Per-operation command, latency, file sizes, stdout/stderr bytes, frame counts, and host actions: `{output_root / 'host-operations.jsonl'}`.",
        f"- Preflight passes and errors are separate records: `{output_root / 'preflight.jsonl'}`.",
        f"- Opt-in model-view/staged-reading candidate analysis: `{output_root / 'experiments.json'}`. Default frames are unchanged.",
        "- Both hosts use two synthetic cues with fixed translations and timing. Model translation quality remains unmeasured.",
        "- Model input, model latency, and actual tokens are unknown. Candidate frame byte deltas are not token savings.",
        "",
    ])
    (output_root / "comparison.md").write_text(markdown, encoding="utf-8")
    print(json.dumps(report, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
