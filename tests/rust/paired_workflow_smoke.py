#!/usr/bin/env python3
"""Compare real Lua decisions and installed CLI output on the current RID."""
from __future__ import annotations

from dataclasses import dataclass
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


TYPE_ERROR = "LOOM.LUA.EXPR.TYPE_MISMATCH"
MISSING_FIELD = "LOOM.LUA.CONTEXT.FIELD_UNDECLARED"


@dataclass(frozen=True)
class Scenario:
    name: str
    fields: dict
    guard: str
    passed: str
    reads: dict
    invalid: tuple


SIGNED_FALSE = Scenario(
    "signed_false_guard", {},
    "return (not ctx:has('value') or ctx:bool('value')) == false",
    "return (ctx:get('value') == 'false') == true",
    {"value": [("guard", "presence"), ("guard", "bool"), ("succeed", "string")]},
    (
        ("implicit_text_guard", "guardExpression", "return (ctx:get('value') and true) == true", TYPE_ERROR),
        ("unsigned_boolean_guard", "guardExpression", "return ctx:bool('value')", TYPE_ERROR),
        ("undeclared_guard_field", "guardExpression", "return (ctx:has('absent')) == true", MISSING_FIELD),
    ),
)

TYPED_RESUME = Scenario(
    "typed_resume_projection",
    {"mirror": ("string", "false"), "amount": ("string", "42"), "items": ("array", ["alpha", "beta"]),
     "confirmed": ("boolean", True), "count": ("integer", 42)},
    "return (ctx:nonblank('value') and ctx:text('value') == ctx:text('mirror') "
    "and ctx:integer('amount') > 3 and ctx:list('items') ~= nil) == true",
    "return (ctx:get('result.second.value') == 'accepted' and ctx:get('confirmed') == true "
    "and ctx:get('count') > 2) == true",
    {"amount": [("guard", "long")], "confirmed": [("succeed", "bool")], "count": [("succeed", "long")],
     "items": [("guard", "IReadOnlyList<string>")], "mirror": [("guard", "string")],
     "result.second.value": [("succeed", "string")], "value": [("guard", "nonblank"), ("guard", "string")]},
    (
        ("list_as_boolean_pass", "passExpression", "return (ctx:list('items')) == true", TYPE_ERROR),
        ("boolean_against_text_pass", "passExpression", "return (ctx:get('value') == false) == true", TYPE_ERROR),
    ),
)


NUMERIC_GUARD = Scenario(
    "numeric_guard_native_boolean_pass", {"threshold": ("string", "10"), "enabled": ("boolean", False)},
    "return (ctx:integer('threshold') > 9) == true",
    "return (ctx:get('enabled') == false) == true",
    {"enabled": [("succeed", "bool")], "threshold": [("guard", "long")]},
    (
        ("undeclared_typed_guard", "guardExpression", "return (ctx:bool('absent')) == true", MISSING_FIELD),
        ("undeclared_list_pass", "passExpression", "return (ctx:list('absent') ~= nil) == true", MISSING_FIELD),
    ),
)

LITERAL_PATHS = Scenario(
    "long_string_paths_on_resume", {},
    "-- ctx:get('absent')\nreturn (ctx:get([=[value]=]) == 'false') == true",
    "return (ctx:get([=[result.second.value]=]) == 'accepted') == true",
    {"value": [("guard", "string")], "result.second.value": [("succeed", "string")]},
    (
        ("undeclared_literal_pass", "passExpression", "return (ctx:get([=[absent]=]) == 'x') == true", MISSING_FIELD),
    ),
)


def verify_boundary_consumers(output, scenario):
    fields = output["frames"][-1]["payload"]["context_fields"]
    observed = [(field["path"], field["consumer_expressions"]) for field in fields
                if field["consumer_expressions"]]
    expected = [(key, [dict(location=f"transition:second/{part}Expression", read_as=mode,
                            source=scenario.guard if part == "guard" else scenario.passed)
                       for part, mode in reads]) for key, reads in sorted(scenario.reads.items())]
    check(same(observed, expected), f"{scenario.name} consumer metadata: {observed} != {expected}")


def capture(app, runtime, version, module, root, scenario):
    root.mkdir()
    env = dict(os.environ, TMPDIR=str(root), TEMP=str(root), TMP=str(root))
    contract = json.loads((CONTRACT_ROOT / CONTRACT_PATH).read_bytes())
    for key, (kind, _) in scenario.fields.items():
        field = dict(path=key, type=kind, nullable=False, owner="caller", description=key)
        if kind == "array":
            field["itemType"] = "string"
        contract["context_fields"]["fields"].append(field)
    (root / CONTRACT_PATH).write_text(json.dumps(contract), encoding="utf-8")
    path = root / "flow.json"
    binding = runtime + ("-ao" if module == "agent" else "-so")

    def invoke(*arguments, code=0):
        result = subprocess.run([app, module, *arguments], cwd=root, env={**env, "LOOM_NO_COMPAT_HINT": "1"}, capture_output=True, timeout=90)
        check(result.returncode == code, f"{binding} {arguments}: {result.returncode} != {code}\n"
              f"{result.stdout.decode('utf-8', 'replace')}\n{result.stderr.decode('utf-8', 'replace')}")
        return result

    # Both candidates use the same Lua builder, predicates and verified catalog.
    steps = [make_transition("rust", tid, f"result.{tid}.value") for tid in ("first", "second")]
    steps[0]["guardExpression"]["source"] = "return (ctx:has('value') and ctx:bool('value')) == true"
    for step in steps:
        step["passExpression"]["source"] = "return (ctx:get('value') == 'false') == true"
    steps[1]["guardExpression"]["source"] = scenario.guard
    steps[1]["passExpression"]["source"] = scenario.passed
    workflow = make_workflow("rust", module, "typed", "firstPass", steps, version=version, contract_root=root)
    workflow["runtimeBinding"] = binding
    context = {"value": "false", **{key: value for key, (_, value) in scenario.fields.items()}}
    workflow["context"] = context
    workflow["expressionBinding"]["requiredExpressionCapabilities"] = [
        "loom.expression.context.has", "loom.expression.context.get"
    ]
    request = dict(runtimeBinding=binding, runtimeVersion=version, options=dict(workflow=workflow),
                   scriptBinding=dict(language="lua", languageVersion="5.4",
                                      contractId="loom.workflow-script", contractVersion="1"))
    (root / "build.lua").write_text("local function Build(input) return input.options.workflow end\n", encoding="utf-8")

    def build(code):
        (root / "input.json").write_text(json.dumps(request), encoding="utf-8")
        return invoke("--workflow-script", "--mode", "build", "--script-file", "build.lua",
                      "--input-file", "input.json", "--output-file", path, code=code)

    for name, field, invalid, diagnostic in scenario.invalid:
        predicate = steps[1][field]
        original = predicate["source"]
        predicate["source"] = invalid
        failed = build(2)
        predicate["source"] = original
        payload = decode(failed.stdout, module, failed.returncode, "failed", "build")[0]["payload"]
        message = payload["message"]
        check(not path.exists() and payload["diagnostic"]["code"] == "COMMAND_FAILED"
              and message.count(diagnostic) == 1 and "second" in message and field in message
              and "C#" not in message, f"{binding} {name} incorrectly admitted or diagnosed: {payload}")

    receipt = json.loads(build(0).stdout)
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
            check(snapshot["pending"] == ["second"] and same(snapshot["context"], context),
                  f"{binding} did not skip false guard: {snapshot}")
        else:
            check(not snapshot["pending"] and snapshot["node"] == "state.end"
                  and same(snapshot["context"], {**context, "result": {"second": {"value": "accepted"}}}),
                  f"{binding} did not publish the resumed result: {snapshot}")
        output = normalize_output(proc, module, action, path, state, ids, runtime, version)
        if action == "run" or action == "status" and module == "agent" and status == "waitingExternal":
            verify_boundary_consumers(output, scenario)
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
            for scenario in (SIGNED_FALSE, TYPED_RESUME, NUMERIC_GUARD, LITERAL_PATHS):
                label = f"{module} {scenario.name}"
                traces = [capture(app, runtime, version, module,
                                  Path(folder).resolve() / f"{module}-{runtime}-{scenario.name}", scenario)
                          for runtime, app in apps.items()]
                for left, right in zip(*traces, strict=True):
                    check(same(left, right), f"{label} {left['action']} differs\n.NET: {left}\nRust: {right}")
                print(f"{label} .NET + Rust {version}: build, compile, run, metadata, status and resume passed. "
                      f"Rejected {', '.join(case[0] for case in scenario.invalid)}.", flush=True)


if __name__ == "__main__":
    main(*sys.argv[1:])
