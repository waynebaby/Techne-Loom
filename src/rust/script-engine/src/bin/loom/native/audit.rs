use super::*;
const FILES: [&str; 7] = [
    "workflow.mermaid.md",
    "workflow.html",
    "workflow.json",
    "workflow.analysis.json",
    "workflow.dataflow.json",
    "workflow.compile-feedback.json",
    "summary.json",
];
fn verified_copy(source: &Path, destination: &Path) -> Result<String> {
    if !source.symlink_metadata()?.is_file() {
        return Err("expected a regular audit artifact".into());
    }
    let bytes = fs::read(source)?;
    if bytes.is_empty() {
        return Err("empty audit artifact".into());
    }
    replace(destination, true, |f| {
        f.write_all(&bytes)?;
        Ok(())
    })?;
    let hash = ask::sha256(&bytes);
    if ask::sha256(&fs::read(destination)?) != hash {
        return Err("audit copy verification failed".into());
    }
    Ok(hash)
}
fn segment(v: &str) -> String {
    v.chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '-'
            }
        })
        .collect()
}
pub(super) fn copy(o: &Options) -> Result<V> {
    let source = fs::canonicalize(o.get("--source-step")?)?;
    let root = std::path::absolute(o.get("--audit-output")?)?;
    let id = o.get("--workflow-id")?;
    let sequence = o.number("--sequence", 0)?;
    let action = segment(o.get("--action")?);
    let reason = o.get("--reason")?;
    let verifier = o.get("--verified-by")?;
    outside(&source)?;
    outside(&root)?;
    let folder = root.join(format!("wf-{}", segment(id)));
    outside(&folder)?;
    fs::create_dir_all(&folder)?;
    if !folder.canonicalize()?.starts_with(root.canonicalize()?) {
        return Err("audit destination escaped root".into());
    }
    let step = folder.join(format!("step-{sequence:04}-{action}"));
    let manifest = step.join("audit-reuse.json");
    fs::create_dir(&step)?;
    let result = (|| -> Result<V> {
        let mut hashes = json!({});
        let mut files = vec![];
        for (i, name) in FILES.iter().enumerate() {
            let src = source.join(name);
            if i > 2 && !src.try_exists()? {
                continue;
            }
            hashes[*name] = json!(verified_copy(&src, &step.join(name))?);
            files.push(name);
        }
        let backup = step.join("workflow.json");
        let w: V = serde_json::from_slice(&fs::read(&backup)?)?;
        let original = field(&w, "instanceId")?;
        if !w["nodes"].is_object() {
            return Err("invalid workflow backup".into());
        }
        let source_name = source
            .parent()
            .and_then(Path::file_name)
            .and_then(|s| s.to_str())
            .unwrap_or(original);
        let m = json!({"source_step_directory":source,"destination_step_directory":step,"source_workflow_id":source_name.strip_prefix("wf-").unwrap_or(source_name),
           "source_instance_id":original,"workflow_id":id,"sequence":sequence,"action":action,"reason":reason,"verified_by":verifier,
           "copied_at_utc":ask::utc_text(ask::now_seconds()),"artifact_origin":"verified-copy","official_execution_evidence":false,
           "source_file_sha256":hashes,"copied_file_names":files,"replaced_file_names":[]});
        save(&manifest, &m, true)?;
        let optional = |i: usize| step.join(FILES[i]).is_file().then(|| step.join(FILES[i]));
        let uri = |i| optional(i).as_deref().map(render::file_url).transpose();
        let mut audit = json!({"output_root":root,"workflow_id":id,"sequence":sequence,"action":action,"step_directory":step,
          "mermaid_file":uri(0)?,"html_file":uri(1)?,"workflow_backup_file":backup,"analysis_file":uri(3)?,"dataflow_file":uri(4)?,
          "summary_file":optional(6),"compile_feedback_file":optional(5),"reuse_manifest_file":manifest,"reused_from_step_directory":source,
          "reuse_reason":reason,"reuse_verified_by":verifier,"artifact_origin":"verified-copy","official_execution_evidence":false,
          "mermaid_delivery":{"status":"runtime_path_only","mermaid_file":uri(0)?,"html_file":uri(1)?,"source_step_directory":source,"reuse_manifest_file":manifest,
          "generation_status":"reused","mermaid_exists":true,"html_exists":true,"mermaid_readable":true,"html_readable":true,"artifact_generated":true,
          "mermaid_size_bytes":fs::metadata(step.join(FILES[0]))?.len(),"html_size_bytes":fs::metadata(step.join(FILES[1]))?.len(),
          "mermaid_sha256":hashes[FILES[0]],"html_sha256":hashes[FILES[1]],"analysis_sha256":hashes[FILES[3]],"dataflow_sha256":hashes[FILES[4]],"mirror_status":"not-requested"}});
        if let Some(root) = o.opt("--workspace-root") {
            deliver(&mut audit, Path::new(root))?
        }
        Ok(audit)
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&step);
    }
    result
}
fn deliver(artifacts: &mut V, workspace: &Path) -> Result<()> {
    outside(workspace)?;
    fs::create_dir_all(workspace)?;
    let workspace = workspace.canonicalize()?;
    let step = fs::canonicalize(field(artifacts, "step_directory")?)?;
    let same = step.starts_with(&workspace);
    let dest = if same {
        step.clone()
    } else {
        let unique = format!(
            "exec-{}-{}-mermaid-delivery-result",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        );
        let root = workspace.join("temp");
        outside(&root)?;
        fs::create_dir_all(&root)?;
        if !root.canonicalize()?.starts_with(&workspace) {
            return Err("mirror escaped workspace".into());
        }
        let dir = root
            .join(unique)
            .join(
                step.parent()
                    .and_then(Path::file_name)
                    .ok_or("missing audit parent")?,
            )
            .join(step.file_name().ok_or("missing step")?);
        fs::create_dir_all(&dir)?;
        dir
    };
    let delivery = &mut artifacts["mermaid_delivery"];
    delivery["workspace_root"] = json!(workspace);
    delivery["workspace_step_directory"] = json!(dest);
    for (key, index) in [
        ("mermaid", 0),
        ("html", 1),
        ("analysis", 3),
        ("dataflow", 4),
    ] {
        let src = step.join(FILES[index]);
        if !src.is_file() {
            continue;
        }
        let output = dest.join(FILES[index]);
        if !same {
            verified_copy(&src, &output)?;
        }
        delivery[format!("workspace_{key}_file")] = json!(output);
        delivery[format!("workspace_relative_{key}_file")] = json!(
            output
                .strip_prefix(&workspace)?
                .to_string_lossy()
                .replace('\\', "/")
        );
    }
    delivery["link_resolvable"] = json!(true);
    delivery["mirror_status"] = json!(if same {
        "already-in-workspace"
    } else {
        "mirrored"
    });
    delivery["status"] = json!("workspace_relative");
    Ok(())
}
pub(crate) fn mirror(out: &mut V, root: &Path) -> Result<()> {
    if let Some(artifacts) = out
        .get_mut("audit_artifacts")
        .filter(|v| v["mermaid_delivery"].is_object())
    {
        deliver(artifacts, root)?
    }
    if let Some(frames) = out.get_mut("frames").and_then(V::as_array_mut) {
        for frame in frames {
            mirror(&mut frame["payload"], root)?
        }
    }
    Ok(())
}
