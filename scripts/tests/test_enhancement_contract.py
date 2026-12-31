"""Offline regression checks for the skill's complete beta dispatch and legacy contracts."""
import json
from pathlib import Path
import re
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tests/rust"))
from skill_template_smoke import validate_lua_fields

OWNER = "loom-skill-enhancement"
ROOT = Path(__file__).resolve().parents[2] / '.agents/skills' / OWNER
ASSETS = ROOT / "assets/so-workflow"
ROLES = ROOT / "assets/agents"
LOCK = "assets/so-workflow/so-package-lock.json"


def read(path):
    return json.loads(path.read_bytes())


def markdown(path):
    return path.read_text(encoding="utf-8-sig")


def map_files(text):
    # Match the checked-in path convention used by the .NET compatibility reader.
    for line in text.splitlines():
        if line.lstrip().startswith("|"):
            for token in re.findall(r"`([^`]+)`", line):
                path = token.strip().replace("\\", "/")
                if not path.startswith("<") and "://" not in path and ("/" in path or path.endswith((".json", ".md", ".cs"))):
                    yield path


class Contracts(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.lock = read(ROOT / LOCK)
        cls.selection = cls.lock["runtime_implementation_selection"]
        cls.policy = cls.selection["new_beta_so_workflow"]
        cls.graph = read(ROOT / cls.policy["template"])
        cls.contract = read(ROOT / cls.graph["contractBinding"]["path"])

    def test_rust_only_and_matching_example(self):
        self.assertEqual(self.selection["beta_new_cli_and_mcp"], "rust-only")
        self.assertEqual(self.selection["rust_absence_fallback"], "disabled")
        self.assertEqual(self.selection["rust_package_id_template"], "Techne.Loom.Runtime.Rust.{rid}")
        example = read(ROOT / "examples/so-package-lock.example.json")
        self.assertEqual(example["runtime_implementation_selection"], self.selection)
        self.assertNotIn("three_package_bundle", json.dumps(example))
        self.assertTrue(example["resolved_version"].endswith("-beta"))

    def test_binding_tuple(self):
        self.assertEqual(self.graph["runtimeVersion"], self.lock["resolved_version"])
        self.assertEqual(self.graph["runtimeBinding"], self.policy["runtime_binding"])
        self.assertEqual(self.policy["runtime_binding"], "rust-so")
        self.assertEqual(self.graph["contractBinding"]["path"], self.policy["contract"])
        self.assertEqual(self.policy["contract"], "assets/so-workflow/contract.lua.json")
        for key, suffix in (("language", "language"), ("languageVersion", "language_version")):
            self.assertEqual(self.graph["expressionBinding"][key], self.policy["expression_" + suffix])

    def test_legacy_pair_remains_independent(self):
        old = self.selection["legacy_dotnet_resume_only"]
        graph = read(ROOT / old["template"])
        self.assertEqual(old["runtime_binding"], "dotnet-so")
        self.assertEqual(graph["runtimeBinding"], "dotnet-so")
        self.assertEqual(graph["contractBinding"]["path"], "assets/so-workflow/contract.json")
        self.assertEqual(graph["expressionBinding"]["language"], "csharp")
        self.assertTrue((ROOT / graph["contractBinding"]["path"]).is_file())

    def test_inspectable_contract_and_authority(self):
        self.assertEqual(self.contract["name"], OWNER)
        for section in ("inputs", "outputs", "default_assumptions", "context_fields"):
            self.assertIsInstance(self.contract[section], dict)
            self.assertTrue(self.contract[section])
        self.assertIn("runtimeBinding=rust-so", self.contract["inputs"]["schema_demo_input"])
        text = markdown(ROLES / "workflow-designer-01-authority.md")
        self.assertNotIn("- `runtimeBinding`: `dotnet-so`", text)
        self.assertIn("require `rust-so`", text)
        self.assertIn("--max-array-items 512", text)
        self.assertLessEqual(len(self.contract["context_fields"]["fields"]), 512)

    def test_shared_fields_and_rust_extensions_are_checked_offline(self):
        shared = read(ASSETS / "contract.json")["context_fields"]["fields"]
        fields = self.contract["context_fields"]["fields"]
        validate_lua_fields(shared, fields)
        for path in ("resolved_guide_surface.path", "serial_validation_evidence.commit_report_ready.summary",
                     "aggregated_plan_findings.scope_analysis.summary", "scope_analysis.summary"):
            field = next(f for f in fields if f["path"] == path)
            remaining = [f for f in fields if f["path"] != path]
            for problem, invalid in (
                ("missing", remaining),
                ("duplicate", fields + [field]),
                ("wrong type", remaining + [dict(field, type="boolean")]),
                ("unknown", fields + [dict(field, path="unknown.path")]),
                ("owner", remaining + [dict(field, owner="runtime")]),
                ("slash", fields + [dict(field, path="bad/path")]),
            ):
                with self.subTest(path=path, problem=problem), self.assertRaises(AssertionError):
                    validate_lua_fields(shared, invalid)

    def test_host_reports_project_the_declared_array_items(self):
        fields = {f["path"]: f["itemType"] for f in self.contract["context_fields"]["fields"] if f["type"] == "array"}
        for key in ("internal_document_evidence.checkedInAssets", "shared_review_context.source_manifest",
                    "shared_review_context.checkedInAssets", "reenhancement_template_strategy_review.evidence_references",
                    "aggregated_review_findings.findings", "aggregated_post_fix_validation.findings"):
            self.assertEqual(fields[key], "object", key)
        for phase, suffix in (("pre_repair", "review"), ("post_fix", "validation")):
            for area in ("skill_markdown", "package_lock", "workflow_governance", "evidence_node_map"):
                key = f"{phase}_{area}_{suffix}.findings"
                self.assertEqual(fields[key], "string", key)

    def test_dispatch_uses_selected_role_and_language(self):
        used = set()
        for node in self.graph["nodes"].values():
            params = node.get("command", {}).get("parameters", {})
            role = params.get("subagentRelativePath")
            if not role:
                continue
            with self.subTest(node=node["id"]):
                used.add(ROOT / role)
                front = markdown(ROOT / role).split("---")[1]
                name = re.search(r"^name: (.+)$", front, re.M)[1]
                self.assertIn(f"[{name}]({role})", params["skillHint"])
        self.assertEqual(used | {ROLES / (OWNER + "-mcp-startup.agent.md")}, set(ROLES.glob("*.agent.md")))
        draft = self.graph["nodes"]["transition.draft_template"]["command"]["parameters"]
        self.assertEqual(draft["runtimeBinding"], "rust-so")
        self.assertEqual(draft["expressionBinding"], self.graph["expressionBinding"])
        self.assertIn("--max-array-items 512", draft["designerInputs"]["contextFieldTypePolicy"]["catalogReadCommand"])
        self.assertIn("--max-array-items 512", draft["skillHint"])

    def test_every_role_routes_by_binding_and_all_designer_parts_are_reachable(self):
        roles = list(ROLES.glob("*.agent.md"))
        self.assertEqual(len(roles), 12)
        for path in roles:
            with self.subTest(role=path.name):
                source = markdown(path)
                self.assertIn("rust-so", source)
                self.assertIn("runtime-and-dispatch.md#runtime-implementation-selection", source)
                if "mcp-startup" not in path.name:
                    self.assertIn("../so-workflow/contract.lua.json", source)
                    self.assertIn("dotnet-so", source)
        designer = markdown(ROLES / (OWNER + "-workflow-designer.agent.md"))
        parts = list(ROLES.glob("workflow-designer-*.md"))
        self.assertEqual(len(parts), 9)
        for p in parts:
            self.assertIn(f"](./{p.name})", designer)

    def parameters(self, transition):
        return self.graph["nodes"]["transition." + transition]["command"]["parameters"]

    def test_roles_and_designer_parts_keep_target_and_enhancer_distinct(self):
        for role in ROLES.glob("*.md"):
            with self.subTest(role=role.name):
                source = markdown(role)
                self.assertIn("runtime-and-dispatch.md#enhancer-and-target-roots", source)
                self.assertIn("target_skill_path", source)
                self.assertNotIn("for every new beta session and every", source)
                self.assertNotIn("copy and use the checked-in Lua template", source)
        for node in self.graph["nodes"].values():
            p = node.get("command", {}).get("parameters", {})
            if "subagentRelativePath" in p:
                with self.subTest(dispatch=node["id"]):
                    self.assertEqual(p["subagentRoot"], "contractBinding.assetRootPath")
                    self.assertEqual(p["targetSkillPath"], "$context:target_skill_path")
                    self.assertIn("target_skill_path", p["skillHint"])
                    self.assertIn("contractBinding.assetRootPath", p["skillHint"])

    def test_strategy_scope_and_weave_out_never_inherit_enhancer_assets(self):
        for name in ("judge_reenhancement_template_strategy", "analyze_scope", "review_weave_out_subagent_fit"):
            p = self.parameters(name)
            with self.subTest(name=name):
                self.assertEqual(p["sourceDocumentsRoot"], "contractBinding.assetRootPath")
                self.assertTrue(all(s.startswith(("reference/", "assets/agents/")) for s in p["source_documents"]))
                self.assertEqual(p["targetDocuments"], ["SKILL.md", LOCK])
                self.assertEqual(p["targetWorkflowEvidence"], "$context:internal_document_evidence")
        self.assertEqual(self.parameters("reacquire_runtime")["lockFileRoot"], "contractBinding.assetRootPath")

    def test_first_draft_and_revision_have_different_sources(self):
        inputs = self.parameters("draft_template")["designerInputs"]
        self.assertEqual(inputs["targetSkillPath"], "$context:target_skill_path")
        self.assertEqual(inputs["currentWorkflowSource"], "$context:internal_document_evidence.checkedInAssets")
        self.assertEqual(inputs["previousCandidate"], "$context:workflow_template_json")
        self.assertEqual(inputs["targetContractEvidence"], "$context:internal_document_evidence.target_skill_contract_evidence")
        self.assertEqual(self.parameters("compile_template")["candidatePath"], inputs["previousCandidate"])

    def test_governance_classification_and_delivery_are_target_specific(self):
        self.assertNotIn("updates", self.parameters("classify_governance"))
        self.assertEqual(self.parameters("classify_governance")["targetSkillPath"], "$context:target_skill_path")
        for node in self.graph["nodes"].values():
            self.assertNotIn("self-bootstrap", node.get("description", ""))
        finalize = self.parameters("finalize_lock")
        for key in ("governance_notes_md", "node_to_file_map", "checked_in_skill_markdown_asset", "checked_in_package_lock_asset"):
            self.assertIn(key, finalize["requiredInputs"])
            self.assertEqual(finalize["outputBindings"][key], "$payload:" + key)
        for literal in ("--so-template", "contract.lua.json", ".agent.md", "governance-notes.md"):
            self.assertNotIn(literal, finalize["content"])

    def test_enhancer_map_cannot_supply_another_skills_deliverables(self):
        source = markdown(ASSETS / "node-to-file-map.md")
        self.assertIn("target_skill_path", source)
        self.assertIn("For self-enhancement only", source)
        self.assertIn("original enhancement `workflow_file`", source)
        self.assertIn("four verified target-relative paths", source)
        for stale in ("target-local subagent route", "target-local workflow designer route",
                      "current self-bootstrap target", "current scope-plan deliverables"):
            self.assertNotIn(stale, source)

    def test_active_instance_and_target_candidate_are_separate(self):
        copy = self.parameters("materialize_runtime_copy")
        self.assertNotIn("sourceTemplatePath", copy)
        self.assertEqual(copy["runtimeCopyPath"], "$context:workflow_file")
        self.assertEqual(self.parameters("wait_runtime")["runtimeCopyPath"], "$context:workflow_runtime_copy_json")
        expected = {"inspect_existing_workflow_assets": "targetAssets", "build_shared_review_context": "sharedReview",
                    "draft_template": "targetCandidate", "compile_template": "targetCompile",
                    "materialize_runtime_copy": "activeInstance", "wait_runtime": "activeLog", "finalize_lock": "targetFiles"}
        for name, check in expected.items():
            self.assertEqual(self.parameters(name)["enhancementEvidence"], check)

    def test_transitive_local_references_and_anchors(self):
        todo = [ROOT / "SKILL.md", *ROLES.glob("*.agent.md")]
        seen = set()
        while todo:
            page = todo.pop()
            if page in seen:
                continue
            seen.add(page)
            for ref in re.findall(r"\]\(([^)]+)\)", markdown(page)):
                if "://" in ref or ref.startswith("mailto:"):
                    continue
                url, _, anchor = ref.partition("#")
                target = (page.parent / url).resolve() if url else page
                self.assertTrue(target.is_relative_to(ROOT) and target.is_file(), (page, ref))
                if target.suffix == ".md":
                    todo.append(target)
                    if anchor:
                        titles = re.findall(r"^#+ +(.+)$", markdown(target), flags=re.M)
                        self.assertIn(anchor, [re.sub(r"[^\w -]", "", t.lower()).replace(" ", "-") for t in titles],
                                      (page, ref))
        self.assertTrue(set(ROLES.glob("workflow-designer-*.md")) <= seen)

    def test_runtime_paths_do_not_become_missing_source_files(self):
        for value in ("<output>/workflow.json", "<output>/owner--run.json", "file:///tmp/run.json"):
            self.assertEqual(list(map_files(f"| `{value}` |")), [])
        self.assertEqual(list(map_files("| `owner--<purpose>.json` |")), ["owner--<purpose>.json"])
        paths = list(map_files(markdown(ASSETS / "node-to-file-map.md")))
        self.assertEqual(paths[0], "SKILL.md")
        for rel in paths:
            self.assertTrue((ROOT / rel).resolve().is_relative_to(ROOT) and (ROOT / rel).is_file(), rel)

    def test_lua_sources_are_live_and_quotes_match_both_templates(self):
        text = json.dumps(self.graph)
        for stale in ("assets/so-workflow/contract.json", "--so-template.json", "assets/so-workflow/so-template.json", "dotnet-so"):
            self.assertNotIn(stale, text)
        for node in self.graph["nodes"].values():
            params = node.get("command", {}).get("parameters", {})
            for rel in params.get("checkedInAssets", []) + params.get("source_documents", []):
                self.assertTrue((ROOT / rel).is_file(), rel)
            for key in params.get("requiredInputs", []):
                self.assertFalse(key.endswith((".md", ".json")), (node["id"], key))
        for graph in [self.graph, read(ROOT / self.selection["legacy_dotnet_resume_only"]["template"])]:
            for gate in graph["validation"]["gates"].values():
                for ref in gate["failureGuidance"]["evidenceReferences"]:
                    lines = markdown(ROOT / ref["path"]).splitlines()
                    self.assertIn(ref["quote"], "\n".join(lines[ref["startLine"] - 1:ref["endLine"]]), ref["path"])

    def test_bound_version_is_unique_in_supporting_docs(self):
        for path in (ASSETS / "node-to-file-map.md", ASSETS / "governance-notes.md"):
            body = markdown(path)
            version = self.lock["resolved_version"]
            marker = r"(?m)^- Bound SO package runtime version: `(\d+\.\d+\.\d+(?:-beta)?)`\.$"
            self.assertEqual(re.findall(marker, body), [version])
            self.assertEqual(set(re.findall(r"\b\d+\.\d+\.\d+-beta\b", body)),
                             {version} if version.endswith("-beta") else set())


if __name__ == "__main__":
    unittest.main()
