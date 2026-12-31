from __future__ import annotations

import importlib.util
import json
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
MODULE = ROOT / "scripts" / "LoomSkillMigration.py"
SPEC = importlib.util.spec_from_file_location("loom_skill_migration", MODULE)
MIGRATION = importlib.util.module_from_spec(SPEC)
assert SPEC and SPEC.loader
SPEC.loader.exec_module(MIGRATION)

SAMPLES = [
    ROOT / ".agents/skills/loom-plan-execution",
    ROOT / ".agents/skills/loom-skill-enhancement",
]


def write_skill(root: Path, template_changes: dict | None = None) -> Path:
    assets = root / "assets/so-workflow"
    assets.mkdir(parents=True)
    (root / "SKILL.md").write_text("sample", encoding="utf-8")
    (assets / "so-package-lock.json").write_text(json.dumps({"resolved_version": "0.5.14-beta"}), encoding="utf-8")
    (assets / "contract.json").write_text(json.dumps({"context_fields": {"schemaVersion": "loom.context-fields.v1", "fields": []}}), encoding="utf-8")
    template = {
        "runtimeBinding": "rust-so", "runtimeVersion": "0.5.14-beta",
        "expressionBinding": {"language": "lua", "languageVersion": "5.4"},
        "ownerSkillSlug": root.name, "status": "readyToStart",
        "startNodeId": "state.start", "currentNodeId": "state.start", "endNodeId": "state.done",
        "history": [], "activeWaitGroups": [], "fanoutCancellationSignals": [],
        "contractBinding": {"path": "assets/so-workflow/contract.json", "assetRootInput": "target_skill_path"},
    }
    template.update(template_changes or {})
    (assets / f"{root.name}--so-template.lua.json").write_text(json.dumps(template), encoding="utf-8")
    return root


class LoomSkillMigrationTests(unittest.TestCase):
    def test_published_skills_and_demo_bundles_exclude_python_files(self):
        catalog = ROOT / ".agents/skills"
        self.assertGreaterEqual(len(list(catalog.glob("*/SKILL.md"))), 4)
        MIGRATION.check_skill_files(catalog)
        for entry in (ROOT / "demos").rglob("SKILL.md"):
            MIGRATION.check_skill_files(entry.parent)

    def test_python_assets_stop_migration_before_destination_creation(self):
        for relative in ("install.py", "reference/Helper.PYW", "scripts/init.pyc",
                         "assets/__pycache__/cache", "reference/a.whl", "scripts/entry.pyz"):
            with self.subTest(path=relative), tempfile.TemporaryDirectory() as tmp:
                source = write_skill(Path(tmp) / "sample-skill")
                asset = source / relative
                asset.parent.mkdir(parents=True, exist_ok=True)
                asset.write_bytes(b"local tooling")
                output = Path(tmp) / "candidate"
                with self.assertRaisesRegex(ValueError, "outside skill directories"):
                    MIGRATION.make_candidate(source, output)
                self.assertFalse(output.exists())
                self.assertEqual(asset.read_bytes(), b"local tooling")

    def test_script_headers_in_disguised_files_are_rejected(self):
        for line in (b"#!/usr/bin/python3", b"#!/usr/bin/env -S python3.12 -I", b"#!/usr/bin/env pypy3"):
            with self.subTest(line=line), tempfile.TemporaryDirectory() as tmp:
                source = write_skill(Path(tmp) / "sample-skill")
                (source / "bootstrap").write_bytes(line + b"\n")
                with self.assertRaisesRegex(ValueError, "outside skill directories"):
                    MIGRATION.make_candidate(source, Path(tmp) / "candidate")

    def test_symlink_cannot_import_a_local_python_tool(self):
        with tempfile.TemporaryDirectory() as tmp:
            source = write_skill(Path(tmp) / "sample-skill")
            tool = Path(tmp) / "local.py"
            tool.touch()
            (source / "bootstrap").symlink_to(tool)
            with self.assertRaisesRegex(ValueError, "external tooling"):
                MIGRATION.make_candidate(source, Path(tmp) / "candidate")

    def test_verify_checks_new_files_beyond_the_manifest_but_allows_external_tools(self):
        with tempfile.TemporaryDirectory() as tmp:
            source = write_skill(Path(tmp) / "sample-skill")
            (Path(tmp) / "local.py").write_text("external", encoding="utf-8")
            candidate = Path(tmp) / "candidate"
            MIGRATION.make_candidate(source, candidate)
            (candidate / "late.py").touch()
            with self.assertRaisesRegex(ValueError, "outside skill directories"):
                MIGRATION.verify_candidate(source, candidate, Path(tmp) / "absent-host")

    def test_inspects_two_local_lua_bound_skill_samples(self) -> None:
        inventories = [MIGRATION.inspect_skill(path) for path in SAMPLES]
        self.assertEqual([row["skillSlug"] for row in inventories], ["loom-plan-execution", "loom-skill-enhancement"])
        for inventory in inventories:
            self.assertTrue(inventory["skillFilePresent"])
            self.assertTrue(inventory["locks"])
            self.assertTrue(inventory["templates"])
            self.assertTrue(any(row["kind"] == "contract" for row in inventory["files"]))
            self.assertTrue(any(row["kind"] == "reference" for row in inventory["files"]))
            self.assertTrue(any(row["classification"] == "deterministic-copy" for row in inventory["templates"]))

    def test_dry_run_is_read_only_for_both_samples(self) -> None:
        before = [{row["path"]: row["sha256"] for row in MIGRATION.inspect_skill(root)["files"]} for root in SAMPLES]
        reports = [MIGRATION.preview(root) for root in SAMPLES]
        after = [{row["path"]: row["sha256"] for row in MIGRATION.inspect_skill(root)["files"]} for root in SAMPLES]
        self.assertEqual(before, after)
        self.assertTrue(all(report["sourceWrite"] is False for report in reports))
        self.assertTrue(all(report["mode"] == "dry-run" for report in reports))

    def test_candidate_isolated_and_rollback_checks_source_hashes(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            temp = Path(temporary)
            for source in SAMPLES:
                candidate_root = temp / source.name
                manifest = MIGRATION.make_candidate(source, candidate_root)
                self.assertFalse(manifest["sourceWrite"])
                self.assertTrue(manifest["candidateTemplates"])
                rollback = MIGRATION.verify_rollback(source, candidate_root)
                self.assertTrue(rollback["sourceUnchanged"])
                for row in manifest["sourceFiles"]:
                    self.assertEqual(MIGRATION.digest(source / row["path"]), row["sha256"])

    def test_csharp_template_is_preserved_for_manual_semantic_review(self) -> None:
        classification, reason = MIGRATION.classify_template({
            "runtimeBinding": "dotnet-so", "expressionLanguage": "csharp"
        })
        self.assertEqual(classification, "manual-decision")
        self.assertIn("Preserve", reason)

    def test_verify_uses_selected_apphost_and_reports_source_changes(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            temp = Path(temporary)
            source = write_skill(temp / "sample-skill")
            candidate = temp / "candidate" / "sample-skill"
            MIGRATION.make_candidate(source, candidate)
            apphost = temp / "apphost"
            apphost.write_text(
                "#!/usr/bin/env python3\nimport json,sys\n"
                "print(json.dumps({'implementation':'rust','lua':'5.4','version':'0.5.14-beta'})) if sys.argv[1:] == ['--version'] else sys.exit(0)\n",
                encoding="utf-8",
            )
            apphost.chmod(0o755)
            result = MIGRATION.verify_candidate(source, candidate, apphost)
            self.assertTrue(result["success"])
            self.assertTrue(result["sourceUnchanged"])
            self.assertEqual(result["compiles"][0]["exitCode"], 0)

    def test_rejects_candidate_inside_source_even_through_symlink(self) -> None:
        source = SAMPLES[0].resolve()
        with self.assertRaisesRegex(ValueError, "inside the source skill"):
            MIGRATION.make_candidate(source, source / "candidate")
        with tempfile.TemporaryDirectory() as temporary:
            alias = Path(temporary) / "skill-alias"
            alias.symlink_to(source, target_is_directory=True)
            with self.assertRaisesRegex(ValueError, "inside the source skill"):
                MIGRATION.make_candidate(source, alias / "candidate")

    def test_rejects_active_workflow_or_incompatible_binding_version(self) -> None:
        active, _ = MIGRATION.classify_template({
            "runtimeBinding": "rust-so", "expressionLanguage": "lua", "expressionVersion": "5.4",
            "runtimeVersion": "0.5.14-beta", "status": "running",
        })
        language, _ = MIGRATION.classify_template({
            "runtimeBinding": "rust-so", "expressionLanguage": "lua", "expressionVersion": "5.3",
            "runtimeVersion": "0.5.14-beta",
        })
        missing, _ = MIGRATION.classify_template({
            "runtimeBinding": "rust-so", "expressionLanguage": "lua", "expressionVersion": "5.4",
        })
        self.assertEqual(active, "manual-decision")
        self.assertEqual(language, "manual-decision")
        self.assertEqual(missing, "manual-decision")
        ledger, _ = MIGRATION.classify_template({
            "runtimeBinding": "rust-so", "expressionLanguage": "lua", "expressionVersion": "5.4",
            "runtimeVersion": "0.5.14-beta", "status": "readyToStart",
            "startNodeId": "s", "currentNodeId": "s", "endNodeId": "d", "hasOperationLedger": True,
        })
        self.assertEqual(ledger, "manual-decision")
        with tempfile.TemporaryDirectory() as temporary:
            source = write_skill(Path(temporary) / "active", {"status": "waitingExternal", "activeWaitGroups": [{"id":"wait"}]})
            with self.assertRaisesRegex(ValueError, "no explicitly Lua 5.4"):
                MIGRATION.make_candidate(source, Path(temporary) / "candidate")
            wrong_version = write_skill(Path(temporary) / "wrong-version", {"runtimeVersion": "0.5.15-beta"})
            with self.assertRaisesRegex(ValueError, "differs from package lock"):
                MIGRATION.make_candidate(wrong_version, Path(temporary) / "wrong-candidate")

    def test_preview_hash_is_required_to_match_current_source(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            source = write_skill(Path(temporary) / "preview-skill")
            preview_path = Path(temporary) / "preview.json"
            MIGRATION.write_json_new(preview_path, MIGRATION.preview(source))
            (source / "SKILL.md").write_text("changed after preview", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "source changed after preview"):
                MIGRATION.make_candidate(source, Path(temporary) / "candidate", preview_path)

    def test_verify_rejects_tampered_candidate_and_manifest_paths(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            temp = Path(temporary)
            source = write_skill(temp / "sample-skill")
            candidate = temp / "candidate" / "sample-skill"
            MIGRATION.make_candidate(source, candidate)
            template = candidate / "assets/so-workflow/sample-skill--so-template.lua.json"
            template.write_text(template.read_text(encoding="utf-8") + " ", encoding="utf-8")
            manifest = json.loads((candidate / ".loom-migration-manifest.json").read_text(encoding="utf-8"))
            marker = temp / "apphost-was-started"
            apphost = temp / "apphost"
            apphost.write_text(f"#!/bin/sh\ntouch '{marker}'\n", encoding="utf-8")
            apphost.chmod(0o755)
            with self.assertRaisesRegex(ValueError, "candidate file was modified"):
                MIGRATION.verify_candidate(source, candidate, apphost)
            self.assertFalse(marker.exists(), "tampered candidate must be rejected before apphost start")
            empty_templates = dict(manifest)
            empty_templates["candidateTemplates"] = []
            with self.assertRaisesRegex(ValueError, "template list is empty"):
                MIGRATION.validate_manifest(source, candidate, empty_templates)
            empty_sources = dict(manifest)
            empty_sources["sourceFiles"] = []
            with self.assertRaisesRegex(ValueError, "source file list is empty"):
                MIGRATION.validate_manifest(source, candidate, empty_sources)
            manifest["candidateFiles"][0]["path"] = "../escape.json"
            with self.assertRaisesRegex(ValueError, "path traversal"):
                MIGRATION.validate_manifest(source, candidate, manifest)

    def test_portable_contract_root_is_either_owner_or_input_bound(self) -> None:
        for fields, supported in [
            ({"assetRootPath": "."}, True),
            ({"assetRootInput": "target_skill_path"}, True),
            ({"assetRootPath": ".", "assetRootInput": "target_skill_path"}, False),
            ({"assetRootPath": "../another-skill"}, False),
            ({"assetRootInput": "unrelated_field"}, False),
            ({}, False),
        ]:
            with self.subTest(fields=fields), tempfile.TemporaryDirectory() as temporary:
                binding = dict(path="assets/so-workflow/contract.json", **fields)
                source = write_skill(Path(temporary) / "source", {"contractBinding": binding})
                candidate = Path(temporary) / "candidate"
                manifest = MIGRATION.make_candidate(source, candidate)
                if supported:
                    MIGRATION.validate_manifest(source, candidate, manifest)
                else:
                    with self.assertRaisesRegex(ValueError, "contract-root input"):
                        MIGRATION.validate_manifest(source, candidate, manifest)

    def test_rejects_unsafe_contract_path_before_candidate_compile(self) -> None:
        with tempfile.TemporaryDirectory() as temporary:
            source = write_skill(Path(temporary) / "bad-contract")
            path = source / "assets/so-workflow/bad-contract--so-template.lua.json"
            doc = json.loads(path.read_text(encoding="utf-8"))
            doc["contractBinding"]["path"] = "../escape.json"
            path.write_text(json.dumps(doc), encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "path traversal"):
                MIGRATION.make_candidate(source, Path(temporary) / "candidate")



    def test_safe_lua_templates_have_no_migration_lint_diagnostics(self) -> None:
        for source in SAMPLES:
            template = next(path for path in (source / "assets/so-workflow").glob("*so-template.lua.json"))
            diagnostics = MIGRATION.workflow_facts(template)["migrationDiagnostics"]
            self.assertEqual(diagnostics, [], str(template))

    def test_validation_gate_csharp_syntax_and_missing_fields_require_review(self) -> None:
        gate = {
            "description": "check",
            "passExpression": {"kind": "predicate", "resultType": "bool", "source": 'return ctx:has("approved")'},
            "migrationNotes": {"fallbackExpression": {"source": 'return context.Get<bool>("approved");'}},
            "requiredOutputFamilies": [],
            "requiredMachineReadableOutputFamilies": [],
            "requiredHumanReviewableOutputFamilies": [],
            "valueSemantics": {},
            "instanceBinding": "current_workflow_instance",
            "failureGuidance": {"summary": "fail", "nextAction": "review", "evidenceReferences": []},
        }
        with tempfile.TemporaryDirectory() as temporary:
            source = write_skill(Path(temporary) / "gate-csharp", {"validation": {"gates": {"gate.sample": gate}}})
            template = next((source / "assets/so-workflow").glob("*so-template.lua.json"))
            facts = MIGRATION.workflow_facts(template)
            codes = {item["code"] for item in facts["migrationDiagnostics"]}
            self.assertIn("gate_csharp_syntax_residue", codes)
            self.assertEqual(MIGRATION.classify_template(facts)[0], "manual-decision")

            gate.pop("requiredOutputFamilies")
            source = write_skill(Path(temporary) / "gate-missing", {"validation": {"gates": {"gate.sample": gate}}})
            template = next((source / "assets/so-workflow").glob("*so-template.lua.json"))
            codes = {item["code"] for item in MIGRATION.workflow_facts(template)["migrationDiagnostics"]}
            self.assertIn("gate_fields_missing", codes)

    def test_first_pass_multi_guard_missing_or_overlapping_guards_require_review(self) -> None:
        nodes = {
            "state.start": {"groups": [{"strategy": "firstPass", "transitionIds": ["t.one", "t.two"]}]},
            "t.one": {"guardExpression": {"source": 'return ctx:has("decision")'}},
            "t.two": {"guardExpression": {"source": 'return ctx:has("decision")'}},
        }
        with tempfile.TemporaryDirectory() as temporary:
            source = write_skill(Path(temporary) / "overlap", {"nodes": nodes})
            template = next((source / "assets/so-workflow").glob("*so-template.lua.json"))
            facts = MIGRATION.workflow_facts(template)
            codes = {item["code"] for item in facts["migrationDiagnostics"]}
            self.assertIn("first_pass_duplicate_guard", codes)
            self.assertEqual(MIGRATION.classify_template(facts)[0], "manual-decision")

            nodes["t.two"] = {}
            source = write_skill(Path(temporary) / "missing-guard", {"nodes": nodes})
            template = next((source / "assets/so-workflow").glob("*so-template.lua.json"))
            codes = {item["code"] for item in MIGRATION.workflow_facts(template)["migrationDiagnostics"]}
            self.assertIn("first_pass_guard_missing", codes)

if __name__ == "__main__":
    unittest.main()
