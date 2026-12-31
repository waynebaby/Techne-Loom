#!/usr/bin/env python3
"""Inspect, preview, isolate, verify, and check rollback for Loom skill migrations."""
from __future__ import annotations

import argparse
import hashlib
import re
import json
import shutil
import os
import subprocess
import tempfile
import sys
from pathlib import Path, PurePosixPath, PureWindowsPath
from typing import Any

SCHEMA = "loom.skill-migration.v1"


def digest(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def safe_relative(root: Path, path: Path) -> str:
    resolved = path.resolve(strict=True)
    if not resolved.is_relative_to(root.resolve(strict=True)):
        raise ValueError(f"path escapes skill root: {path}")
    return resolved.relative_to(root.resolve(strict=True)).as_posix()


def json_root(path: Path) -> dict[str, Any] | None:
    try:
        value = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, UnicodeError, json.JSONDecodeError):
        return None
    return value if isinstance(value, dict) else None


def migration_lint(doc: dict[str, Any]) -> list[dict[str, str]]:
    """Flag syntax and routing risks that make an unchanged Lua copy unsafe to trust."""
    diagnostics: list[dict[str, str]] = []

    def report(code: str, path: str, message: str) -> None:
        diagnostics.append({"code": code, "path": path, "message": message})

    def expression_texts(value: Any, path: str, expression_scope: bool = False) -> list[tuple[str, str]]:
        found: list[tuple[str, str]] = []
        if isinstance(value, dict):
            for key, child in value.items():
                next_path = f"{path}.{key}"
                next_scope = expression_scope or "expression" in str(key).lower()
                found.extend(expression_texts(child, next_path, next_scope))
        elif isinstance(value, list):
            for index, child in enumerate(value):
                found.extend(expression_texts(child, f"{path}[{index}]", expression_scope))
        elif expression_scope and isinstance(value, str) and value.strip():
            found.append((path, value))
        return found

    validation = doc.get("validation")
    if validation is not None:
        if not isinstance(validation, dict) or not isinstance(validation.get("gates"), dict) or not validation["gates"]:
            report("gate_catalog_missing", "validation.gates", "Validation gates are missing or malformed; manual contract review is required.")
        else:
            gate_keys = {
                "description", "failureGuidance", "instanceBinding", "passExpression",
                "requiredHumanReviewableOutputFamilies", "requiredMachineReadableOutputFamilies",
                "requiredOutputFamilies", "valueSemantics",
            }
            for gate_id, gate in validation["gates"].items():
                path = f"validation.gates.{gate_id}"
                if not isinstance(gate, dict):
                    report("gate_shape_invalid", path, "Gate must be an object.")
                    continue
                missing = sorted(gate_keys - set(gate))
                if missing:
                    report("gate_fields_missing", path, f"Gate is missing required fields: {', '.join(missing)}.")
                expression = gate.get("passExpression")
                if not isinstance(expression, dict) or not isinstance(expression.get("source"), str) or not expression["source"].strip():
                    report("gate_expression_missing", f"{path}.passExpression", "Gate requires a non-empty passExpression.source.")
                    continue
                if expression.get("kind") != "predicate" or expression.get("resultType") != "bool":
                    report("gate_expression_contract_invalid", f"{path}.passExpression", "Gate expression must be a boolean predicate.")
                csharp_patterns = (
                    r"\bcontext\.(?:Get|Has|Set)\s*<",
                    r"\bString\.IsNullOr",
                    r"\bTask\s*<",
                    r"\bvar\s+\w+\s*=",
                    r"=>",
                    r"\?\?",
                    r"\?\.",
                    r";\s*(?:$|\n)",
                    r"\breturn\s+(?:true|false)\s*;",
                )
                for expression_path, source in expression_texts(gate, path):
                    if any(re.search(pattern, source, re.MULTILINE) for pattern in csharp_patterns):
                        report("gate_csharp_syntax_residue", expression_path,
                               "C# syntax remains in a Lua-bound validation gate; preserve the source and require manual migration review.")
                        break

    nodes = doc.get("nodes")
    if not isinstance(nodes, dict):
        return diagnostics
    for state_id, state in nodes.items():
        if not isinstance(state, dict) or not isinstance(state.get("groups"), list):
            continue
        for group_index, group in enumerate(state["groups"]):
            if not isinstance(group, dict):
                continue
            transition_ids = group.get("transitionIds")
            if not isinstance(transition_ids, list) or len(transition_ids) < 2:
                continue
            if group.get("strategy", "firstPass") != "firstPass":
                continue
            group_path = f"nodes.{state_id}.groups[{group_index}]"
            if "strategy" not in group:
                report("first_pass_strategy_missing", f"{group_path}.strategy",
                       "A multi-transition group omits strategy and may default to firstPass; review all guards for simultaneous matches.")
            sources: list[tuple[str, str]] = []
            has_missing = False
            for transition_id in transition_ids:
                transition = nodes.get(transition_id) if isinstance(transition_id, str) else None
                guard = transition.get("guardExpression") if isinstance(transition, dict) else None
                source = guard.get("source") if isinstance(guard, dict) else None
                if not isinstance(source, str) or not source.strip():
                    has_missing = True
                    report("first_pass_guard_missing", f"{group_path}.{transition_id}",
                           "A multi-transition firstPass group has a missing guard; an unconditional branch can win before the intended route.")
                    continue
                sources.append((transition_id, source.strip()))
            if has_missing:
                continue
            unconditional = [index for index, (_, source) in enumerate(sources)
                             if re.fullmatch(r"return\s+true\s*", source, re.IGNORECASE)]
            if any(index != len(sources) - 1 for index in unconditional):
                report("first_pass_unconditional_order", group_path,
                       "An unconditional true guard appears before another firstPass branch and makes that later branch unreachable.")
            by_source: dict[str, str] = {}
            for transition_id, source in sources:
                if re.fullmatch(r"return\s+true\s*", source, re.IGNORECASE):
                    continue
                if source in by_source:
                    report("first_pass_duplicate_guard", group_path,
                           f"Transitions '{by_source[source]}' and '{transition_id}' have identical guards and can pass together.")
                    break
                by_source[source] = transition_id
    return diagnostics


def workflow_facts(path: Path) -> dict[str, Any]:
    doc = json_root(path)
    if doc is None:
        return {"parse": "invalid-json"}
    expression = doc.get("expressionBinding")
    expression = expression if isinstance(expression, dict) else {}
    return {
        "runtimeBinding": doc.get("runtimeBinding"),
        "runtimeVersion": doc.get("runtimeVersion"),
        "expressionLanguage": expression.get("language"),
        "expressionVersion": expression.get("languageVersion"),
        "ownerSkillSlug": doc.get("ownerSkillSlug"),
        "contractBinding": doc.get("contractBinding"),
        "status": doc.get("status"),
        "startNodeId": doc.get("startNodeId"),
        "currentNodeId": doc.get("currentNodeId"),
        "endNodeId": doc.get("endNodeId"),
        "history": doc.get("history"),
        "operationLedger": doc.get("operationLedger"),
        "activeWaitGroups": doc.get("activeWaitGroups"),
        "fanoutCancellationSignals": doc.get("fanoutCancellationSignals"),
        "hasOperationLedger": "operationLedger" in doc,
        "migrationDiagnostics": migration_lint(doc),
    }


def classify_template(facts: dict[str, Any]) -> tuple[str, str]:
    if facts.get("runtimeBinding") == "rust-so" and facts.get("expressionLanguage") == "lua":
        diagnostics = facts.get("migrationDiagnostics") or []
        if diagnostics:
            first = diagnostics[0]
            return "manual-decision", f"Migration lint {first['code']} at {first['path']}: {first['message']}"
        if facts.get("expressionVersion") != "5.4":
            return "manual-decision", "Only the explicit Lua 5.4 binding is supported by this prototype."
        if not facts.get("runtimeVersion"):
            return "manual-decision", "Template runtimeVersion is missing; exact-version verification is impossible."
        if facts.get("status") not in {"drafting", "readyToStart"}:
            return "manual-decision", "Only unstarted drafting or readyToStart templates are candidates."
        if not all(isinstance(facts.get(key), str) and facts[key] for key in ("startNodeId", "currentNodeId", "endNodeId")):
            return "manual-decision", "Unstarted workflow entry, current, or terminal state is missing."
        if facts["currentNodeId"] != facts["startNodeId"]:
            return "manual-decision", "Current node is not the declared start node."
        if facts.get("history") or facts.get("hasOperationLedger") or facts.get("activeWaitGroups") or facts.get("fanoutCancellationSignals"):
            return "manual-decision", "Execution history, ledger, wait, or fan-out state makes this an active copy."
        return "deterministic-copy", "Unstarted Lua 5.4 binding is explicit; no source translation is needed."
    if facts.get("expressionLanguage") == "csharp" or facts.get("runtimeBinding") in {"dotnet-so", "dotnet"}:
        return "manual-decision", "Preserve the C# implementation; semantics cannot be inferred from syntax or names."
    if facts.get("parse"):
        return "unsupported", "Template JSON could not be inspected."
    return "manual-decision", "Binding is missing or unsupported; preserve the source until its semantics are established."


def check_skill_files(root: Path) -> None:
    """Inspect the actual tree, including files outside an inventory or Git index."""
    for path in root.rglob("*"):
        name = path.name.casefold()
        if path.is_symlink() and not path.resolve(strict=True).is_relative_to(root.resolve(strict=True)):
            raise ValueError(f"skill files must not link to external tooling: {path.relative_to(root)}")
        python_file = name in {"__pycache__", "pyvenv.cfg"} or name.endswith(
            (".py", ".pyw", ".pyc", ".pyo", ".pyd", ".pyi", ".pyz", ".pyzw", ".ipynb", ".whl", ".egg")
        )
        if not python_file and path.is_file():
            with path.open("rb") as stream:
                header = stream.readline(1024).removeprefix(b"\xef\xbb\xbf")
            python_file = header.startswith(b"#!") and bool(re.search(
                rb"(?:^|[/\\\s!])(?:pythonw?|pypy)(?:\d+(?:\.\d+)*)?(?:\.exe)?(?:\s|$)", header, re.I
            ))
        if python_file:
            raise ValueError(f"keep Python files outside skill directories: {path.relative_to(root)}")


def inspect_skill(skill_root: Path) -> dict[str, Any]:
    root = skill_root.resolve(strict=True)
    if not root.is_dir():
        raise ValueError(f"skill root is not a directory: {root}")
    files: list[dict[str, Any]] = []
    templates: list[dict[str, Any]] = []
    lock_facts: list[dict[str, Any]] = []
    contract_facts: list[dict[str, Any]] = []
    for path in sorted(p for p in root.rglob("*") if p.is_file()):
        rel = safe_relative(root, path)
        lower = rel.lower()
        if path.is_symlink():
            files.append({"path": rel, "kind": "symlink", "action": "unsupported"})
            continue
        kind = None
        if path.name == "SKILL.md":
            kind = "installation-instructions"
        elif "lock" in path.name.lower() and path.suffix == ".json":
            kind = "package-lock"
            doc = json_root(path)
            lock_facts.append({"path": rel, "version": (doc.get("resolved_version") or doc.get("version")) if doc else None,
                               "implementation": doc.get("implementation") if doc else None,
                               "parse": "ok" if doc else "invalid-json"})
        elif "so-template" in lower and path.suffix == ".json":
            kind = "workflow-template"
            facts = workflow_facts(path)
            decision, reason = classify_template(facts)
            templates.append({"path": rel, **facts, "classification": decision, "reason": reason})
        elif path.name.lower().startswith("contract") and path.suffix == ".json":
            kind = "contract"
            doc = json_root(path)
            fields = []
            if doc and isinstance(doc.get("context_fields"), dict):
                raw_fields = doc["context_fields"].get("fields", [])
                if isinstance(raw_fields, list):
                    fields = [{"path": field.get("path"), "type": field.get("type"), "owner": field.get("owner")}
                              for field in raw_fields if isinstance(field, dict)]
            contract_facts.append({"path": rel, "schemaVersion": doc.get("context_fields", {}).get("schemaVersion") if doc else None,
                                   "contextFields": fields, "parse": "ok" if doc else "invalid-json"})
        elif "bootstrap" in lower or "install" in path.name.lower() or "setup" in path.name.lower():
            kind = "bootstrap-or-install"
        elif "mcp" in path.name.lower() or path.suffix.lower() in {".mcp", ".mcp.json"}:
            kind = "mcp-configuration-or-reference"
        elif "/reference/" in f"/{lower}/":
            kind = "reference"
        if kind:
            files.append({"path": rel, "kind": kind, "sha256": digest(path)})
    skill_slug = root.name
    user_owned = [field for contract in contract_facts for field in contract["contextFields"]
                  if field.get("owner") in {"user", "caller"}]
    return {
        "schemaVersion": SCHEMA,
        "skillRoot": str(root),
        "skillSlug": skill_slug,
        "skillFilePresent": (root / "SKILL.md").is_file(),
        "locks": lock_facts,
        "module": "Skill Orchestrator (SO)",
        "targetRid": "not persisted; detect one supported host RID at runtime",
        "contracts": contract_facts,
        "templates": templates,
        "files": files,
        "legacyEntrypoints": [row["path"] for row in files if row["kind"] in {"bootstrap-or-install", "mcp-configuration-or-reference"}],
        "userOwnedFields": user_owned,
        "ridPolicy": "host-detected; no RID is persisted in skill state",
    }


def preview(skill_root: Path) -> dict[str, Any]:
    inventory = inspect_skill(skill_root)
    actions = []
    for template in inventory["templates"]:
        actions.append({"path": template["path"], "classification": template["classification"],
                        "action": "copy unchanged" if template["classification"] == "deterministic-copy" else "preserve unchanged",
                        "reason": template["reason"]})
    for row in inventory["files"]:
        if row["kind"] in {"installation-instructions", "package-lock", "contract", "bootstrap-or-install", "mcp-configuration-or-reference", "reference"}:
            actions.append({"path": row["path"], "classification": "preserve", "action": "copy unchanged",
                            "reason": "Keep installation, lock, contract, bootstrap, MCP, and reference facts intact."})
    lock_versions = {row["version"] for row in inventory["locks"] if row.get("version")}
    conflicts = []
    for template in inventory["templates"]:
        version = template.get("runtimeVersion")
        if lock_versions and version and version not in lock_versions:
            conflicts.append({"path": template["path"], "risk": "template runtimeVersion differs from package lock",
                              "templateVersion": version, "lockVersions": sorted(lock_versions)})
        if template.get("classification") != "deterministic-copy":
            conflicts.append({"path": template["path"], "risk": template["reason"]})
    return {"schemaVersion": SCHEMA, "mode": "dry-run", "skillRoot": inventory["skillRoot"],
            "sourceInventory": inventory, "actions": actions, "conflicts": conflicts,
            "sourceWrite": False,
            "limits": ["No C# source translation", "No inferred ownership or command semantics", "No active WorkflowInstance migration"]}


def write_json_new(path: Path, value: Any) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("x", encoding="utf-8", newline="\n") as stream:
        json.dump(value, stream, ensure_ascii=False, indent=2)
        stream.write("\n")


def safe_relative_path(text: str) -> PurePosixPath:
    if (not isinstance(text, str) or not text or "\\" in text or PureWindowsPath(text).drive
            or any(part in {"", ".", ".."} for part in text.split("/"))):
        raise ValueError(f"path traversal or invalid relative path rejected: {text!r}")
    path = PurePosixPath(text)
    if path.is_absolute() or any(part in {"", ".", ".."} for part in path.parts):
        raise ValueError(f"path traversal or absolute path rejected: {text}")
    return path


def resolved_child(root: Path, relative: str, *, must_exist: bool = True) -> Path:
    rel = safe_relative_path(relative)
    child = root.joinpath(*rel.parts).resolve(strict=must_exist)
    if not child.is_relative_to(root.resolve(strict=True)):
        raise ValueError(f"relative path escapes selected root: {relative}")
    return child


def ensure_unstarted(doc: dict[str, Any], path: str) -> None:
    if doc.get("status") not in {"drafting", "readyToStart"}:
        raise ValueError(f"active/non-draft workflow rejected: {path}")
    if not all(isinstance(doc.get(key), str) and doc[key] for key in ("startNodeId", "currentNodeId", "endNodeId")):
        raise ValueError(f"workflow entry, current, or terminal state is missing: {path}")
    if doc.get("currentNodeId") != doc.get("startNodeId"):
        raise ValueError(f"workflow has advanced beyond its start node: {path}")
    if doc.get("history") or "operationLedger" in doc or doc.get("activeWaitGroups") or doc.get("fanoutCancellationSignals"):
        raise ValueError(f"workflow execution state is present: {path}")


def validate_preview(root: Path, preview_path: Path) -> dict[str, Any]:
    preview_doc = json.loads(preview_path.read_text(encoding="utf-8"))
    if preview_doc.get("schemaVersion") != SCHEMA or preview_doc.get("mode") != "dry-run":
        raise ValueError("preview file is not a Loom migration dry-run report")
    if Path(preview_doc.get("skillRoot", "")).resolve() != root.resolve():
        raise ValueError("preview report belongs to a different source root")
    rows = preview_doc.get("sourceInventory", {}).get("files")
    if not isinstance(rows, list) or not rows:
        raise ValueError("preview report has no source inventory hashes")
    for row in rows:
        source = resolved_child(root, row.get("path"))
        if digest(source) != row.get("sha256"):
            raise ValueError(f"source changed after preview: {row.get('path')}")
    return preview_doc


def make_candidate(skill_root: Path, destination: Path, preview_path: Path | None = None) -> dict[str, Any]:
    root = skill_root.resolve(strict=True)
    check_skill_files(root)
    inventory = inspect_skill(root)
    destination = destination.expanduser().absolute().resolve(strict=False)
    if destination == root or destination.is_relative_to(root):
        raise ValueError("candidate destination cannot be inside the source skill, including symlinked paths")
    if destination.exists():
        raise FileExistsError(f"candidate destination already exists: {destination}")
    preview_doc = validate_preview(root, preview_path) if preview_path else None
    lua_templates = [row for row in inventory["templates"] if row["classification"] == "deterministic-copy"]
    if not lua_templates:
        linted = [f"{row['path']}: {row['reason']}" for row in inventory["templates"]
                  if row.get("migrationDiagnostics")]
        details = " " + " ".join(linted) if linted else ""
        raise ValueError("no explicitly Lua 5.4 Rust SO template is eligible for an isolated candidate." + details)
    lock_versions = {row["version"] for row in inventory["locks"] if row.get("version")}
    if not lock_versions:
        raise ValueError("package lock has no resolved_version for exact template verification")
    for row in lua_templates:
        if row.get("runtimeVersion") not in lock_versions:
            raise ValueError(f"template runtimeVersion is missing or differs from package lock: {row['path']}")
        doc = json.loads(resolved_child(root, row["path"]).read_text(encoding="utf-8"))
        ensure_unstarted(doc, row["path"])
        binding = doc.get("contractBinding")
        if not isinstance(binding, dict) or not isinstance(binding.get("path"), str):
            raise ValueError(f"Lua candidate requires an explicit contract path: {row['path']}")
        source_contract = resolved_child(root, binding["path"])
        if not source_contract.is_file():
            raise ValueError(f"candidate contract is absent: {binding['path']}")
    destination.parent.mkdir(parents=True, exist_ok=True)
    destination.mkdir()
    selected = {row["path"] for row in inventory["files"] if row["kind"] in {
        "installation-instructions", "package-lock", "contract", "bootstrap-or-install",
        "mcp-configuration-or-reference", "reference"}}
    selected.update(row["path"] for row in lua_templates)
    snapshots = []
    for rel in sorted(selected):
        source = resolved_child(root, rel)
        target = destination.joinpath(*safe_relative_path(rel).parts)
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, target)
        snapshots.append({"path": rel, "sha256": digest(source)})
    template_paths = []
    verification_mappings = []
    for row in lua_templates:
        rel = row["path"]
        candidate_template = resolved_child(destination, rel)
        doc = json.loads(candidate_template.read_text(encoding="utf-8"))
        binding = doc.get("contractBinding")
        if not isinstance(binding, dict) or not isinstance(binding.get("path"), str):
            raise ValueError(f"Lua candidate requires an explicit contract path: {rel}")
        contract_path = safe_relative_path(binding["path"])
        expected_contract = destination.joinpath(*contract_path.parts).resolve(strict=True)
        if not expected_contract.is_relative_to(destination.resolve(strict=True)) or not expected_contract.is_file():
            raise ValueError(f"contract path is absent or escapes candidate root: {binding['path']}")
        template_paths.append(rel)
        verification_mappings.append({"path": rel, "contractAssetRoot": str(destination.resolve()),
                                      "sourceBinding": binding.get("assetRootInput")})
    candidate_files = [{"path": rel, "sha256": digest(resolved_child(destination, rel))} for rel in sorted(selected)]
    manifest = {"schemaVersion": SCHEMA, "sourceRoot": str(root), "candidateRoot": str(destination.resolve()),
                "sourceFiles": snapshots, "candidateFiles": candidate_files, "candidateTemplates": template_paths,
                "previewPath": str(preview_path.resolve()) if preview_path else None,
                "previewSha256": digest(preview_path) if preview_path else None,
                "verificationMappings": verification_mappings,
                "sourceWrite": False}
    write_json_new(destination / ".loom-migration-manifest.json", manifest)
    return manifest


def validate_manifest(root: Path, candidate: Path, manifest: dict[str, Any]) -> None:
    if candidate == root or candidate.is_relative_to(root):
        raise ValueError("candidate root cannot be inside the source skill")
    if manifest.get("schemaVersion") != SCHEMA or Path(manifest.get("sourceRoot", "")).resolve() != root:
        raise ValueError("candidate manifest does not match selected source root")
    if Path(manifest.get("candidateRoot", "")).resolve() != candidate:
        raise ValueError("candidate manifest does not match selected candidate root")
    source_files = manifest.get("sourceFiles")
    candidate_files = manifest.get("candidateFiles")
    templates = manifest.get("candidateTemplates")
    if not isinstance(source_files, list) or not source_files:
        raise ValueError("candidate manifest source file list is empty")
    if not isinstance(candidate_files, list) or not candidate_files:
        raise ValueError("candidate manifest candidate file list is empty")
    if not isinstance(templates, list) or not templates:
        raise ValueError("candidate manifest template list is empty")
    source_paths = set()
    for row in source_files:
        if not isinstance(row, dict):
            raise ValueError("candidate manifest source entry must be an object")
        rel = row.get("path")
        if rel in source_paths:
            raise ValueError(f"duplicate source path in candidate manifest: {rel}")
        source_paths.add(rel)
        if digest(resolved_child(root, rel)) != row.get("sha256"):
            raise ValueError(f"source file changed since candidate creation: {rel}")
    candidate_paths = set()
    for row in candidate_files:
        if not isinstance(row, dict):
            raise ValueError("candidate manifest file entry must be an object")
        rel = row.get("path")
        if rel in candidate_paths:
            raise ValueError(f"duplicate candidate path in manifest: {rel}")
        candidate_paths.add(rel)
        if digest(resolved_child(candidate, rel)) != row.get("sha256"):
            raise ValueError(f"candidate file was modified after creation: {rel}")
    for rel in templates:
        safe_relative_path(rel)
        if rel not in candidate_paths:
            raise ValueError(f"candidate template is not in verified file list: {rel}")
        path = resolved_child(candidate, rel)
        doc = json.loads(path.read_text(encoding="utf-8"))
        ensure_unstarted(doc, rel)
        facts = workflow_facts(path)
        classification, _ = classify_template(facts)
        if classification != "deterministic-copy":
            raise ValueError(f"candidate template binding, language, version, or state is not eligible: {rel}")
        binding = doc.get("contractBinding")
        if isinstance(binding, dict):
            contract_rel = binding.get("path")
            if not isinstance(contract_rel, str):
                raise ValueError(f"candidate template has an invalid contract path: {rel}")
            contract_path = resolved_child(candidate, contract_rel)
            if contract_rel not in candidate_paths or not contract_path.is_file():
                raise ValueError(f"candidate contract is absent or not in the verified file list: {rel}")
            input_bound = binding.get("assetRootInput") == "target_skill_path" and "assetRootPath" not in binding
            owner_bound = binding.get("assetRootPath") == "." and "assetRootInput" not in binding
            if not (input_bound or owner_bound):
                raise ValueError(f"unsupported external contract-root input for candidate compile: {rel}")
    preview_path = manifest.get("previewPath")
    preview_hash = manifest.get("previewSha256")
    if (preview_path is None) != (preview_hash is None):
        raise ValueError("candidate manifest preview identity is incomplete")
    if preview_path is not None and digest(Path(preview_path).resolve(strict=True)) != preview_hash:
        raise ValueError("reviewed preview report changed after candidate creation")


def verify_candidate(skill_root: Path, candidate_root: Path, apphost: Path) -> dict[str, Any]:
    root = skill_root.resolve(strict=True)
    candidate = candidate_root.resolve(strict=True)
    check_skill_files(candidate)
    manifest_path = candidate / ".loom-migration-manifest.json"
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    validate_manifest(root, candidate, manifest)
    app = apphost.resolve(strict=True)
    version_result = subprocess.run([str(app), "--version"], env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"}, check=False, capture_output=True, text=True)
    if version_result.returncode:
        raise RuntimeError(f"apphost --version failed: {version_result.stderr.strip()}")
    version = json.loads(version_result.stdout)
    if version.get("implementation") != "rust" or version.get("lua") != "5.4":
        raise ValueError("selected apphost does not identify the Rust Lua 5.4 runtime")
    before = {row["path"]: digest(resolved_child(root, row["path"])) for row in manifest["sourceFiles"]}
    compile_results = []
    for rel in manifest["candidateTemplates"]:
        candidate_template = resolved_child(candidate, rel)
        facts = workflow_facts(candidate_template)
        expected_version = facts.get("runtimeVersion")
        if not expected_version or expected_version != version.get("version"):
            compile_results.append({"path": rel, "exitCode": 2, "expectedRuntimeVersion": expected_version,
                                    "actualRuntimeVersion": version.get("version"),
                                    "stderr": "selected apphost version does not match template runtimeVersion"})
            continue
        binding = json.loads(candidate_template.read_text(encoding="utf-8")).get("contractBinding")
        if isinstance(binding, dict):
            compile_doc = json.loads(candidate_template.read_text(encoding="utf-8"))
            compile_doc["contractBinding"]["assetRootPath"] = str(candidate)
            compile_doc["contractBinding"].pop("assetRootInput", None)
            with tempfile.TemporaryDirectory(prefix="loom-skill-migration-verify-") as scratch:
                compile_input = Path(scratch) / candidate_template.name
                compile_input.write_text(json.dumps(compile_doc, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
                result = subprocess.run([str(app), "skill", "compile", "--workflow-file", str(compile_input)],
                                        env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"},
                                        check=False, capture_output=True, text=True)
        else:
            result = subprocess.run([str(app), "skill", "compile", "--workflow-file", str(candidate_template)],
                                    env={**os.environ, "LOOM_NO_COMPAT_HINT": "1"},
                                    check=False, capture_output=True, text=True)
        compile_results.append({"path": rel, "exitCode": result.returncode,
                                "stdout": result.stdout.strip(), "stderr": result.stderr.strip(),
                                "candidateSourceRewritten": False})
    validate_manifest(root, candidate, manifest)
    after = {row["path"]: digest(resolved_child(root, row["path"])) for row in manifest["sourceFiles"]}
    unchanged = before == after == {row["path"]: row["sha256"] for row in manifest["sourceFiles"]}
    return {"schemaVersion": SCHEMA, "mode": "verify", "apphost": str(app), "runtime": version,
            "candidateRoot": str(candidate), "compiles": compile_results, "sourceUnchanged": unchanged,
            "success": unchanged and all(row["exitCode"] == 0 for row in compile_results)}


def verify_rollback(skill_root: Path, candidate_root: Path) -> dict[str, Any]:
    root = skill_root.resolve(strict=True)
    candidate = candidate_root.resolve(strict=True)
    manifest = json.loads(resolved_child(candidate, ".loom-migration-manifest.json").read_text(encoding="utf-8"))
    validate_manifest(root, candidate, manifest)
    mismatches = []
    for row in manifest["sourceFiles"]:
        if digest(resolved_child(root, row["path"])) != row["sha256"]:
            mismatches.append(row["path"])
    return {"schemaVersion": SCHEMA, "mode": "rollback-check", "sourceRoot": str(root),
            "candidateRoot": str(candidate), "sourceUnchanged": not mismatches,
            "mismatchedSourceFiles": mismatches,
            "action": "candidate can be discarded; source was never rewritten" if not mismatches else "source changed after preview; do not restore automatically"}


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    for name in ("inspect", "migrate"):
        item = sub.add_parser(name)
        item.add_argument("--skill-root", type=Path, required=True)
        if name == "migrate":
            item.add_argument("--dry-run", action="store_true", required=True)
            item.add_argument("--report-file", type=Path)
    candidate = sub.add_parser("candidate")
    candidate.add_argument("--skill-root", type=Path, required=True)
    candidate.add_argument("--candidate-dir", type=Path, required=True)
    candidate.add_argument("--preview", type=Path)
    verify = sub.add_parser("verify")
    verify.add_argument("--skill-root", type=Path, required=True)
    verify.add_argument("--candidate-dir", type=Path, required=True)
    verify.add_argument("--apphost", type=Path, required=True)
    rollback = sub.add_parser("rollback")
    rollback.add_argument("--skill-root", type=Path, required=True)
    rollback.add_argument("--candidate-dir", type=Path, required=True)
    args = parser.parse_args(argv)
    try:
        result = (inspect_skill(args.skill_root) if args.command == "inspect" else
                  preview(args.skill_root) if args.command == "migrate" else
                  make_candidate(args.skill_root, args.candidate_dir, args.preview) if args.command == "candidate" else
                  verify_candidate(args.skill_root, args.candidate_dir, args.apphost) if args.command == "verify" else
                  verify_rollback(args.skill_root, args.candidate_dir))
    except (OSError, ValueError, RuntimeError, KeyError) as error:
        print(json.dumps({"schemaVersion": SCHEMA, "error": str(error)}, ensure_ascii=False), file=sys.stderr)
        return 2
    rendered = json.dumps(result, ensure_ascii=False, indent=2)
    report_path = getattr(args, "report_file", None)
    if report_path:
        report_target = report_path.expanduser().absolute().resolve(strict=False)
        if report_target.is_relative_to(args.skill_root.resolve(strict=True)):
            print("dry-run report cannot be written inside the source skill", file=sys.stderr)
            return 2
        write_json_new(report_target, result)
    print(rendered)
    return 0 if result.get("success", True) else 2


if __name__ == "__main__":
    raise SystemExit(main())
