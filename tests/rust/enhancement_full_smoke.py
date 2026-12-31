"""Run the full, unmodified enhancement graph using a Rust package in an isolated test directory.

Synthetic role results and test feedback exercise routing only. Never send these
inputs to an installed skill, an existing workflow or a real approval session.
"""
import hashlib
import json
from pathlib import Path
import shutil
import os
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
from LoomMcpSession import McpSession
from skill_template_smoke import set_runtime_identity

OWNER = "loom-skill-enhancement"
SKILL = Path(__file__).resolve().parents[2] / ".agents/skills" / OWNER
LABEL = "synthetic-connectivity"


def read(path):
    return json.loads(path.read_bytes())


def write(path, obj):
    path.write_text(json.dumps(obj), encoding="utf-8")
    return path


class Scenario:
    def __init__(self, host, root, cross_skill=False):
        self.host = host.resolve()
        self.root = root.resolve()
        self.skill = self.root / ".copilot/skills" / OWNER
        shutil.copytree(SKILL, self.skill)
        self.file = self.root / (OWNER + "--" + LABEL + ".json")
        self.assets = self.skill / "assets/so-workflow"
        self.guide = json.loads(self.call("--guide"))
        self.version = self.guide["version"]
        assert self.guide["implementation"] == "rust"
        self.lock = self.assets / "so-package-lock.json"
        lock = read(self.lock)
        self.template = self.skill / lock["runtime_implementation_selection"]["new_beta_so_workflow"]["template"]
        self.contract = self.skill / read(self.template)["contractBinding"]["path"]
        assert self.contract == self.assets / "contract.lua.json"
        assert read(self.template)["runtimeVersion"] == lock["resolved_version"]
        # Only the disposable skill copy may pin an unpublished candidate.
        if lock["resolved_version"] != self.version:
            candidate = read(self.template)
            candidate["runtimeVersion"] = self.version
            write(self.template, candidate)
        lock["resolved_version"] = self.version
        write(self.lock, lock)
        demo = json.loads(self.call("skill", "--schema-demo-output", self.root / "schema"))
        assert demo["runtimeBinding"] == "rust-so" and demo["runtimeVersion"] == self.version
        audit = self.compile(Path(demo["demoFile"]), "schema-audit")
        self.schema = dict(runtime="so", runtimeBinding="rust-so", runtimeVersion=self.version,
                           generationSetId=LABEL, schemaFile=demo["schemaFile"], demoFile=demo["demoFile"],
                           demoCompileAudit=str(audit))
        self.context = dict(goal=LABEL, requested_target_skill_changes=LABEL,
                            schema_demo_input=self.schema, reference_pack_manifest=self.ref("manifest"),
                            workflow_design_output_root=str(root), workflow_file=str(self.file))
        self.target = self.skill
        if cross_skill:
            self.target = self.root / "workspace with spaces/.agents/skills/loom-plan-execution"
            shutil.copytree(SKILL.parent / self.target.name, self.target)
            self.context["target_skill_path"] = str(self.target)
            assert not (self.target / "assets/so-workflow/contract.lua.json").exists()
        target_lock = read(self.target / "assets/so-workflow/so-package-lock.json")
        selected = target_lock["runtime_implementation_selection"]["new_beta_so_workflow"]
        self.target_template = self.target / selected["template"]
        self.target_contract = self.target / read(self.target_template)["contractBinding"]["path"]
        self.trace = []
        self.identity = None

    def call(self, *args, codes=(0,)):
        proc = subprocess.run([self.host, *args], env={**os.environ, "LOOM_NO_COMPAT_HINT": "1", "PATH": ""}, cwd=self.root, capture_output=True, text=True)
        if proc.returncode not in codes:
            raise AssertionError((args, proc.returncode, proc.stderr[-400:], proc.stdout[-1400:]))
        return proc.stdout

    def ref(self, key):
        file = self.root / (key + ".json")
        write(file, dict(scenario=LABEL, evidence=key))
        return {"path": str(file)}

    def compile(self, path, name):
        result = json.loads(self.call("skill", "compile", "--workflow-file", path,
                                     "--audit-output", self.root / name))
        assert result["status"] == "succeeded"
        return Path(result["compile_audit_path"])

    def artifacts(self):
        files = {key: str(self.audit / ("workflow." + suffix)) for key, suffix in [
            ("workflow_mermaid_md", "mermaid.md"), ("workflow_html", "html"),
            ("workflow_analysis_json", "analysis.json"), ("workflow_dataflow_json", "dataflow.json")]}
        assert all(Path(p).stat().st_size for p in files.values())
        return dict(**files, mermaid_delivery=dict(artifact_generated=True, status="runtime_path_only"))

    def draft(self):
        candidate = set_runtime_identity(read(self.target_template), self.version, self.target)
        self.candidate = write(self.root / (self.target.name + "--candidate.json"), candidate)
        assert self.candidate != self.file and candidate["ownerSkillSlug"] == self.target.name
        assert self.target / candidate["contractBinding"]["path"] == self.target_contract
        data = dict(workflow_template_json=str(self.candidate), workflow_designer_dispatch_record=LABEL)
        for name in ("gate_failure_guidance_review", "workflow_design_evidence", "reference_authority_decision",
                     "layered_static_validation", "expression_audit", "projection_matrix",
                     "gate_producer_route_matrix", "previous_runnable_reference_disposition"):
            data[name] = self.ref(name)
        for name in ("reference_manifest", "static_contract_review", "semantic_probe_report"):
            data[name] = dict(**self.ref(name), schemaVersion="workflow-designer." + name.replace("_", "-") + ".v1",
                              verdict="passed", runtimeVersion=self.version)
        data["reference_manifest"]["generationSetId"] = self.schema["generationSetId"]
        data["phase_design_evidence"] = dict(mode="single", authored_state_node_count=sum(
            n["$kind"] == "state" for n in candidate["nodes"].values()),
            verdict="passed", record_key="phaseDesignEvidence", record_path=data["static_contract_review"]["path"])
        return data

    def review(self, step):
        result = dict(status="complete", findings=[])
        if "workflow_governance" in step:
            result["autopilot_ask_surfaces"] = dict(verdict="pass", applicableSurfaceCount=1,
                reviewedSurfaceCount=1, missingRequirementCount=0, surfaceEvidenceFile=self.ref("surfaces")["path"])
        if "skill_markdown" in step:
            lines = (self.target / "SKILL.md").read_text(encoding="utf-8").splitlines()
            for policy, text in [("selective_json_policy", "16 KiB"),
                                 ("runtime_doc_resolution_policy", "guide_path"),
                                 ("autopilot_ask_policy", "autopilot")]:
                index = next(i for i, line in enumerate(lines, 1) if text in line)
                result[policy] = dict(verdict="pass", missingRequirementCount=0, missingRequirements=[],
                    evidence=dict(path="SKILL.md", startLine=index, endLine=index, quote=lines[index - 1]))
        return result

    def payload(self, step, node, ctx):
        key = node["command"]["parameters"].get("resumeOutputKey")
        if step == "classify_governance":
            return {key: "already_so_enhanced"}
        if step.startswith("inspect_existing_"):
            if step.endswith("workflow_assets"):
                return {key: dict(checkedInAssetRoot=str(self.target),
                                  checkedInAssets=[{"path": str(self.target_template)}, {"path": str(self.target_contract)}],
                                  target_skill_contract_evidence=dict(path=str(self.target_contract),
                                                                      parsed=bool(read(self.target_contract)["name"])))}

            return {key: self.ref(step)}
        if step == "reacquire_runtime":
            return dict(published_package_workflow_evidence=LABEL, runtime_preflight_result="ready",
                        resolved_runtime_version_ref=self.version, runtime_bundle_packages_ref=[LABEL],
                        unified_runtime_directory_ref=str(self.host.parent),
                        resolved_so_runtime=dict(resolved_runtime_version=self.version))
        if step == "capture_guide":
            return {key: dict(path=self.guide["guide_path"]), "resolved_guide_surface_ref": self.guide["guide_path"]}
        if step == "build_shared_review_context":
            return {key: dict(bounded=True, source_manifest=[{"scenario": LABEL}], workflow_file=str(self.file))}
        if step.startswith("compare_") or step in ("analyze_route_gate_structure", "analyze_evidence_node_map"):
            return {key: LABEL + "-" + step}
        if step == "aggregate_reenhancement_findings":
            return {key: {k: v for k, v in ctx.items() if k.endswith("_gap_review")}}
        if step == "judge_reenhancement_template_strategy":
            return {key: dict(strategy="structural_refactor", summary=LABEL)}
        if step == "analyze_scope":
            return {key: dict(summary=LABEL, skill_plan_md=LABEL, review_plan_md=LABEL,
                              package_index_links_ref=LABEL, resolved_guide_surface_ref=self.guide["guide_path"])}
        if step == "aggregate_plan_findings":
            scope = ctx["scope_analysis"]
            return {key: dict(scope_analysis=scope, plan={k: ctx["plan"][k] for k in ("route_gate_review", "evidence_review")},
                              **{k: scope[k] for k in ("skill_plan_md", "review_plan_md",
                                                       "resolved_guide_surface_ref", "package_index_links_ref")})}
        if step == "draft_template":
            return self.draft()
        if step == "compile_template":
            assert Path(ctx["workflow_template_json"]) == self.candidate
            self.audit = self.compile(self.candidate, "candidate-audit")
            assert read(self.audit / "workflow.json") == read(self.candidate)
            return dict(**self.artifacts(), workflow_json_backup=str(self.audit / "workflow.json"),
                        workflow_compile_feedback=dict(status="succeeded", path=str(self.audit)))
        if step == "review_weave_out_subagent_fit":
            return {key: self.ref(step), "target_skill_subagent_assets": [LABEL], "target_skill_subagent_link_updates": [LABEL]}
        if step == "request_review":
            # No user, worker or receipt is involved in this isolated connectivity fixture.
            assert ctx["goal"] == LABEL and self.file.name.endswith("--" + LABEL + ".json")
            return dict(approval_decision="approve_official_runnable", feedback_notes=LABEL)
        if step.startswith(("review_", "validate_")):
            return {key: self.review(step)}
        if step == "aggregate_review_findings":
            return {key: dict(status="complete", findings=[])}
        if step == "apply_batch_repair":
            return {key: dict(status="complete", post_fix_review_sources_file=self.ref("sources")["path"])}
        if step == "aggregate_post_fix_validation":
            return {key: dict(status="complete", evidenceQuoteVerified=True, runtimeDocResolutionPolicyVerified=True,
                              autopilotAskPolicyVerified=True, autopilotAskSurfacesVerified=True)}
        if step == "run_serial_validation":
            evidence = {k: self.ref(k) for k in ("runtime_semantic_probe_evidence", "batch_migration_evidence",
                                                  "decision_evidence_manifest", "review_fix_loop_evidence")}
            return {key: dict(**evidence, commit_report_ready=dict(status="ready", summary=LABEL))}
        if step == "materialize_runtime_copy":
            return {key: str(self.file)}
        if step == "wait_runtime":
            return dict(**self.artifacts(), event_log_file=str(self.file) + ".events.jsonl",
                        workflow_runtime_copy_json=ctx["workflow_runtime_copy_json"])
        if step == "finalize_lock":
            notes = "skill-plan.md" if self.target != self.skill else "governance-notes.md"
            return {key: self.ref("completion")["path"],
                    "checked_in_skill_markdown_asset": "SKILL.md",
                    "checked_in_package_lock_asset": "assets/so-workflow/so-package-lock.json",
                    "governance_notes_md": "assets/so-workflow/" + notes,
                    "node_to_file_map": "assets/so-workflow/node-to-file-map.md"}
        raise AssertionError(step)

    def reject_substitutions(self, step, data):
        answer = data["payload"]
        if step == "classify_governance":
            invalid = [dict(answer, target_skill_path=v) for v in (str(self.skill), ".", "", str(self.root))]
        elif step == "inspect_existing_workflow_assets":
            doc = answer["internal_document_evidence"]
            invalid = [dict(internal_document_evidence=dict(doc, **change)) for change in (
                dict(checkedInAssetRoot=str(self.skill)), dict(checkedInAssetRoot=None),
                dict(checkedInAssets=[dict(path=str(self.template))]),
                dict(target_skill_contract_evidence=dict(path=str(self.contract), parsed=True)))]
        elif step == "draft_template":
            paths = [self.file, self.template, self.target_template]
            for i, change in enumerate((dict(ownerSkillSlug=OWNER), dict(status="succeeded"),
                                        dict(runtimeBinding="dotnet-so"), dict(runtimeVersion="wrong"),
                                        dict(context=dict(target_skill_path=str(self.skill))),
                                        dict(contractBinding=dict(assetRootPath=str(self.skill),
                                                                  path="assets/so-workflow/contract.lua.json")))):
                paths.append(write(self.root / f"{self.target.name}--bad-{i}.json", dict(read(self.candidate), **change)))
            invalid = [dict(answer, workflow_template_json=str(p)) for p in paths]
        elif step == "compile_template":
            invalid = [dict(answer, workflow_json_backup=str(p))
                       for p in (self.template, self.target_template, self.candidate, self.file)]
            invalid.extend(dict(answer, **{k: str(self.file)}) for k in (
                "workflow_mermaid_md", "workflow_html", "workflow_analysis_json", "workflow_dataflow_json"))
            invalid.append(dict(answer, workflow_compile_feedback=dict(status="succeeded", path=str(self.file))))
        elif step in ("materialize_runtime_copy", "wait_runtime"):
            field = "event_log_file" if step == "wait_runtime" else "workflow_runtime_copy_json"
            invalid = [dict(answer, **{field: str(p)}) for p in (
                self.template, self.candidate, self.target_template, self.root / "loom-skill-enhancement--workflow.current.json")]
            if step == "wait_runtime":
                invalid.extend(dict(answer, **{k: str(self.file)}) for k in (
                    "workflow_mermaid_md", "workflow_html", "workflow_analysis_json", "workflow_dataflow_json"))
        elif step == "finalize_lock":
            invalid = [dict(answer, **{field: path}) for field, path in (
                ("checked_in_skill_markdown_asset", "assets/so-workflow/contract.json"),
                ("checked_in_package_lock_asset", "SKILL.md"),
                ("governance_notes_md", "assets/so-workflow/governance-notes.md"),
                ("governance_notes_md", "SKILL.md"), ("node_to_file_map", "SKILL.md"),
                ("node_to_file_map", "assets/so-workflow/skill-plan.md"),
                ("node_to_file_map", str(self.assets / "node-to-file-map.md")))]
            invalid.extend(dict(answer, completion_manifest_reference=str(p)) for p in (
                self.template, self.target_template, self.target, self.root / "missing.md"))
        else:
            return
        snapshot = self.file.read_bytes()
        events = Path(str(self.file) + ".events.jsonl")
        log = events.read_bytes()
        for i, payload in enumerate(invalid):
            operation = f"substitution-{step}-{i}"
            file = write(self.root / (operation + ".json"), dict(data, payload=payload))
            error = self.call("skill", "resume", "--workflow-file", self.file, "--result-file", file,
                              "--operation-id", operation, codes=(2,))
            assert error and self.file.read_bytes() == snapshot and events.read_bytes() == log, operation

    def check_invalid_targets(self):
        for i, invalid in enumerate((None, False, "", ".", str(self.root), str(self.root / "missing"),
                                     str(self.target / "SKILL.md"))):
            context = write(self.root / f"bad-target-{i}.json", dict(self.context, target_skill_path=invalid))
            error = self.call("skill", "start", "--skill-root", self.skill, "--workflow-file", self.file,
                              "--context-file", context, codes=(2,))
            assert "target_skill_path" in error and not self.file.exists()
            assert not Path(str(self.file) + ".events.jsonl").exists()

    def source_hashes(self):
        return {p: hashlib.sha256(p.read_bytes()).digest() for root in {self.skill, self.target}
                for p in root.rglob("*") if p.is_file()}

    def execute(self):
        original = self.source_hashes()
        if self.skill != self.target:
            self.check_invalid_targets()
        context = write(self.root / "initial.json", self.context)
        self.call("skill", "start", "--skill-root", self.skill, "--workflow-file", self.file,
                  "--context-file", context, "--operation-id", LABEL, codes=(3,))
        while True:
            state = read(self.file)
            assert state["runtimeBinding"] == "rust-so" and state["runtimeVersion"] == self.version
            binding = state["contractBinding"]
            assert "assetRootInput" not in binding and Path(binding["assetRootPath"]) == self.skill
            assert self.skill / binding["path"] == self.contract
            assert Path(state["context"]["target_skill_path"]) == self.target
            if self.target != self.skill:
                assert state["workflowKind"] == "target_skill_enhancement"
                assert state["caseId"] != read(self.template)["caseId"]
            else:
                assert state["workflowKind"] == "so_self_bootstrap"
            ids = state["caseId"], state["runId"], state["instanceId"]
            if self.identity is None:
                self.identity = ids
            assert ids == self.identity and all(ids)
            if state["status"] != "waitingExternal":
                break
            wait = next(e for g in state["activeWaitGroups"] if not g.get("completed")
                        for e in g["entries"] if not e.get("completed"))
            tid = wait["transitionId"]
            assert tid not in self.trace, (tid, self.trace)
            self.trace.append(tid)
            node = state["nodes"][tid]
            params = node["command"]["parameters"]
            if "checkedInAssets" in params:
                assert params["assetRootInput"] == "target_skill_path"
                assert all((self.target / path).is_file() for path in params["checkedInAssets"])
            answer = self.payload(tid.removeprefix("transition."), node, state["context"])
            data = dict(transition_id=tid, wait_id=wait["waitId"], payload=answer, result_id=LABEL + tid)
            if self.target != self.skill:
                self.reject_substitutions(tid.removeprefix("transition."), data)
            result = write(self.root / (tid + ".json"), data)
            args = ("skill", "resume", "--workflow-file", self.file, "--result-file", result,
                    "--operation-id", LABEL + "-" + tid)
            if tid in ("transition.inspect_existing_workflow_assets", "transition.review_skill_markdown_before_repair"):
                key = node["command"]["parameters"]["resumeOutputKey"]
                assets = tid == "transition.inspect_existing_workflow_assets"
                field = "checkedInAssets" if assets else "findings"
                invalid_items = ("contract.lua.json", 1, True) if assets else ({"summary": LABEL}, 1, True)
                snapshot = self.file.read_bytes()
                for i, item in enumerate(invalid_items):
                    wrong = {key: {**answer[key], field: [item]}}
                    invalid = write(self.root / f"{field}-{i}.json", dict(data, payload=wrong))
                    error = self.call("skill", "resume", "--workflow-file", self.file,
                                      "--result-file", invalid, "--operation-id", field + str(i), codes=(2,))
                    assert field in error and "CONTEXT_TYPE_MISMATCH" in error and self.file.read_bytes() == snapshot
            if tid == "transition.wait_runtime":
                snapshot = self.file.read_bytes()
                for i, replacement in enumerate((None, False, 7, "different--file.json")):
                    wrong = dict(answer, workflow_runtime_copy_json=replacement)
                    if replacement is None:
                        del wrong["workflow_runtime_copy_json"]
                    invalid = write(self.root / f"invalid-{i}.json", dict(data, payload=wrong))
                    error = self.call("skill", "resume", "--workflow-file", self.file,
                                      "--result-file", invalid, "--operation-id", LABEL + str(i), codes=(2,))
                    assert "workflow_runtime_copy_json" in error and self.file.read_bytes() == snapshot
            if tid == "transition.classify_governance":
                # Reconnect over stdio on the same Rust executable, then continue via CLI.
                with McpSession.start(self.host, "skill", cwd=self.skill) as session:
                    session.initialize()
                    session.discover()
                    response = session.call_tool("so_resume_workflow", {
                        "operation_id": LABEL + "-" + tid, "workflow_file": str(self.file), "result_file": str(result)})
                    assert not response.error and response.result and not response.result.get("isError"), response
                assert read(self.file)["context"]["governance_state"] == "already_so_enhanced"
            else:
                self.call(*args, codes=(3, 0))
            if tid == "transition.draft_template":
                snapshot = self.file.read_bytes()
                self.call(*args, codes=(3,))
                assert self.file.read_bytes() == snapshot
        expected = {k for k, v in state["nodes"].items() if v.get("command")}
        assert set(self.trace) == expected, (expected.difference(self.trace), state["currentNodeId"])
        assert state["currentNodeId"] == state["endNodeId"] == "state.done", state["status"]
        assert state["status"] == "succeeded", state["status"]
        assert state["context"]["commit_report_ready"]["status"] == "ready"
        ctx = state["context"]
        required = state["validation"]["gates"]["gate.bootstrap_official_done"]["requiredOutputFamilies"]
        assert all(ctx.get(k) for k in required), [k for k in required if not ctx.get(k)]
        assert ctx["completion_manifest_reference"] == ctx["completion_manifest_md"]
        assert read(Path(ctx["completion_manifest_reference"])) == dict(scenario=LABEL, evidence="completion")
        assert read(Path(ctx["review_fix_loop_evidence"]["path"])) == dict(scenario=LABEL, evidence="review_fix_loop_evidence")
        assert Path(ctx["workflow_runtime_copy_json"]) == self.file
        assert read(Path(ctx["workflow_json_backup"])) == read(self.candidate)
        for k in ("checked_in_skill_markdown_asset", "checked_in_package_lock_asset", "governance_notes_md", "node_to_file_map"):
            assert (self.target / ctx[k]).is_file()
        assert Path(ctx["event_log_file"]).is_file()
        assert Path(ctx["workflow_dataflow_json"]).stat().st_size
        assert ctx["internal_document_evidence"]["target_skill_contract_evidence"]["parsed"] is True
        evidence = ctx["internal_document_evidence"]
        assert Path(evidence["checkedInAssetRoot"]) == self.target
        assert Path(evidence["target_skill_contract_evidence"]["path"]) == self.target_contract
        assert original == self.source_hashes()
        print(LABEL, self.target.name, self.version, state["status"], len(self.trace), "external steps")


if __name__ == "__main__":
    for cross_skill in (True, False):
        with tempfile.TemporaryDirectory(prefix=LABEL) as folder:
            Scenario(Path(sys.argv[1]), Path(folder), cross_skill).execute()
