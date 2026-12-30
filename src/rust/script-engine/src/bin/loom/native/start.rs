use super::*;

// Start only a new, locked template. Existing instances retain their original owner.
pub(super) fn skill(args: &[String]) -> Result<ExitCode> {
    let model = args.iter().any(|x| x == "--model-view");
    let opts = args
        .iter()
        .filter(|x| *x != "--model-view")
        .cloned()
        .collect::<Vec<_>>();
    let o = Options::parse(
        &opts,
        "--skill-root --workflow-file --context-file --audit-output --operation-id --workspace-root",
    )?;
    let root = fs::canonicalize(o.get("--skill-root")?)?;
    let assets = root.join("assets/so-workflow").canonicalize()?;
    if !assets.starts_with(&root) || !root.join("SKILL.md").is_file() {
        return Err("invalid skill assets".into());
    }
    let lock: V = serde_json::from_slice(&fs::read(assets.join("so-package-lock.json"))?)?;
    let policy = &lock["runtime_implementation_selection"]["new_beta_so_workflow"];
    if lock["resolved_version"] != VERSION || policy["runtime_binding"] != "rust-so" {
        return Err("skill lock does not select this exact Rust runtime".into());
    }
    let template = root.join(field(policy, "template")?).canonicalize()?;
    if !template.starts_with(&assets) {
        return Err("template outside owning skill".into());
    }
    let mut w: V = serde_json::from_slice(&fs::read(template)?)?;
    // Optional pins keep existing locks readable. New Rust-only skills pin the
    // catalog and language as well as the executable and template.
    let selection = &lock["runtime_implementation_selection"];
    let strict = selection["beta_new_cli_and_mcp"] == "rust-only";
    if strict && selection["rust_absence_fallback"] != "disabled" {
        return Err("Rust-only lock cannot enable a managed fallback".into());
    }
    for (key, actual) in [
        ("contract", &w["contractBinding"]["path"]),
        ("expression_language", &w["expressionBinding"]["language"]),
        (
            "expression_language_version",
            &w["expressionBinding"]["languageVersion"],
        ),
    ] {
        if let Some(expected) = policy.get(key)
            && (expected.as_str().is_none_or(str::is_empty) || expected != actual)
        {
            return Err(format!("skill lock and template disagree on {key}").into());
        }
    }
    let path = std::path::absolute(o.get("--workflow-file")?)?;
    outside(&path)?;
    let owner = field(&w, "ownerSkillSlug")?.to_owned();
    if root.file_name().and_then(|n| n.to_str()) != Some(&owner)
        || w["status"] != "readyToStart"
        || w["runtimeBinding"] != "rust-so"
        || w["startNodeId"] != w["currentNodeId"]
        || w.get("operationLedger").is_some()
        || [
            "history",
            "activeWaitGroups",
            "executionEvents",
            "fanoutCancellationSignals",
        ]
        .iter()
        .any(|k| {
            w.get(k)
                .is_some_and(|v| v.as_array().is_none_or(|a| !a.is_empty()))
        })
    {
        return Err("expected an unstarted Rust template owned by this skill".into());
    }
    if !w["contractBinding"].is_object() || !w["context"].is_object() {
        return Err("template requires contractBinding and context".into());
    }
    w["runtimeVersion"] = json!(VERSION);
    local::bind_template_run(&mut w);
    w["instanceId"] = json!(format!(
        "{owner}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    ));
    w["contractBinding"]["assetRootPath"] = json!(root);
    w["context"]["target_skill_path"] = json!(root);
    workflow::validate_file(&w, &path)?;
    let catalog = workflow::validate(&w, "rust-so")?;
    let mut run = vec![
        "skill".to_owned(),
        "run".to_owned(),
        "--workflow-file".to_owned(),
        path.to_str().ok_or("invalid workflow path")?.to_owned(),
    ];
    if let Some(p) = o.opt("--context-file") {
        let ctx = read_context_delta(p)?;
        if ctx
            .get("target_skill_path")
            .is_some_and(|v| v != &json!(root))
        {
            return Err("cannot override owning skill root".into());
        }
        // Reject invalid initial inputs before publishing the new instance.
        // The normal run path revalidates the actual input at dispatch time.
        let mut candidate = w.clone();
        candidate["context"]
            .as_object_mut()
            .ok_or("invalid context")?
            .extend(ctx.clone());
        workflow::validate_delta(&candidate, &catalog, &ctx, &path)?;
    }
    for opt in [
        "--context-file",
        "--audit-output",
        "--operation-id",
        "--workspace-root",
    ] {
        if let Some(value) = o.opt(opt) {
            run.extend([opt.to_owned(), value.to_owned()])
        }
    }
    if model {
        run.push("--model-view".to_owned())
    }
    fs::create_dir_all(path.parent().ok_or("missing output parent")?)?;
    save(&path, &w, true)?;
    Ok(super::super::dispatch(&run))
}
