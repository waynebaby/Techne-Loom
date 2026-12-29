#!/usr/bin/env python3
"""Compare real Lua decisions and installed CLI output on the current RID."""
from __future__ import annotations

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "plans" / "rust-runtime"))
from cli_output import check, check_replay, decode, normalize_output, same
from compare_installed_cli import identity
from compare_workflows import CONTRACT_PATH, CONTRACT_ROOT, check_events, make_transition, make_workflow, normalize


def capture(app, runtime, version, module, root):
    root.mkdir()
    env = dict(os.environ, TMPDIR=str(root), TEMP=str(root), TMP=str(root))
    (root / CONTRACT_PATH).write_bytes((CONTRACT_ROOT / CONTRACT_PATH).read_bytes())
    path = root / "flow.json"
    binding = runtime + ("-ao" if module == "agent" else "-so")

    def invoke(*arguments, code=0):
        result = subprocess.run([app, module, *arguments], cwd=root, env=env, capture_output=True, timeout=90)
        check(result.returncode == code, f"{binding} {arguments}: {result.returncode} != {code}\n"
              f"{result.stdout.decode('utf-8', 'replace')}\n{result.stderr.decode('utf-8', 'replace')}")
        return result

    # Both candidates use the same Lua builder, predicates and verified catalog.
    steps = [make_transition("rust", tid, f"result.{tid}.value") for tid in ("first", "second")]
    steps[0]["guardExpression"]["source"] = "return (ctx:has('value') and ctx:bool('value')) == true"
    for step in steps:
        step["passExpression"]["source"] = "return (ctx:get('value') == 'false') == true"
    workflow = make_workflow("rust", module, "typed", "firstPass", steps, version=version, contract_root=root)
    workflow["runtimeBinding"] = binding
    workflow["context"] = {"value": "false"}
    workflow["expressionBinding"]["requiredExpressionCapabilities"] = [
        "loom.expression.context.has", "loom.expression.context.get"
    ]
    request = dict(runtimeBinding=binding, runtimeVersion=version, options=dict(workflow=workflow),
                   scriptBinding=dict(language="lua", languageVersion="5.4",
                                      contractId="loom.workflow-script", contractVersion="1"))
    (root / "build.lua").write_text("local function Build(input) return input.options.workflow end\n", encoding="utf-8")

    def build(predicate, code):
        steps[1]["guardExpression"]["source"] = predicate
        (root / "input.json").write_text(json.dumps(request), encoding="utf-8")
        return invoke("--workflow-script", "--mode", "build", "--script-file", "build.lua",
                      "--input-file", "input.json", "--output-file", path, code=code)

    for invalid in ("return (ctx:get('value') and true) == true", "return ctx:bool('value')"):
        failed = build(invalid, 2)
        payload = decode(failed.stdout, module, failed.returncode, "failed", "build")[0]["payload"]
        check(not path.exists() and payload["diagnostic"]["code"] == "COMMAND_FAILED"
              and "LOOM.LUA.EXPR.TYPE_MISMATCH" in payload["message"] and "second" in payload["message"]
              and "C#" not in payload["message"],
              f"{binding} accepted or misdiagnosed {invalid!r}: {payload}")

    receipt = json.loads(build("return (not ctx:has('value') or ctx:bool('value')) == false", 0).stdout)
    check(receipt["status"] == "succeeded" and receipt["runtime_binding"] == binding
          and receipt["model_validation"] == receipt["compile_validation"] == "passed"
          and Path(receipt["output_file"]) == path, f"{binding} invalid build receipt")
    initial = path.read_bytes()
    state = json.loads(initial)
    check(state["runtimeBinding"] == binding and state["runtimeVersion"] == version
          and state["expressionBinding"]["language"] == "lua", f"{binding} workflow identity mismatch")
    compiled = invoke("compile", "--workflow-file", path)
    report = json.loads(compiled.stdout)
    backup = Path(report["workflow_json_file"]).resolve(strict=True)
    check(report["status"] == "succeeded" and path.read_bytes() == initial and backup != path
          and backup.parent == Path(report["compile_audit_path"]).resolve(strict=True)
          and report["workflow_json_bytes"] == backup.stat().st_size
          and json.loads(backup.read_bytes())["instanceId"] == state["instanceId"]
          and compiled.stderr.decode().splitlines() == [f"Validation artifacts: {report['compile_audit_path']}"],
          f"{binding} invalid compile receipt or mutated input")

    ids, trace = {}, []
    for action, status in (("run", "waitingExternal"), ("status", "waitingExternal"),
                           ("resume", "succeeded"), ("status", "succeeded")):
        before = path.read_bytes()
        args = [action, "--workflow-file", path]
        if action != "status":
            op = f"typed-{action}"
            audit = root / op
            args.extend(["--operation-id", op])
            if module == "skill" or runtime == "rust":
                args.extend(["--audit-output", audit])
        if action == "resume":
            result = dict(wait_id=ids["second"], transition_id="second", payload={"value": "accepted"})
            (root / "result.json").write_text(json.dumps(result), encoding="utf-8")
            args.extend(["--result-file", "result.json"])
        proc = invoke(*args, code=3 if action == "run" else 0)
        after = path.read_bytes()
        prior, state = state, json.loads(after)
        if action == "status":
            check(before == after, f"{binding} status mutated workflow")
        else:
            check_events(path, state, audit, runtime, module, op, prior["status"])
        snapshot = normalize(state, ids)
        check(snapshot["status"] == status, f"{binding} {action} wrong status: {snapshot}")
        if status == "waitingExternal":
            check(snapshot["pending"] == ["second"] and snapshot["context"] == {"value": "false"},
                  f"{binding} did not skip false guard: {snapshot}")
        else:
            check(not snapshot["pending"] and snapshot["node"] == "state.end"
                  and snapshot["context"] == {"value": "false", "result": {"second": {"value": "accepted"}}},
                  f"{binding} did not publish the resumed result: {snapshot}")
        output = normalize_output(proc, module, action, path, state, ids, runtime, version)
        trace.append(dict(action=action, state=snapshot, output=output))
        if action == "resume" and module == "skill":
            replay = invoke(*args)
            check_replay(proc.stdout, replay.stdout)
            check(not replay.stderr and path.read_bytes() == after, f"{binding} replay changed state or stderr")
    return trace


def main(dotnet, rust, version):
    apps = {"dotnet": Path(dotnet).resolve(strict=True), "rust": Path(rust).resolve(strict=True)}
    for runtime, app in apps.items():
        check(identity(app, runtime, version) == version, f"{runtime} package version is not {version}")
    with tempfile.TemporaryDirectory(prefix="loom pair ") as folder:
        for module in ("agent", "skill"):
            traces = [capture(app, runtime, version, module, Path(folder).resolve() / f"{module}-{runtime}")
                      for runtime, app in apps.items()]
            for left, right in zip(*traces, strict=True):
                check(same(left, right), f"{module} {left['action']} differs\n.NET: {left}\nRust: {right}")
            print(f"{module} .NET + Rust {version}: Lua rejection, build, compile, run, status and resume passed",
                  flush=True)


if __name__ == "__main__":
    main(*sys.argv[1:])
