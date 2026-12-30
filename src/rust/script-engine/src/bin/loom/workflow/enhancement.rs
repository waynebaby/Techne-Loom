//! Only templates opting into enhancement evidence checks use this protocol.
//! Existing workflow instances keep their original handoff contract.
use super::*;
use std::path::PathBuf;

fn enabled(w: &V) -> bool {
    w["taskType"] == "skill_enhancement"
        && w["nodes"]["transition.draft_template"]["command"]["parameters"]["enhancementEvidence"]
            == "targetCandidate"
}

pub(in super::super) fn bind_run(w: &mut V, before: &V, path: &Path) -> Result<()> {
    if !enabled(w) {
        return Ok(());
    }
    let file = json!(std::path::absolute(path)?);
    if let Some(original) = w["executionEvents"][0].get("workflow_file")
        && original != &file
    {
        return Err("workflow_file must remain the original enhancement instance".into());
    }
    let ctx = &w["context"];
    if let Some(supplied) = ctx.get("workflow_file")
        && supplied != &file
    {
        return Err("workflow_file must match the absolute --workflow-file path".into());
    }
    let target = Path::new(field(ctx, "target_skill_path")?);
    if before["context"]["target_skill_path"] != ctx["target_skill_path"]
        && (before["status"] != "readyToStart" || before["context"]["target_skill_path"] != ".")
    {
        return Err("cannot replace the bound target_skill_path".into());
    }
    if !target.is_absolute() || !target.join("SKILL.md").is_file() {
        return Err(
            "target_skill_path must be an absolute skill directory containing SKILL.md".into(),
        );
    }
    let owner = Path::new(field(&w["contractBinding"], "assetRootPath")?);
    let cross = target.canonicalize()? != owner.canonicalize()?;
    if before["status"] == "readyToStart" {
        identify(w, cross)?;
        w["context"]["workflow_file"] = file;
    }
    Ok(())
}

pub(in super::super) fn identify(w: &mut V, cross: bool) -> Result<()> {
    if cross && w["workflowKind"] == "so_self_bootstrap" {
        w["workflowKind"] = json!("target_skill_enhancement");
        if w["caseId"] == format!("{}-self-bootstrap", field(w, "ownerSkillSlug")?) {
            w["caseId"] = json!(format!(
                "target-skill-enhancement-{}",
                field(w, "instanceId")?
            ));
        }
    }
    Ok(())
}

fn target_file(target: &Path, value: &V, key: &str) -> Result<PathBuf> {
    let raw = Path::new(field(value, key)?);
    let path = target
        .join(raw)
        .canonicalize()
        .map_err(|_| format!("missing target file for {key}"))?;
    if !path.starts_with(target) || !path.is_file() {
        return Err(format!("{key} must resolve inside target_skill_path").into());
    }
    Ok(path)
}

fn candidate(w: &V, target: &Path, path: &Path) -> Result<V> {
    if !path.is_absolute() || !path.is_file() {
        return Err("workflow_template_json requires an absolute candidate file".into());
    }
    let file = path.canonicalize()?;
    native::outside(path)?;
    let draft: V = serde_json::from_slice(&fs::read(&file)?)?;
    validate_file(&draft, &file)?;
    if target.file_name().and_then(|s| s.to_str()) != Some(field(&draft, "ownerSkillSlug")?)
        || draft["status"] != "readyToStart"
        || draft["startNodeId"] != draft["currentNodeId"]
        || draft["runtimeVersion"] != w["runtimeVersion"]
        || draft["runtimeBinding"] != "rust-so"
        || draft["expressionBinding"]["language"] != "lua"
        || draft["expressionBinding"]["languageVersion"] != "5.4"
        || draft.get("operationLedger").is_some()
        || [
            "executionEvents",
            "history",
            "activeWaitGroups",
            "fanoutCancellationSignals",
        ]
        .iter()
        .any(|k| {
            draft
                .get(k)
                .is_some_and(|v| v.as_array().is_none_or(|a| !a.is_empty()))
        })
    {
        return Err("workflow_template_json must be a fresh target-owned Rust candidate".into());
    }
    let binding = &draft["contractBinding"];
    let root = Path::new(field(binding, "assetRootPath")?);
    if !root.is_absolute()
        || root.canonicalize()? != target
        || !contract_path(&draft)?.starts_with(target)
        || draft["context"].get("target_skill_path").is_some_and(|v| {
            v.as_str()
                .and_then(|s| Path::new(s).canonicalize().ok())
                .as_deref()
                != Some(target)
        })
    {
        return Err("candidate contract or context outside target_skill_path".into());
    }
    Ok(draft)
}

// A genuine target backup cannot justify diagrams from the controller audit.
fn check_compile(source: &Path, draft: &V, payload: &V) -> Result<()> {
    let backup = Path::new(field(payload, "workflow_json_backup")?);
    native::outside(backup)?;
    if !backup.is_absolute()
        || backup.file_name().and_then(|s| s.to_str()) != Some("workflow.json")
        || backup.canonicalize()? == source.canonicalize()?
        || serde_json::from_slice::<V>(&fs::read(backup)?)? != *draft
    {
        return Err("workflow_json_backup does not match the target candidate".into());
    }
    let audit = backup
        .parent()
        .ok_or("missing target audit directory")?
        .canonicalize()?;
    for (key, name) in [
        ("workflow_mermaid_md", "workflow.mermaid.md"),
        ("workflow_html", "workflow.html"),
        ("workflow_analysis_json", "workflow.analysis.json"),
        ("workflow_dataflow_json", "workflow.dataflow.json"),
    ] {
        let actual = Path::new(field(payload, key)?);
        if !actual.is_file() || actual.canonicalize()? != audit.join(name) {
            return Err(format!("{key} must belong to the target compile audit").into());
        }
    }
    let feedback =
        Path::new(field(&payload["workflow_compile_feedback"], "path")?).canonicalize()?;
    let report = audit.join("workflow.compile-feedback.json");
    if feedback != audit && feedback != report {
        return Err("workflow_compile_feedback must refer to the target audit".into());
    }
    let recorded: V = serde_json::from_slice(&fs::read(report)?)?;
    if recorded["status"] != "succeeded"
        || recorded["runtime"] != "rust-so"
        || recorded["runtime_version"] != draft["runtimeVersion"]
        || Path::new(field(&recorded, "candidate_path")?).canonicalize()?
            != source.canonicalize()?
    {
        return Err("compile feedback does not identify the target candidate".into());
    }
    Ok(())
}

pub(super) fn check(w: &V, tr: &V, original: &V, payload: &V) -> Result<()> {
    if !enabled(w) {
        return Ok(());
    }
    for key in ["target_skill_path", "workflow_file"] {
        if payload.get(key).is_some_and(|v| v != &original[key])
            || w["context"][key] != original[key]
        {
            return Err(format!("cannot replace the bound {key}").into());
        }
    }
    let Some(kind) = tr["command"]["parameters"]["enhancementEvidence"].as_str() else {
        return Ok(());
    };
    let target = Path::new(field(original, "target_skill_path")?).canonicalize()?;
    let file = field(&w["executionEvents"][0], "workflow_file")?;
    match kind {
        "targetAssets" | "sharedReview" => {
            let data = &payload[field(&tr["command"]["parameters"], "resumeOutputKey")?];
            for key in ["checkedInAssetRoot", "target_skill_path"] {
                if let Some(root) = data.get(key)
                    && root
                        .as_str()
                        .and_then(|s| Path::new(s).canonicalize().ok())
                        .as_deref()
                        != Some(&target)
                {
                    return Err(format!("{key} must identify target_skill_path").into());
                }
            }
            if data.get("workflow_file").is_some_and(|v| v != file) {
                return Err("shared workflow_file must identify the active enhancement".into());
            }
            if kind == "targetAssets" && data.get("checkedInAssetRoot").is_none() {
                return Err("missing checkedInAssetRoot".into());
            }
            let contract = &data["target_skill_contract_evidence"];
            if contract.get("path").is_some() {
                target_file(&target, contract, "path")?;
            }
            for asset in list(data, "checkedInAssets")? {
                target_file(&target, asset, "path")?;
            }
        }
        "targetCandidate" => {
            candidate(
                w,
                &target,
                Path::new(field(payload, "workflow_template_json")?),
            )?;
        }
        "targetCompile" => {
            let source = Path::new(field(original, "workflow_template_json")?);
            let draft = candidate(w, &target, source)?;
            if payload["workflow_compile_feedback"]["status"] == "succeeded" {
                check_compile(source, &draft, payload)?;
            }
        }
        "activeInstance" if payload["workflow_runtime_copy_json"] != file => {
            return Err(
                "workflow_runtime_copy_json must be the active enhancement instance".into(),
            );
        }
        "activeLog" => {
            if payload["event_log_file"] != format!("{file}.events.jsonl") {
                return Err("event_log_file must belong to the active enhancement instance".into());
            }
            for key in [
                "workflow_mermaid_md",
                "workflow_html",
                "workflow_analysis_json",
                "workflow_dataflow_json",
            ] {
                if payload[key] != original[key] {
                    return Err(format!("{key} must match the approved target compile").into());
                }
            }
        }
        "targetFiles" => {
            let manifest = Path::new(field(payload, "completion_manifest_reference")?);
            native::outside(manifest)?;
            if !manifest.is_absolute() || !manifest.is_file() {
                return Err("completion_manifest_reference must be an external file".into());
            }
            let mut files = HashSet::new();
            for (key, expected) in [
                ("checked_in_skill_markdown_asset", Some("SKILL.md")),
                (
                    "checked_in_package_lock_asset",
                    Some("assets/so-workflow/so-package-lock.json"),
                ),
                ("governance_notes_md", None),
                ("node_to_file_map", None),
            ] {
                let raw = field(payload, key)?;
                if Path::new(raw).is_absolute() || expected.is_some_and(|e| e != raw) {
                    return Err(format!("{key} requires a target-relative path").into());
                }
                if !files.insert(target_file(&target, payload, key)?) {
                    return Err(format!("{key} must identify a distinct target file").into());
                }
            }
        }
        "activeInstance" => {}
        _ => return Err("unknown enhancementEvidence".into()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> V {
        json!({
            "taskType":"skill_enhancement", "workflowKind":"so_self_bootstrap",
            "ownerSkillSlug":"sample", "caseId":"sample-self-bootstrap","instanceId":"outer",
            "nodes":{"transition.draft_template":{"command":{"parameters":{"enhancementEvidence":"targetCandidate"}}}}
        })
    }

    #[test]
    fn classification_keeps_caller_case_across_repeated_bindings() {
        for case in [
            "explicit",
            "sample",
            "other-self-bootstrap",
            "case.enhancement-handoff-smoke",
        ] {
            let mut w = example();
            w["caseId"] = json!(case);
            identify(&mut w, true).unwrap();
            assert_eq!(w["workflowKind"], "target_skill_enhancement");
            identify(&mut w, true).unwrap();
            assert_eq!(w["caseId"], case);
        }
    }

    #[test]
    fn no_reclassification_or_new_checks_for_stored_or_unrelated_sessions() {
        for (key, value) in [
            ("nodes", json!({})),
            (
                "nodes",
                json!({"transition.draft_template":{"command":{"parameters":{}}}}),
            ),
            ("taskType", json!("business")),
            ("nodes", V::Null),
        ] {
            let mut w = example();
            w[key] = value;
            let before = w.clone();
            bind_run(&mut w, &before, Path::new("old.json")).unwrap();
            check(
                &w,
                &json!({}),
                &json!({}),
                &json!({"target_skill_path":"other"}),
            )
            .unwrap();
            assert_eq!(w, before);
        }
    }

    #[test]
    fn resuming_cannot_redirect_the_target_or_the_enhancement_instance() {
        let mut w = example();
        let ctx = json!({"target_skill_path":"target","workflow_file":"original"});
        w["context"] = ctx.clone();
        for delta in [
            json!({"target_skill_path":"other"}),
            json!({"target_skill_path":null}),
            json!({"workflow_file":"other"}),
            json!({"workflow_file":123}),
        ] {
            assert!(check(&w, &json!({}), &ctx, &delta).is_err());
        }
        check(&w, &json!({}), &ctx, &ctx).unwrap();
    }

    #[test]
    fn root_and_file_identity_are_pinned_before_dispatch() {
        let mut before = example();
        before["status"] = json!("waitingExternal");
        before["context"] = json!({"target_skill_path":"original"});
        let path = Path::new("active.json");
        for target in [json!("other"), json!("."), json!(""), V::Null] {
            let mut w = before.clone();
            w["context"]["target_skill_path"] = target;
            assert!(bind_run(&mut w, &before, path).is_err());
        }
        before["executionEvents"] = json!([{"workflow_file":"different.json"}]);
        assert!(
            bind_run(&mut before.clone(), &before, path)
                .unwrap_err()
                .to_string()
                .contains("workflow_file")
        );
    }

    #[test]
    fn target_evidence_accepts_target_paths_but_rejects_lookalikes() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../.agents/skills")
            .canonicalize()
            .unwrap();
        let target = base.join("loom-plan-execution");
        let owner = base.join("loom-skill-enhancement");
        for relative in [
            "SKILL.md",
            "assets/so-workflow/so-package-lock.json",
            "assets/so-workflow/node-to-file-map.md",
            "assets/so-workflow/contract.json",
        ] {
            for valid in [json!(relative), json!(target.join(relative))] {
                assert_eq!(
                    target_file(&target, &json!({"path":valid}), "path").unwrap(),
                    target.join(relative)
                );
            }
            for bad in [
                json!(owner.join(relative)),
                json!(format!("../loom-skill-enhancement/{relative}")),
                json!(base.join(relative)),
                json!("assets"),
            ] {
                assert!(target_file(&target, &json!({"path":bad}), "path").is_err());
            }
        }
    }
}
