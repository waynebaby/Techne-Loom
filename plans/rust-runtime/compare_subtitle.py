"""Compare published eight-transition SO output behavior across .NET and Rust hosts."""
from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[2]
RUST_TESTS = ROOT / "tests" / "rust"
PLAN = Path(__file__).resolve().parent
sys.path.insert(0, str(RUST_TESTS))
sys.path.insert(0, str(PLAN))

import subtitle_smoke as fixture  # noqa: E402
from cli_output import check, decode, normalize_output, same  # noqa: E402
from compare_mcp import capture as capture_mcp  # noqa: E402


def app_version(app: Path, runtime: str) -> str:
    if runtime == "dotnet":
        # X04's versioned MCP handshake is the repository's existing .NET version probe.
        return capture_mcp(app, "X04")[2]["version"]
    proc = subprocess.run([str(app), "--version"], capture_output=True, text=True, timeout=15, check=False)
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


def invoke(app: Path, args: tuple[str, ...], *, env: dict[str, str]) -> subprocess.CompletedProcess[bytes]:
    return subprocess.run([str(app), *args], capture_output=True, timeout=30, check=False, env=env)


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
    compile_proc = invoke(app, (module, "compile", "--workflow-file", str(workflow_path)), env=env)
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
    started_proc = invoke(app, run_args, env=env)
    state = json.loads(workflow_path.read_text(encoding="utf-8"))
    state.setdefault("fanoutCancellationSignals", [])
    started_norm = normalize_output(started_proc, module, "run", workflow_path, state, pending_ids(state), runtime, version)
    check(started_proc.returncode == 3, f"{runtime} first handoff did not exit 3")
    outputs = [started_norm]
    check(started_norm["frames"][-1]["payload"]["required_inputs"][0] == "result", "lost transport input")
    for index, (row, result) in enumerate(zip(fixture.TRANSITIONS, fixture.RESULTS)):
        name, _kind, _out, _target, _required, _bindings, _type = row
        state = json.loads(workflow_path.read_text(encoding="utf-8"))
        state.setdefault("fanoutCancellationSignals", [])
        transition_id, wait_id = pending_entry(state)
        check(transition_id == f"transition.{name}", f"{runtime} reached unexpected transition {transition_id}")
        payload = dict(result)
        if index == 0:
            payload["run_id"] = "published"
        result_file = folder / f"result-{index}.json"
        result_file.write_text(json.dumps({"transition_id": transition_id, "wait_id": wait_id,
                                           "payload": payload}), encoding="utf-8")
        args = (module, "resume", "--workflow-file", str(workflow_path), "--result-file", str(result_file),
                "--operation-id", f"resume-{index}", "--audit-output", str(audit_root))
        proc = invoke(app, args, env=env)
        state = json.loads(workflow_path.read_text(encoding="utf-8"))
        state.setdefault("fanoutCancellationSignals", [])
        if proc.returncode not in (0, 3):
            raise ValueError(f"{runtime} resume {index} failed unexpectedly: {proc.stdout.decode(errors='replace')} {proc.stderr.decode(errors='replace')}")
        outputs.append(normalize_output(proc, module, "resume", workflow_path, state, pending_ids(state), runtime, version))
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
            replay = invoke(app, args, env=env)
            replay_norm = normalize_output(replay, module, "resume", workflow_path, state, pending_ids(state), runtime, version)
            check(after == workflow_path.read_bytes(), f"{runtime} replay changed workflow")
            check(same(replay_norm, outputs[-1]) and replay.stdout == proc.stdout, f"{runtime} resume replay output changed")
        if index == 7:
            final = workflow_path.read_bytes()
            replay = invoke(app, args, env=env)
            replay_norm = normalize_output(replay, module, "resume", workflow_path, state, pending_ids(state), runtime, version)
            check(final == workflow_path.read_bytes(), f"{runtime} final replay changed workflow")
            check(same(replay_norm, outputs[-1]) and replay.stdout == proc.stdout, f"{runtime} final replay output changed")
    final_state = json.loads(workflow_path.read_text(encoding="utf-8"))
    final_state.setdefault("fanoutCancellationSignals", [])
    check(final_state["status"] == "succeeded" and final_state["currentNodeId"] == "state.done", f"{runtime} did not complete")
    check("result" not in final_state["context"] and "gate_outputs_present" not in final_state["context"],
          f"{runtime} leaked transport or internal validation state into context")
    check(final_state["context"].get("final_subtitle_path") == "translated.zh.srt", f"{runtime} final path differs")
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
            "final_path": final_state["context"]["final_subtitle_path"], "event_count": len(execution) if execution else len(final_state.get("history", []))}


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
    compile_proc = invoke(app, (module, "compile", "--workflow-file", str(workflow_path)), env=env)
    check(compile_proc.returncode == 0, f"{runtime}/{kind} compile failed: {compile_proc.stderr}")
    context_file = folder / "context.json"
    context_file.write_text(json.dumps({"request_kind": "single", "mode": "cli", "target_language": "zh"}), encoding="utf-8")
    audit_root = folder / "audit"
    started = invoke(app, (module, "run", "--workflow-file", str(workflow_path), "--context-file", str(context_file),
                           "--operation-id", "start", "--audit-output", str(audit_root)), env=env)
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
    before = workflow_path.read_bytes()
    rejected = invoke(app, (module, "resume", "--workflow-file", str(workflow_path), "--result-file", str(result_file),
                            "--operation-id", f"reject-{kind}", "--audit-output", str(audit_root)), env=env)
    frame = rejection_frame(rejected, module, workflow_path)
    code, field, expected, actual = {
        "wrong-boolean": ("CONTEXT_TYPE_MISMATCH", "normalized_request", "object", "boolean"),
        "null-object": ("CONTEXT_TYPE_MISMATCH", "normalized_request", "object", "null"),
        "missing-run-id": ("MISSING_REQUIRED_INPUT", "run_id", "present", "missing"),
        "runtime-owner": ("RUNTIME_OWNED_FIELD", "normalized_request", "runtime", "external")
    }[kind]
    check(frame["payload"]["diagnostic"] == dict(code=code, field=field, expected=expected, actual=actual),
          f"{runtime}/{kind} wrong diagnostic: {frame}")
    check(workflow_path.read_bytes() == before, f"{runtime}/{kind} rejection mutated workflow")
    return frame

def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--dotnet-apphost", type=Path, required=True)
    parser.add_argument("--rust-apphost", type=Path, required=True)
    parser.add_argument("--artifacts", type=Path, required=True)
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
        check(same(values["dotnet"], values["rust"]), f"{kind} rejection frames differ: {values}")
    report = {"versions": versions, "operations": 9, "transition_count": 8,
              "frames": "normalized-and-exact", "valid_pair": "equal", "rejections": {kind: "equal" for kind in rejection_kinds}, "artifacts": str(output_root)}
    (output_root / "comparison.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(report, indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
