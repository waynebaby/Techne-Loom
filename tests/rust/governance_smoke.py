"""Prove first-arrival gate checks through the installed Skill CLI and audit files."""
import json
from pathlib import Path
import os
import subprocess
import sys
import tempfile

VALUE = "probe.value"
GATE = "gate.value"
YES = {"source": "return (true) == true"}


def graph(root, version, template, case):
    nodes = {}

    def state(name, phase, *ids):
        groups = [dict(id="g." + name, strategy="firstPass", transitionIds=ids)] if ids else []
        nodes[name] = {"$kind": "state", "id": name, "name": name, "workflowPhase": phase,
                       "groups": groups, "waitBehavior": "blockUntilComplete"}

    def edge(name, target, kind, **attrs):
        nodes[name] = {"$kind": "expr" if kind == "conditionBranch" else "command", "id": name,
                       "name": name, "targetNodeId": target, "guardExpression": YES,
                       "passExpression": YES, "stepKind": kind, **attrs}

    def write(name, target):
        edge(name, target, "stateUpdate", outputPath=VALUE, publishesOutputFamilies=[VALUE],
             command=dict(kind="nativeCode", name="state.update", parameters=dict(updates={VALUE: "prior"})))

    state("start", "Intake", "t.seed")
    state("done", "Done")
    consumer = "t.second" if case == "positive" else "t.consume"
    edge(consumer, "done", "conditionBranch", satisfiesGateIds=[GATE], terminalRoutes=["complete"])
    if case in ("positive", "overwritten", "split", "both", "late", "unknown"):
        if case == "unknown":
            nodes[consumer]["satisfiesGateIds"] = ["unknown"]
        write("t.seed", "check")
        state("check", "Assessment", consumer)
        if case in ("split", "both"):
            state("start", "Intake", "t.seed", "t.alternative")
            if case == "both":
                write("t.alternative", "check")
            else:
                edge("t.alternative", "check", "conditionBranch")
        if case == "late":
            state("start", "Intake", consumer)
            nodes[consumer]["targetNodeId"] = "check"
            nodes[consumer].pop("terminalRoutes")
            state("check", "Assessment", "t.seed")
            nodes["t.seed"].update(targetNodeId="done", terminalRoutes=["complete"], satisfiesGateIds=[GATE])
        if case == "overwritten":
            nodes["t.seed"]["targetNodeId"] = "reset"
            state("reset", "Assessment", "t.reset")
            edge("t.reset", "check", "toolCall", outputPath=VALUE, command=dict(kind="tool", name="noop"))
    else:
        edge("t.seed", "choose", "waitResume", outputPath="probe.counter",
             command=dict(kind="tool", name="synthetic.route", parameters=dict(
                 resumeOutputKey="counter", projectionMode="canonical")))
        if case == "oneBranch":
            state("choose", "Assessment", "t.write", consumer)
            write("t.write", "choose")
            nodes["t.write"]["guardExpression"] = {"source": 'return (ctx:get("probe.counter") == 1) == true'}
        else:
            state("choose", "Assessment", "t.write")
            state("check", "Assessment", consumer)
            edge("t.write", "check", "toolCall", publishesOutputFamilies=[VALUE],
                 command=dict(kind="tool", name="noop", parameters={}))
    gate = dict(description="Synthetic producer-before-consumer check", instanceBinding="current_workflow_instance",
                requiredMachineReadableOutputFamilies=[VALUE], requiredOutputFamilies=[VALUE],
                valueSemantics={VALUE: "nonEmptyString"},
                passExpression=dict(kind="predicate", resultType="bool",
                                    source='return (ctx:has("probe.value") and ctx:get("probe.value") == "prior") == true'))
    return dict(instanceId="probe", ownerSkillSlug="synthetic-owner", caseId="probe", runId="run",
                templateKind=template, taskType="skill_enhancement", workflowKind="target_skill_enhancement",
                runtimeVersion=version, runtimeBinding="rust-so", startNodeId="start", endNodeId="done",
                currentNodeId="start", status="readyToStart", history=[], activeWaitGroups=[], context={}, nodes=nodes,
                expressionBinding=dict(language="lua", languageVersion="5.4", contractId="loom.expression.lua",
                                       contractVersion="1"),
                contractBinding=dict(assetRootPath=str(root), format="json", path="contract.json"),
                validation=dict(gates={GATE: gate}, routes={"complete": dict(requiredTerminalGateIds=[GATE])}))


def probe(root, app, version, template, case):
    root.mkdir(parents=True)
    catalog = [dict(path=k, description=k, type=t, owner="agent", nullable=False)
               for k, t in [(VALUE, "string"), ("probe.counter", "integer")]]
    contract = dict(name="synthetic-owner", inputs={}, outputs={}, default_assumptions={},
                    context_fields=dict(schemaVersion="loom.context-fields.v1", fields=catalog))
    (root / "contract.json").write_text(json.dumps(contract), encoding="utf-8")
    flow = graph(root, version, template, case)
    request = dict(runtimeBinding="rust-so", runtimeVersion=version, options=dict(workflow=flow),
                   scriptBinding=dict(language="lua", languageVersion="5.4",
                                      contractId="loom.workflow-script", contractVersion="1"))
    (root / "input.json").write_text(json.dumps(request), encoding="utf-8")
    (root / "build.lua").write_text("local function Build(input) return input.options.workflow end\n", encoding="utf-8")
    path = root / "synthetic-owner--probe.json"

    def invoke(*args):
        return subprocess.run([app, "skill", *args], env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"}, cwd=root, capture_output=True, text=True, encoding="utf-8")

    build = invoke("--workflow-script", "--mode", "build", "--script-file", "build.lua",
                   "--input-file", "input.json", "--output-file", path)
    valid = case in ("positive", "both")
    expected = 0 if valid else 2
    assert build.returncode == expected and path.exists() == valid, (case, build.stdout, build.stderr)
    if not path.exists():
        assert "Dataflow validation failed" in build.stdout, (case, build.stdout)
        # Exercise direct compile independently, even when the authoring boundary refused the graph.
        path.write_text(json.dumps(flow), encoding="utf-8")
    audit = root / "audit"
    result = invoke("compile", "--workflow-file", path, "--audit-output", audit)
    assert result.returncode == expected, (case, result.stdout, result.stderr)
    report_path, = audit.rglob("workflow.dataflow.json")
    report = json.loads(report_path.read_bytes())
    rows = {row["transitionId"]: row for row in report["transitions"]}
    assert report["gateRequiredOutputFamilies"] == {GATE: [VALUE]}, report
    assert report["isResolved"] is valid and bool(report["issues"]) != valid, report
    if valid:
        step = rows["t.seed"]
        assert step["emitterKind"] == "literalWriter" and step["updatesKeys"] == [VALUE], step
        assert step["producedContextPaths"] == [VALUE], step
        reader = rows["t.second" if case == "positive" else "t.consume"]
        assert reader["producedContextPaths"] == [] and reader["unresolvedOutputFamilies"] == [], reader
        assert reader["satisfiedGateIds"] == [GATE] and reader["routeNames"] == ["complete"], reader
        assert json.loads(report_path.with_name("workflow.analysis.json").read_bytes())["dataflow"] == report
        run = invoke("run", "--workflow-file", path, "--audit-output", root / "execution")
        saved = json.loads(path.read_bytes())
        assert run.returncode == 0 and saved["status"] == "succeeded", (run.stdout, run.stderr)
        assert saved["lastGateEvaluation"]["passed"] and saved["lastGateEvaluation"]["gateId"] == GATE
    else:
        assert not report_path.with_name("workflow.html").exists()
        feedback = json.loads(report_path.with_name("workflow.compile-feedback.json").read_bytes())
        assert feedback["diagnostics"][0]["phase"] == "dataflow", feedback
        if case == "unproduced":
            assert rows["t.write"]["emitterKind"] == "knownNull"
            assert rows["t.write"]["unresolvedOutputFamilies"] == [VALUE]
            assert rows["t.write"]["producedContextPaths"] == []
        if case != "unknown":
            assert rows["t.consume"]["unresolvedOutputFamilies"] == [VALUE]
            assert any(i["transitionId"] == "t.consume" and i["gateId"] == GATE and i["outputFamily"] == VALUE
                       for i in report["issues"]), report
    print(f"{template} {case} build={build.returncode} compile={result.returncode} resolved={valid}")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        for template in ("so-governed-target-skill", "schema-demo"):
            for case in ("positive", "oneBranch", "unproduced", "split", "both", "late", "overwritten", "unknown"):
                probe(Path(tmp) / template / case, Path(sys.argv[1]).resolve(), sys.argv[2], template, case)
