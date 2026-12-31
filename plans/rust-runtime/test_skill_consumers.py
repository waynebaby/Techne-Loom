#!/usr/bin/env python3
"""Focused checks for skill-specific runtime routing in the four standalone skills."""

from __future__ import annotations

import json
from pathlib import Path
import unittest

ROOT = Path(__file__).resolve().parents[2]
SKILLS = ROOT / ".agents" / "skills"


class SkillRuntimeSelectionTests(unittest.TestCase):
    def test_all_entrypoints_fail_closed_on_rust_absence_and_pin_sessions(self) -> None:
        for slug in (
            "loom-ask-user",
            "loom-flow-weaver",
            "loom-plan-execution",
            "loom-skill-enhancement",
        ):
            with self.subTest(skill=slug):
                text = (SKILLS / slug / "SKILL.md").read_text(encoding="utf-8")
                self.assertIn("Techne.Loom.Runtime.Rust.<rid>", text)
                self.assertIn("Never fall back to .NET", text)
                self.assertIn("stable or beta", text)
                self.assertIn("original absolute apphost", text)
                self.assertNotIn("confirmed absent", text)
                if slug == "loom-skill-enhancement":
                    self.assertIn("missing, blocked or invalid, stop before creating the workflow", text)
                self.assertTrue("same implementation and exact version" in text or "same validated implementation and version" in text)

    def test_rust_templates_are_lua_and_original_csharp_templates_stay_dotnet(self) -> None:
        pairs = (
            ("loom-plan-execution", "loom-plan-execution"),
            ("loom-skill-enhancement", "loom-skill-enhancement"),
        )
        for slug, stem in pairs:
            with self.subTest(skill=slug):
                asset = SKILLS / slug / "assets" / "so-workflow"
                dotnet = json.loads((asset / f"{stem}--so-template.json").read_text(encoding="utf-8"))
                rust = json.loads((asset / f"{stem}--so-template.lua.json").read_text(encoding="utf-8"))
                self.assertEqual(dotnet["runtimeBinding"], "dotnet-so")
                self.assertEqual(rust["runtimeBinding"], "rust-so")
                self.assertEqual(rust["expressionBinding"]["language"], "lua")
                self.assertEqual(rust["expressionBinding"]["languageVersion"], "5.4")
                lock = json.loads((asset / "so-package-lock.json").read_text(encoding="utf-8"))
                self.assertEqual(rust["runtimeVersion"], lock["resolved_version"])
                contract_path = asset / rust["contractBinding"]["path"].split("assets/so-workflow/", 1)[-1]
                self.assertTrue(contract_path.is_file(), f"missing Rust template contract {contract_path}")

    def test_locks_disable_fallback_and_pin_new_template(self) -> None:
        for slug, stem in (
            ("loom-plan-execution", "loom-plan-execution"),
            ("loom-skill-enhancement", "loom-skill-enhancement"),
        ):
            with self.subTest(skill=slug):
                lock = json.loads((SKILLS / slug / "assets/so-workflow/so-package-lock.json").read_text(encoding="utf-8"))
                policy = lock["runtime_implementation_selection"]
                self.assertEqual(policy["new_cli_and_mcp"], "rust-only")
                self.assertEqual(policy["beta_new_cli_and_mcp"], "rust-only")
                self.assertEqual(policy["rust_absence_fallback"], "disabled")
                self.assertNotIn("legacy_and_dotnet_fallback_so_workflow", policy)
                legacy = policy["legacy_dotnet_resume_only"]
                new = policy["new_beta_so_workflow"]
                asset = SKILLS / slug / new["template"]
                workflow = json.loads(asset.read_text(encoding="utf-8"))
                self.assertEqual(workflow["contractBinding"]["path"], new["contract"])
                self.assertEqual(new["expression_language"], "lua")
                self.assertEqual(new["expression_language_version"], "5.4")
                self.assertIs(policy["failure_is_absence"], False)
                self.assertEqual(policy["new_beta_so_workflow"]["template"], f"assets/so-workflow/{stem}--so-template.lua.json")
                self.assertEqual(policy["new_beta_so_workflow"]["runtime_binding"], "rust-so")
                self.assertEqual(policy["new_beta_so_workflow"]["runtime_version_source"], "resolved_version")
                self.assertEqual(policy["new_beta_so_workflow"]["asset_root_path"], "absolute_owning_skill_root")
                self.assertEqual(legacy["runtime_binding"], "dotnet-so")

    def test_all_role_contracts_reject_managed_fallback(self):
        for path in SKILLS.glob("*/assets/agents/*.md"):
            with self.subTest(path=path):
                text = path.read_text(encoding="utf-8")
                self.assertNotRegex(text.lower(), r"\.net fallback|rust.first|confirmed rust absence|new beta ")

    def test_acquisition_contracts_pin_both_channels(self):
        for path in (*SKILLS.glob("*/reference/runtime-and-*.md"),
                     SKILLS / "loom-ask-user/reference/runtime-dependency.md"):
            with self.subTest(path=path):
                text = path.read_text(encoding="utf-8")
                self.assertIn("Techne.Loom.Runtime.Rust.<rid>", text)
                self.assertNotIn("confirmed absent", text)
                self.assertNotIn(".NET fallback", text)

    def test_launcher_has_no_legacy_template_start_path(self):
        for script in ("StartLoomSkill.py", "ResolveLoomRuntime.py"):
            self.assertFalse((ROOT / "scripts" / script).exists())
        source = (ROOT / "src/rust/script-engine/src/bin/loom/native/start.rs").read_text(encoding="utf-8")
        self.assertIn("runtime::validate_selection(&lock)", source)
        self.assertNotIn("python", source.lower())
        self.assertNotIn("legacy_dotnet_resume_only", source)
        self.assertNotIn("legacy_and_dotnet_fallback_so_workflow", source)
        self.assertNotIn('endswith("-beta")', source)

    def test_all_rust_templates_forbid_selection_fallback(self):
        templates = list(SKILLS.glob("*/assets/so-workflow/*--so-template.lua.json"))
        self.assertGreaterEqual(len(templates), 2)
        for template in templates:
            content = template.read_text(encoding="utf-8")
            for phrase in ("fallback after confirmed", "workflowScriptInput", ".csx"):
                with self.subTest(template=template, phrase=phrase):
                    self.assertNotIn(phrase.lower(), content.lower())

    def test_flow_weaver_and_both_designers_use_lua_signatures(self):
        sources = [SKILLS / "loom-flow-weaver/reference/workflow-authoring.md",
                   *SKILLS.glob("*/assets/agents/*-workflow-designer.agent.md"),
                   SKILLS / "loom-plan-execution/reference/ao-skill-reference.md"]
        self.assertGreaterEqual(len(sources), 4)
        for source in sources:
            content = source.read_text(encoding="utf-8")
            with self.subTest(source=source):
                self.assertIn("Build(input)", content)
                self.assertIn("Edit(workflow, input)", content)
                self.assertNotIn("WorkflowScriptInput", content)

    def test_both_designers_match_native_schema_and_reject_managed_defaults(self):
        for slug, product in [("loom-plan-execution", "ao"), ("loom-skill-enhancement", "so")]:
            text = (SKILLS / slug / "assets/agents/workflow-designer-01-authority.md").read_text(encoding="utf-8")
            with self.subTest(slug=slug):
                self.assertIn(f"`runtimeBinding`: require `rust-{product}`", text)
                self.assertNotIn(f"`runtimeBinding`: `dotnet-{product}`", text)
                self.assertIn("demoCompileAudit", text)

    def test_plan_contract_uses_rust_ao_for_new_designs(self):
        contract = (SKILLS / "loom-plan-execution/contract.json").read_text(encoding="utf-8")
        for pin in ("runtimeBinding=rust-ao", "Techne.Loom.Runtime.Rust.<rid>", "workflow-builder.lua"):
            self.assertIn(pin, contract)
        self.assertNotIn("runtimeBinding=dotnet-ao", contract)

    def test_external_host_steps_remain_explicit_waits(self) -> None:
        for slug, stem in (
            ("loom-plan-execution", "loom-plan-execution"),
            ("loom-skill-enhancement", "loom-skill-enhancement"),
        ):
            with self.subTest(skill=slug):
                path = SKILLS / slug / "assets/so-workflow" / f"{stem}--so-template.lua.json"
                workflow = json.loads(path.read_text(encoding="utf-8"))
                nodes = workflow["nodes"]
                hosts = {}
                for node_id, node in nodes.items():
                    host_kind = node.get("command", {}).get("parameters", {}).get("hostStepKind")
                    if host_kind:
                        hosts[node_id] = (host_kind, node.get("stepKind"))
                self.assertTrue(hosts, "Rust template must declare host-side step kinds")
                self.assertIn("askUser", {kind for kind, _ in hosts.values()})
                self.assertTrue(all(step == "waitResume" for _, step in hosts.values()))
                self.assertIn('hostStepKind: "askUser"', (SKILLS / slug / "SKILL.md").read_text(encoding="utf-8"))

    def test_prebound_rust_templates_acquire_only_rust_and_do_not_switch(self) -> None:
        for slug, stem, transition_id in (
            ("loom-plan-execution", "loom-plan-execution", "transition.reacquire_runtime"),
            ("loom-skill-enhancement", "loom-skill-enhancement", "transition.reacquire_runtime"),
        ):
            with self.subTest(skill=slug):
                path = SKILLS / slug / "assets/so-workflow" / f"{stem}--so-template.lua.json"
                workflow = json.loads(path.read_text(encoding="utf-8"))
                text = workflow["nodes"][transition_id]["description"]
                if slug == "loom-skill-enhancement":
                    self.assertIn("for this rust-so session", text)
                    self.assertIn("pending if Rust is unavailable or validation fails", text)
                    self.assertIn("Never substitute another implementation", text)
                else:
                    self.assertIn("already bound to `rust-so`", text)
                    self.assertIn("Never switch an active workflow to .NET", text)
                    self.assertIn("not evidence that Rust is absent", text)
                self.assertIn("Techne.Loom.Runtime.Rust.<rid>", text)

    def test_skill_instructions_bind_external_copy_and_avoid_implicit_host_execution(self) -> None:
        for slug in ("loom-flow-weaver", "loom-plan-execution", "loom-skill-enhancement"):
            with self.subTest(skill=slug):
                text = (SKILLS / slug / "SKILL.md").read_text(encoding="utf-8")
                self.assertIn("loom skill start --skill-root <owning-skill-directory>", text)
                self.assertIn("--workflow-file <fresh-external-owner--run.json>", text)
                self.assertIn("Keep the checked-in template immutable", text)
                self.assertIn("contractBinding.assetRootPath", text)
                self.assertIn("do not assume unsupported command kinds execute internally", text)
                self.assertIn('command.parameters.hostStepKind: "askUser"', text)
                self.assertIn("--capabilities", text)
                self.assertNotRegex(text, r"(?i)\bpython(?:3)?\b|\.py\b")

    def test_governed_skill_runtime_paths_require_no_interpreter(self) -> None:
        for slug in ("loom-ask-user", "loom-flow-weaver", "loom-plan-execution", "loom-skill-enhancement"):
            root = SKILLS / slug
            for path in [root / "SKILL.md", *(root / "reference").glob("*.md"),
                         *(root / "assets/so-workflow").glob("*--so-template*.json")]:
                with self.subTest(path=path):
                    self.assertNotRegex(path.read_text(encoding="utf-8"), r"(?i)\bpython(?:3)?\b|\.py\b")


if __name__ == "__main__":
    unittest.main(verbosity=2)
