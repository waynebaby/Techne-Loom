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
    let slug = field(&w, "ownerSkillSlug")?;
    let builtin = matches!(slug, "loom-skill-enhancement" | "loom-plan-execution");
    if builtin || selection.get("new_cli_and_mcp").is_some() {
        runtime::validate_selection(&lock)?;
        if w["runtimeVersion"] != VERSION
            || policy["expression_language"] != "lua"
            || policy["expression_language_version"] != "5.4"
            || policy["template"] != format!("assets/so-workflow/{slug}--so-template.lua.json")
            || policy["contract"].as_str().is_none_or(str::is_empty)
        {
            return Err("expected the pinned Rust/Lua template for this version".into());
        }
        let contract = field(policy, "contract")?;
        if !root.join(contract).canonicalize()?.starts_with(&assets)
            || (builtin
                && contract
                    != if slug == "loom-skill-enhancement" {
                        "assets/so-workflow/contract.lua.json"
                    } else {
                        "assets/so-workflow/contract.json"
                    })
        {
            return Err("invalid owning skill contract".into());
        }
    }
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
    if path.try_exists()?
        || path.is_symlink()
        || root
            .parent()
            .is_some_and(|d| d.file_name().is_some_and(|n| n == "skills") && path.starts_with(d))
    {
        return Err("use a fresh external workflow path".into());
    }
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
    let context = o
        .opt("--context-file")
        .map(read_context_delta)
        .transpose()?;
    let target = context.as_ref().and_then(|c| c.get("target_skill_path"));
    bind_skill_roots(&mut w, &root, target)?;
    workflow::validate_file(&w, &path)?;
    let catalog = workflow::validate(&w, "rust-so")?;
    let mut run = vec![
        "skill".to_owned(),
        "run".to_owned(),
        "--workflow-file".to_owned(),
        path.to_str().ok_or("invalid workflow path")?.to_owned(),
    ];
    if let Some(ctx) = context {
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

// The contract belongs to the skill selected by --skill-root. Only an
// enhancement template with a portable owner path can take a separate subject.
fn bind_skill_roots(w: &mut V, owner: &Path, target: Option<&V>) -> Result<()> {
    let root = json!(owner);
    let target = target.unwrap_or(&root);
    if target != &root {
        let binding = &w["contractBinding"];
        if w["taskType"] != "skill_enhancement"
            || binding["assetRootPath"] != "."
            || binding.get("assetRootInput").is_some()
        {
            return Err("cannot override owning skill root".into());
        }
        if !target
            .as_str()
            .map(Path::new)
            .is_some_and(|p| p.is_absolute() && p.join("SKILL.md").is_file())
        {
            return Err(
                "target_skill_path must be an absolute skill directory containing SKILL.md".into(),
            );
        }
    }
    if w["taskType"] == "skill_enhancement" {
        let subject = Path::new(target.as_str().ok_or("invalid target_skill_path")?);
        workflow::enhancement::identify(w, subject.canonicalize()? != owner)?;
    }
    w["context"]["target_skill_path"] = target.clone();
    w["contractBinding"]["assetRootPath"] = root;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skill_dir(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../.agents/skills")
            .join(name)
            .canonicalize()
            .unwrap()
    }

    fn enhancement() -> (V, PathBuf, PathBuf) {
        let owner = skill_dir("loom-skill-enhancement");
        let target = skill_dir("loom-plan-execution");
        let path = owner.join("assets/so-workflow/loom-skill-enhancement--so-template.lua.json");
        let w = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        (w, owner, target)
    }

    #[test]
    fn cross_skill_start_resolves_the_enhancers_catalog_and_the_targets_assets() {
        let (mut w, owner, target) = enhancement();
        bind_skill_roots(&mut w, &owner, Some(&json!(target))).unwrap();
        assert_eq!(w["context"]["target_skill_path"], json!(target));
        assert_eq!(w["contractBinding"]["assetRootPath"], json!(owner));
        assert_eq!(
            workflow::contract_path(&w).unwrap(),
            owner.join("assets/so-workflow/contract.lua.json")
        );
    }

    #[test]
    fn outer_enhancement_has_its_own_case_without_replacing_the_owner_or_run() {
        let (mut w, owner, target) = enhancement();
        let old = w.clone();
        bind_skill_roots(&mut w, &owner, Some(&json!(target))).unwrap();
        assert_eq!(w["workflowKind"], "target_skill_enhancement");
        assert_ne!(w["caseId"], old["caseId"]);
        for key in ["taskType", "ownerSkillSlug", "instanceId", "runId"] {
            assert_eq!(w[key], old[key]);
        }
    }

    #[test]
    fn self_aliases_and_explicit_outer_cases_keep_their_identity() {
        let (w, owner, target) = enhancement();
        for path in [owner.clone(), owner.join("assets/.."), owner.join(".")] {
            let mut copy = w.clone();
            bind_skill_roots(&mut copy, &owner, Some(&json!(path))).unwrap();
            assert_eq!(copy["workflowKind"], "so_self_bootstrap");
            assert_eq!(copy["caseId"], w["caseId"]);
        }
        let mut outer = w;
        outer["workflowKind"] = json!("target_skill_enhancement");
        outer["caseId"] = json!("requested-case");
        bind_skill_roots(&mut outer, &owner, Some(&json!(target))).unwrap();
        assert_eq!(outer["caseId"], "requested-case");
    }

    #[test]
    fn inspection_uses_the_targets_own_entry_points_for_each_read() {
        let (w, _, target) = enhancement();
        for step in [
            "inspect_existing_skill_markdown",
            "inspect_existing_package_lock",
            "inspect_existing_workflow_assets",
            "build_shared_review_context",
        ] {
            let p = &w["nodes"][format!("transition.{step}")]["command"]["parameters"];
            assert_eq!(p["assetRootInput"], "target_skill_path");
            assert!(p.get("targetContractPath").is_none());
            let assets = p["checkedInAssets"].as_array().unwrap();
            assert!(!assets.is_empty());
            for asset in assets {
                assert!(target.join(asset.as_str().unwrap()).is_file());
            }
        }
    }

    #[test]
    fn same_named_target_contract_cannot_shadow_the_owner() {
        let (mut w, owner, target) = enhancement();
        let relative = "assets/so-workflow/contract.json";
        assert!(target.join(relative).is_file());
        w["contractBinding"]["path"] = json!(relative);
        bind_skill_roots(&mut w, &owner, Some(&json!(target))).unwrap();
        assert_eq!(workflow::contract_path(&w).unwrap(), owner.join(relative));
    }

    #[test]
    fn missing_owner_contract_never_falls_back_to_target() {
        let (mut w, owner, target) = enhancement();
        // Only the enhancing skill ships contract.lua.json in this pair.
        // Reverse the roots to put that file exclusively under the subject.
        assert!(owner.join("assets/so-workflow/contract.lua.json").is_file());
        bind_skill_roots(&mut w, &target, Some(&json!(owner))).unwrap();
        assert!(workflow::contract_path(&w).is_err());
    }

    #[test]
    fn omitted_and_explicit_self_targets_use_the_same_root() {
        let (w, owner, _) = enhancement();
        for target in [None, Some(json!(owner))] {
            let mut copy = w.clone();
            bind_skill_roots(&mut copy, &owner, target.as_ref()).unwrap();
            assert_eq!(copy["context"]["target_skill_path"], json!(owner));
            assert_eq!(copy["contractBinding"]["assetRootPath"], json!(owner));
        }
    }

    #[test]
    fn invalid_subjects_fail_before_any_binding_changes() {
        let (w, owner, target) = enhancement();
        for invalid in [
            V::Null,
            json!(true),
            json!(""),
            json!("."),
            json!(target.join("SKILL.md")),
            json!(target.join("assets")),
        ] {
            let mut copy = w.clone();
            assert!(bind_skill_roots(&mut copy, &owner, Some(&invalid)).is_err());
            assert_eq!(copy, w);
        }
    }

    #[test]
    fn input_bound_or_non_enhancement_templates_cannot_redirect_the_contract() {
        let (w, owner, target) = enhancement();
        let mut business = w.clone();
        business["taskType"] = json!("business");
        let mut absolute = w.clone();
        absolute["contractBinding"]["assetRootPath"] = json!(target);
        let mut unbound = w.clone();
        unbound["contractBinding"]["assetRootPath"] = V::Null;
        let mut dual = w;
        dual["contractBinding"]["assetRootInput"] = json!("target_skill_path");
        for mut copy in [business, absolute, unbound, dual] {
            assert!(bind_skill_roots(&mut copy, &owner, Some(&json!(target))).is_err());
        }
    }
}
