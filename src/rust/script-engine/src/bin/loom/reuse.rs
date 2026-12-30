//! Verified reuse of a prior workflow audit step. Source provenance is always
//! recorded. Only renders produced by this run can attest to execution.
//! An unchanged copy remains explicitly non-official.
use super::*;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

pub(super) fn apply(args: &[String], output: &mut V) -> Result<()> {
    let source = option(args, "--reuse-audit-step");
    let reason = option(args, "--reuse-audit-reason");
    let verified_by = option(args, "--reuse-audit-verified-by");
    if source.is_none() && reason.is_none() && verified_by.is_none() {
        return Ok(());
    }
    let (Some(source), Some(reason), Some(verified_by)) = (source, reason, verified_by) else {
        return Err("--reuse-audit-step, --reuse-audit-reason, and --reuse-audit-verified-by must be supplied together".into());
    };
    if source.trim().is_empty() || reason.trim().is_empty() || verified_by.trim().is_empty() {
        return Err("audit reuse source, reason, and verifier must be non-empty".into());
    }
    let source_dir = fs::canonicalize(source)?;
    if !source_dir.is_dir() {
        return Err("audit reuse source must be a directory".into());
    }
    ensure_outside_skill(&source_dir)?;
    let fresh = output["frames"]
        .as_array()
        .and_then(|f| {
            f.iter().rev().find_map(|frame| {
                frame["payload"]["audit_artifacts"]
                    .as_object()
                    .map(|_| frame["payload"]["audit_artifacts"].clone())
            })
        })
        .ok_or("fresh CLI render artifacts are required for audit reuse")?;
    let fresh_dir = PathBuf::from(
        fresh["step_directory"]
            .as_str()
            .ok_or("fresh render is missing step_directory")?,
    );
    let fresh_dir = fs::canonicalize(fresh_dir)?;
    ensure_outside_skill(&fresh_dir)?;
    let output_root = fs::canonicalize(
        fresh["output_root"]
            .as_str()
            .ok_or("fresh render is missing output_root")?,
    )?;
    ensure_outside_skill(&output_root)?;
    let source_required = ["workflow.json", "workflow.mermaid.md", "workflow.html"];
    for name in source_required {
        if !source_dir.join(name).is_file() {
            return Err(format!("source audit step is incomplete: missing {name}").into());
        }
    }
    let current_workflow_path = fresh_dir.join("workflow.json");
    let source_workflow: V = serde_json::from_slice(&fs::read(source_dir.join("workflow.json"))?)?;
    let current_workflow: V = serde_json::from_slice(&fs::read(&current_workflow_path)?)?;
    let source_id = source_workflow["instanceId"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or("source workflow has no instanceId")?;
    if stable_projection(&source_workflow) != stable_projection(&current_workflow) {
        return Err("source audit step does not match the current workflow render inputs".into());
    }
    let source_files = available_source_files(&source_dir);
    let hashes = source_files
        .iter()
        .map(|name| Ok((name.clone(), sha(&source_dir.join(name))?)))
        .collect::<Result<BTreeMap<_, _>>>()?;
    // Matching pictures cannot attest to producer analysis. Older snapshots
    // may omit these reports or carry an unconditional success result.
    let mut renders_match = true;
    for name in [
        "workflow.mermaid.md",
        "workflow.html",
        "workflow.analysis.json",
        "workflow.dataflow.json",
    ] {
        let old = source_dir.join(name);
        let new = fresh_dir.join(name);
        if old.is_file() != new.is_file() || (old.is_file() && fs::read(old)? != fs::read(new)?) {
            renders_match = false;
            break;
        }
    }
    let origin = if renders_match {
        "verified-copy"
    } else {
        "fresh-runtime"
    };
    let copied: Vec<String> = if renders_match {
        source_files
            .iter()
            .filter(|n| n.as_str() != "workflow.json")
            .cloned()
            .collect()
    } else {
        vec![]
    };
    let replaced: Vec<String> = if renders_match {
        source_files
            .iter()
            .filter(|n| n.as_str() == "workflow.json")
            .cloned()
            .collect()
    } else {
        ["workflow.json", "workflow.mermaid.md", "workflow.html"]
            .into_iter()
            .chain(
                ["workflow.analysis.json", "workflow.dataflow.json"]
                    .into_iter()
                    .filter(|n| fresh_dir.join(n).is_file()),
            )
            .map(str::to_owned)
            .collect()
    };
    let workflow_id = output["frames"]
        .as_array()
        .and_then(|frames| {
            frames
                .iter()
                .rev()
                .find_map(|f| f["payload"]["instance_id"].as_str())
        })
        .unwrap_or(source_id);
    let action = fresh["action"].as_str().unwrap_or("runtime");
    let sequence = fresh["sequence"]
        .as_u64()
        .unwrap_or(0)
        .saturating_add(1)
        .max(1);
    let action = safe_segment(action);
    let destination = output_root
        .join(format!("wf-{}", safe_segment(workflow_id)))
        .join(format!("step-{sequence:04}-{action}"));
    fs::create_dir_all(destination.parent().ok_or("invalid audit destination")?)?;
    fs::create_dir(&destination)
        .map_err(|e| format!("cannot create audit reuse destination: {e}"))?;
    let copied_result = (|| -> Result<V> {
        for name in &copied {
            let src = source_dir.join(name);
            let dest = destination.join(name);
            fs::copy(&src, &dest)?;
            if hashes.get(name) != Some(&sha(&dest)?) {
                return Err(format!("audit reuse hash verification failed for {name}").into());
            }
        }
        for name in &replaced {
            fs::copy(fresh_dir.join(name), destination.join(name))?;
        }
        let manifest = json!({
            "source_step_directory": source_dir,
            "destination_step_directory": destination,
            "source_workflow_id": source_dir.parent().and_then(Path::file_name).map(|s| s.to_string_lossy().trim_start_matches("wf-").to_owned()),
            "source_instance_id": source_id,
            "workflow_id": workflow_id,
            "sequence": sequence,
            "action": action,
            "reason": reason,
            "verified_by": verified_by,
            "created_at_utc": ask::utc_text(ask::now_seconds()),
            "artifact_origin": origin,
            "official_execution_evidence": !renders_match,
            "source_hashes": hashes,
            "source_file_sha256":hashes,
            "copied_file_names": copied,
            "replaced_file_names": replaced
        });
        fs::write(
            destination.join("audit-reuse.json"),
            format!("{}\n", serde_json::to_string_pretty(&manifest)?),
        )?;
        Ok(manifest)
    })();
    let manifest = copied_result.inspect_err(|_| {
        let _ = fs::remove_dir_all(&destination);
    })?;
    let artifact = artifacts(&destination, &output_root, &manifest, renders_match)?;
    if let Some(frames) = output["frames"].as_array_mut()
        && let Some(frame) = frames
            .iter_mut()
            .rev()
            .find(|f| f["payload"].get("audit_artifacts").is_some())
    {
        if !renders_match {
            let summary = frame["payload"]["workflow_location_summary"]
                .as_str()
                .unwrap_or("");
            if !summary.contains("Mermaid render updated in this call.") {
                frame["payload"]["workflow_location_summary"] =
                    json!(format!("{summary} Mermaid render updated in this call."));
            }
        }
        frame["payload"]["audit_artifacts"] = artifact.clone();
        let links = [
            "mermaid_file",
            "html_file",
            "analysis_file",
            "dataflow_file",
            "workflow_backup_file",
            "compile_feedback_file",
            "reuse_manifest_file",
        ]
        .iter()
        .filter_map(|key| artifact.get(key).filter(|v| !v.is_null()))
        .map(file_uri)
        .collect::<Result<Vec<_>>>()?;
        frame["payload"]["must_show_to_user_files"] = json!(links);
    }
    Ok(())
}

fn option<'a>(args: &'a [String], key: &str) -> Option<&'a str> {
    args.windows(2)
        .find(|pair| pair[0] == key)
        .map(|pair| pair[1].as_str())
}
fn available_source_files(dir: &Path) -> Vec<String> {
    [
        "workflow.mermaid.md",
        "workflow.html",
        "workflow.json",
        "workflow.analysis.json",
        "workflow.dataflow.json",
        "workflow.compile-feedback.json",
        "summary.json",
    ]
    .into_iter()
    .filter(|name| dir.join(name).is_file())
    .map(str::to_owned)
    .collect()
}
fn stable_projection(workflow: &V) -> V {
    let mut stable = workflow.clone();
    stable["instanceId"] = json!("");
    stable["currentNodeId"] = json!("");
    stable["status"] = json!("readyToStart");
    stable["context"] = json!({});
    stable["history"] = json!([]);
    stable["version"] = json!(0);
    stable["activeWaitGroups"] = json!([]);
    stable["lastGateEvaluation"] = V::Null;
    for key in [
        "executionEvents",
        "operationLedger",
        "lastActivityUtc",
        "lastHeartbeatUtc",
        "leaseOwner",
        "leaseExpiresUtc",
    ] {
        stable[key] = V::Null;
    }
    if let Some(nodes) = stable["nodes"].as_object_mut() {
        for node in nodes.values_mut() {
            if node["$kind"] == "state" {
                node["entranceTime"] = V::Null;
            }
            if node.get("currentRetryCount").is_some() {
                node["currentRetryCount"] = json!(0);
            }
        }
    }
    stable
}
fn ensure_outside_skill(path: &Path) -> Result<()> {
    if path.ancestors().any(|p| p.join("SKILL.md").is_file()) {
        return Err("audit artifacts must be outside skill directories".into());
    }
    Ok(())
}
fn sha(path: &Path) -> Result<String> {
    Ok(ask::sha256(&fs::read(path)?))
}
fn safe_segment(text: &str) -> String {
    let value = text
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect::<String>();
    let value = value.trim_matches('-');
    if value.is_empty() {
        "runtime".to_owned()
    } else {
        value.to_owned()
    }
}
fn file_uri(path: &V) -> Result<String> {
    let path = path.as_str().ok_or("missing audit artifact path")?;
    if path.starts_with("file:///") {
        return Ok(path.to_owned());
    }
    render::file_url(Path::new(path))
}
fn artifacts(dir: &Path, root: &Path, provenance: &V, renders_match: bool) -> Result<V> {
    let id = &provenance["workflow_id"];
    let sequence = &provenance["sequence"];
    let action = &provenance["action"];
    let source = &provenance["source_step_directory"];
    let reason = &provenance["reason"];
    let verified_by = &provenance["verified_by"];
    let origin = &provenance["artifact_origin"];
    let mermaid = dir.join("workflow.mermaid.md");
    let html = dir.join("workflow.html");
    let workflow = dir.join("workflow.json");
    let manifest = dir.join("audit-reuse.json");
    let uri = |path: &Path| -> Result<String> { file_uri(&json!(path.to_string_lossy())) };
    Ok(json!({
        "output_root":root,"workflow_id":id,"sequence":sequence,"action":action,"step_directory":dir,
        "mermaid_file":uri(&mermaid)?,"html_file":uri(&html)?,"workflow_backup_file":workflow,
        "analysis_file":dir.join("workflow.analysis.json").is_file().then(|| uri(&dir.join("workflow.analysis.json")).ok()).flatten(),
        "dataflow_file":dir.join("workflow.dataflow.json").is_file().then(|| uri(&dir.join("workflow.dataflow.json")).ok()).flatten(),
        "compile_feedback_file":dir.join("workflow.compile-feedback.json").is_file().then(|| dir.join("workflow.compile-feedback.json")),
        "reuse_manifest_file":manifest,"reused_from_step_directory":source,"reuse_reason":reason,"reuse_verified_by":verified_by,
        "artifact_origin":origin,"official_execution_evidence":provenance["official_execution_evidence"],
        "mermaid_delivery":render::delivery(dir,if renders_match {source.as_str().map(Path::new)}else{None},Some(&manifest))?
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};
    fn fixture() -> PathBuf {
        std::env::temp_dir().join(format!(
            "loom-reuse-test-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }
    fn setup(root: &Path, source_render: &str, fresh_render: &str) -> (Vec<String>, V) {
        let source = root.join("source/wf-old/step-0001-run");
        let fresh = root.join("out/wf-new/step-0001-run");
        fs::create_dir_all(&source).unwrap();
        fs::create_dir_all(&fresh).unwrap();
        let workflow = json!({"instanceId":"wf-1","currentNodeId":"a","status":"running","version":5,"context":{"x":1},"history":[{}],"activeWaitGroups":[],"nodes":{"a":{"$kind":"state","entranceTime":"now"}}});
        let equivalent = json!({"instanceId":"wf-2","currentNodeId":"b","status":"readyToStart","version":0,"context":{},"history":[],"activeWaitGroups":[],"nodes":{"a":{"$kind":"state","entranceTime":null}}});
        for dir in [&source, &fresh] {
            fs::write(
                dir.join("workflow.json"),
                serde_json::to_vec_pretty(&workflow).unwrap(),
            )
            .unwrap();
        }
        fs::write(
            fresh.join("workflow.json"),
            serde_json::to_vec_pretty(&equivalent).unwrap(),
        )
        .unwrap();
        for dir in [&source, &fresh] {
            fs::write(
                dir.join("workflow.mermaid.md"),
                if dir == &source {
                    source_render
                } else {
                    fresh_render
                },
            )
            .unwrap();
            fs::write(dir.join("workflow.html"), "<html/> ").unwrap();
        }
        let args = vec![
            "--reuse-audit-step".into(),
            source.to_string_lossy().into_owned(),
            "--reuse-audit-reason".into(),
            "same render inputs".into(),
            "--reuse-audit-verified-by".into(),
            "reviewer".into(),
        ];
        let output = json!({"frames":[{"payload":{"instance_id":"wf-2","audit_artifacts":{"output_root":root.join("out"),"step_directory":fresh,"sequence":1,"action":"run"}}}]});
        (args, output)
    }
    #[test]
    fn identical_visuals_never_reuse_outdated_governance_evidence() {
        for name in ["workflow.analysis.json", "workflow.dataflow.json"] {
            for (old, new) in [
                (Some("stale"), Some("corrected")),
                (None, Some("corrected")),
                (Some("stale"), None),
                (Some("corrected"), Some("corrected")),
            ] {
                let root = fixture();
                let (args, mut output) = setup(&root, "same", "same");
                if let Some(data) = old {
                    fs::write(root.join("source/wf-old/step-0001-run").join(name), data).unwrap();
                }
                if let Some(data) = new {
                    fs::write(root.join("out/wf-new/step-0001-run").join(name), data).unwrap();
                }
                apply(&args, &mut output).unwrap();
                let artifact = &output["frames"][0]["payload"]["audit_artifacts"];
                assert_eq!(
                    artifact["artifact_origin"],
                    if old == new {
                        "verified-copy"
                    } else {
                        "fresh-runtime"
                    }
                );
                let dest = Path::new(artifact["step_directory"].as_str().unwrap()).join(name);
                assert_eq!(fs::read_to_string(dest).ok().as_deref(), new);
                let _ = fs::remove_dir_all(root);
            }
        }
    }

    #[test]
    fn matching_snapshot_and_renders_are_verified_copy() {
        let root = fixture();
        let (args, mut output) = setup(&root, "same", "same");
        apply(&args, &mut output).unwrap();
        let artifact = &output["frames"][0]["payload"]["audit_artifacts"];
        assert_eq!(artifact["artifact_origin"], "verified-copy");
        assert_eq!(artifact["official_execution_evidence"], false);
        assert!(Path::new(artifact["reuse_manifest_file"].as_str().unwrap()).is_file());
        let _ = fs::remove_dir_all(root);
    }
    #[test]
    fn render_mismatch_is_fresh_runtime_and_partial_options_fail() {
        let root = fixture();
        let (args, mut output) = setup(&root, "old", "new");
        apply(&args, &mut output).unwrap();
        assert_eq!(
            output["frames"][0]["payload"]["audit_artifacts"]["artifact_origin"],
            "fresh-runtime"
        );
        assert!(apply(&args[..2], &mut output).is_err());
        let _ = fs::remove_dir_all(root);
    }
    #[test]
    fn volatile_execution_evidence_is_normalized_but_definition_changes_fail_closed() {
        let w = json!({"instanceId":"w","nodes":{"s":{"$kind":"state","name":"Start"}}});
        for (k, v) in [
            ("executionEvents", json!([{"transition_id":"go"}])),
            ("operationLedger", json!({"run":{"status":"completed"}})),
            ("lastActivityUtc", json!("later")),
        ] {
            let mut after = w.clone();
            after[k] = v;
            after["nodes"]["s"]["entranceTime"] = json!("later");
            assert_eq!(stable_projection(&w), stable_projection(&after));
            for key in ["name", "workflowPhase", "groups", "transitionIds"] {
                let mut changed = after.clone();
                changed["nodes"]["s"][key] = json!("changed");
                assert_ne!(stable_projection(&w), stable_projection(&changed));
            }
        }
    }
    #[test]
    fn incompatible_source_workflow_is_rejected() {
        let root = fixture();
        let (args, mut output) = setup(&root, "same", "same");
        let source = PathBuf::from(args[1].clone());
        let mut workflow: V =
            serde_json::from_slice(&fs::read(source.join("workflow.json")).unwrap()).unwrap();
        workflow["nodes"]["a"]["name"] = json!("changed definition");
        fs::write(
            source.join("workflow.json"),
            serde_json::to_vec(&workflow).unwrap(),
        )
        .unwrap();
        assert!(
            apply(&args, &mut output)
                .unwrap_err()
                .to_string()
                .contains("does not match the current workflow render inputs")
        );
        let _ = fs::remove_dir_all(root);
    }
}
