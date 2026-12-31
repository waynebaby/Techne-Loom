use std::{fs, path::Path};

use serde_json::{Value, json};
use techne_loom_script_engine::{
    ContextCatalog, EvalLimits, compile_decision, eval_bool_with_context,
};

fn skill_root(owner: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../.agents/skills")
        .join(owner)
}

fn template(owner: &str) -> (Value, ContextCatalog) {
    let root = skill_root(owner);
    let read = |file: &str| -> Value {
        serde_json::from_slice(&fs::read(root.join(file)).unwrap()).unwrap()
    };
    let lock = read("assets/so-workflow/so-package-lock.json");
    let policy = &lock["runtime_implementation_selection"]["new_beta_so_workflow"];
    let graph = read(policy["template"].as_str().unwrap());
    assert_eq!(graph["runtimeVersion"], lock["resolved_version"]);
    assert_eq!(graph["runtimeBinding"], "rust-so");
    let contract = read(graph["contractBinding"]["path"].as_str().unwrap());
    let catalog =
        ContextCatalog::from_json(&contract["context_fields"]["fields"].to_string()).unwrap();
    (graph, catalog)
}

#[test]
fn enhancement_catalogs_preserve_shared_fields_and_check_rust_projections() {
    let assets = skill_root("loom-skill-enhancement").join("assets/so-workflow");
    let fields = |name| {
        let contract: Value =
            serde_json::from_slice(&fs::read(assets.join(name)).unwrap()).unwrap();
        contract["context_fields"]["fields"]
            .as_array()
            .unwrap()
            .iter()
            .map(|field| (field["path"].as_str().unwrap().to_owned(), field.clone()))
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let mut csharp = fields("contract.json");
    let lua = fields("contract.lua.json");
    // Legacy file paths are metadata, not addressable Lua context identifiers.
    for path in [
        "assets/so-workflow/node-to-file-map",
        "assets/so-workflow/node-to-file-map.md",
        "assets/so-workflow/so-template",
        "assets/so-workflow/so-template.json",
    ] {
        let legacy = csharp.remove(path).unwrap();
        assert!(!lua.contains_key(path));
        let error = ContextCatalog::from_json(&json!([legacy]).to_string()).unwrap_err();
        assert!(error.to_string().contains("LOOM.LUA.CONTEXT.INVALID_PATH"));
    }
    for (path, field) in &csharp {
        for key in ["type", "nullable", "owner", "item_type"] {
            assert_eq!(field[key], lua[path][key], "{path} {key}");
        }
    }
    // Rust admits only declared object children. Check both ends of each
    // newly typed aggregate projection without changing a legacy catalog.
    let mut extras = lua.keys().filter(|p| !csharp.contains_key(*p)).count();
    for (parent, projected) in [
        ("aggregated_plan_findings", "scope_analysis"),
        ("serial_validation_evidence", "commit_report_ready"),
    ] {
        let prefix = format!("{projected}.");
        for (path, field) in lua.iter().filter(|(k, _)| k.starts_with(&prefix)) {
            let source = &lua[&format!("{parent}.{path}")];
            for key in ["type", "nullable", "owner"] {
                assert_eq!(source[key], field[key], "{path} {key}");
            }
            extras -= 1;
        }
    }
    for (path, field) in &lua {
        if !csharp.contains_key(path) && path.ends_with(".path") {
            assert_eq!(field["type"], "string");
            assert_eq!(field["owner"], "agent");
            assert_eq!(lua[path.strip_suffix(".path").unwrap()]["type"], "object");
            extras -= 1;
        }
    }
    assert_eq!(extras, 0);
}

#[test]
fn both_enhancement_contracts_allow_only_declared_agent_writes_under_runtime_plan() {
    let assets = skill_root("loom-skill-enhancement").join("assets/so-workflow");
    for name in ["contract.json", "contract.lua.json"] {
        let contract: Value =
            serde_json::from_slice(&fs::read(assets.join(name)).unwrap()).unwrap();
        let fields: Vec<_> = contract["context_fields"]["fields"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|f| {
                f["path"]
                    .as_str()
                    .is_some_and(|p| p == "plan" || p.starts_with("plan."))
            })
            .collect();
        let catalog = ContextCatalog::from_json(&json!(fields).to_string()).unwrap();
        assert_eq!(catalog.owner("plan"), Some("runtime"));
        for path in ["plan.evidence_review", "plan.route_gate_review"] {
            assert_eq!(catalog.owner(path), Some("agent"), "{name}: {path}");
            assert_eq!(catalog.runtime_output(path), None, "{name}: {path}");
        }
        for path in [
            "plan",
            "plan.undeclared",
            "plan.evidence_review.extra",
            "plan.route_gate_review_suffix",
        ] {
            assert_eq!(catalog.runtime_output(path), Some("plan"), "{name}: {path}");
        }
        assert_eq!(catalog.runtime_output("plan2.evidence_review"), None);
    }
}

#[test]
fn explicit_agent_parent_cannot_replace_runtime_descendants() {
    let fields = json!([
        {"path":"plan","type":"object","nullable":false,"owner":"runtime"},
        {"path":"plan.review","type":"object","nullable":false,"owner":"agent"},
        {"path":"plan.review.receipt","type":"string","nullable":false,"owner":"runtime"},
        {"path":"plan.review.note","type":"string","nullable":false,"owner":"agent"}
    ]);
    let catalog = ContextCatalog::from_json(&fields.to_string()).unwrap();
    for path in ["plan.review", "plan.review.receipt"] {
        assert_eq!(catalog.runtime_output(path), Some("plan.review.receipt"));
    }
    assert_eq!(catalog.runtime_output("plan.review.note"), None);
    assert!(catalog.runtime_output("plan.review.unlisted").is_some());
}
fn decision(expr: &Value, catalog: &ContextCatalog, context: &Value) -> bool {
    let source = expr["source"].as_str().unwrap();
    eval_bool_with_context(
        source,
        catalog.clone(),
        &context.to_string(),
        EvalLimits::default(),
    )
    .unwrap()
}

#[test]
fn every_skill_template_decision_compiles_against_its_own_contract() {
    // Protect the 67 + 99 migrated slots while allowing the templates to grow.
    for (owner, transitions, gates) in [
        ("loom-plan-execution", 30, 7),
        ("loom-skill-enhancement", 43, 13),
    ] {
        let (graph, catalog) = template(owner);
        let check = |id: &str, key: &str, expression: &Value| {
            let source = expression["source"].as_str().unwrap();
            compile_decision(source.as_bytes(), &catalog)
                .unwrap_or_else(|error| panic!("{owner} {id}.{key}: {error}"));
            // At the first handoff most fields have no producer result yet.
            // Even a blocked decision must return one boolean without a Lua error.
            let _ = decision(expression, &catalog, &json!({}));
        };
        let mut count = 0;
        for (id, node) in graph["nodes"].as_object().unwrap() {
            if node["$kind"] != "state" {
                for key in ["guardExpression", "passExpression"] {
                    check(id, key, &node[key]);
                }
                count += 1;
            }
        }
        assert!(count >= transitions, "{owner}: only {count} transitions");
        let validations = graph["validation"]["gates"].as_object().unwrap();
        assert!(
            validations.len() >= gates,
            "{owner}: only {} gates",
            validations.len()
        );
        for (id, gate) in validations {
            check(id, "passExpression", &gate["passExpression"]);
        }
    }
}

#[test]
fn plan_refresh_requires_matching_review_paths_even_for_numeric_looking_text() {
    let (graph, catalog) = template("loom-plan-execution");
    let expr = &graph["nodes"]["transition.refresh_governed_template"]["passExpression"];
    let mut context = json!({
        "templateRefresh":{
            "schemaVersion":"loom.plan.so-template-refresh.v1",
            "producerName":"loom-skill-enhancement Workflow Designer",
            "verdict":"passed", "candidate_path":"candidate.json", "static_review_path":"01"
        },
        "static_contract_review":{"verdict":"passed","path":"01"},
        "phase_design_evidence":{
            "verdict":"passed","record_key":"phaseDesignEvidence","record_path":"01"
        }
    });
    assert!(decision(expr, &catalog, &context));
    context["phase_design_evidence"]["record_path"] = json!("1");
    assert!(!decision(expr, &catalog, &context));
    context["phase_design_evidence"]
        .as_object_mut()
        .unwrap()
        .remove("record_path");
    assert!(!decision(expr, &catalog, &context));
}

fn draft_template() -> (Value, ContextCatalog, Value) {
    let (graph, catalog) = template("loom-skill-enhancement");
    let expr = &graph["nodes"]["transition.draft_template"]["passExpression"];
    let report = |kind: &str| {
        json!({
            "schemaVersion":format!("workflow-designer.{kind}.v1"),
            "verdict":"passed","runtimeVersion":graph["runtimeVersion"],"path":format!("{kind}.json")
        })
    };
    let mut context = json!({
        "governance_state":"already_so_enhanced",
        "reenhancement_template_strategy_review":{"strategy":"structural_refactor"},
        "reenhancement_template_change_strategy":"structural_refactor",
        "reenhancement_template_change_evidence":{"strategy":"structural_refactor"},
        "resolved_so_runtime":{"resolved_runtime_version":graph["runtimeVersion"]},
        "workflow_template_json":"template.json", "workflow_designer_dispatch_record":"dispatch.json",
        "gate_failure_guidance_review":{}, "workflow_design_evidence":{}, "layered_static_validation":{},
        "expression_audit":{}, "projection_matrix":{}, "gate_producer_route_matrix":{},
        "reference_manifest":report("reference-manifest"),
        "static_contract_review":report("static-contract-review"),
        "semantic_probe_report":report("semantic-probe-report"),
        "schema_demo_input":{
            "runtime":"so","runtimeBinding":"rust-so","runtimeVersion":graph["runtimeVersion"],
            "schemaFile":"schema.json","demoFile":"demo.json","demoCompileAudit":"audit.json"
        },
        "phase_design_evidence":{
            "mode":"single","record_key":"phaseDesignEvidence","verdict":"passed",
            "record_path":"static-contract-review.json"
        }
    });
    for field in ["schema_demo_input", "reference_manifest"] {
        context[field]["generationSetId"] = json!("generation");
    }
    (expr.clone(), catalog, context)
}

#[test]
fn enhancement_draft_missing_count_denies_without_a_nil_comparison() {
    let (expr, catalog, mut context) = draft_template();
    // The old unguarded order comparison raised "attempt to compare number with nil".
    assert!(!decision(&expr, &catalog, &context));
    for (count, accepted) in [
        (i64::MIN, false),
        (-1, false),
        (0, true),
        (1, true),
        (i64::MAX, true),
    ] {
        context["phase_design_evidence"]["authored_state_node_count"] = json!(count);
        assert_eq!(
            decision(&expr, &catalog, &context),
            accepted,
            "count {count}"
        );
    }
}

fn expect_type_mismatch(expr: &Value, catalog: &ContextCatalog, context: &Value, field: &str) {
    let error = eval_bool_with_context(
        expr["source"].as_str().unwrap(),
        catalog.clone(),
        &context.to_string(),
        EvalLimits::default(),
    )
    .unwrap_err()
    .to_string();
    assert!(
        error.contains("LOOM.LUA.CONTEXT.TYPE_MISMATCH") && error.contains(field),
        "{field}: {error}"
    );
}

#[test]
fn enhancement_draft_rejects_non_integer_counts_before_ordering() {
    let (expr, catalog, mut context) = draft_template();
    for invalid in [Value::Null, json!("0"), json!(false)] {
        context["phase_design_evidence"]["authored_state_node_count"] = invalid;
        expect_type_mismatch(
            &expr,
            &catalog,
            &context,
            "phase_design_evidence.authored_state_node_count",
        );
    }
}

#[test]
fn enhancement_draft_rejects_wrong_binding_and_each_stale_runtime() {
    let (expr, catalog, mut context) = draft_template();
    context["phase_design_evidence"]["authored_state_node_count"] = json!(1);
    assert!(decision(&expr, &catalog, &context));
    for binding in ["dotnet-so", "rust-ao", "Rust-so", ""] {
        let mut wrong = context.clone();
        wrong["schema_demo_input"]["runtimeBinding"] = json!(binding);
        assert!(!decision(&expr, &catalog, &wrong), "{binding}");
    }
    for key in [
        "reference_manifest",
        "static_contract_review",
        "semantic_probe_report",
        "schema_demo_input",
    ] {
        let mut wrong = context.clone();
        wrong[key]["runtimeVersion"] = json!("stale");
        assert!(!decision(&expr, &catalog, &wrong), "{key}");
    }
    context["resolved_so_runtime"]["resolved_runtime_version"] = json!("another");
    assert!(!decision(&expr, &catalog, &context));
}

#[test]
fn enhancement_generation_set_ids_must_be_present_nonblank_and_match_as_text() {
    let (expr, catalog, mut context) = draft_template();
    context["phase_design_evidence"]["authored_state_node_count"] = json!(1);
    assert!(decision(&expr, &catalog, &context));
    for side in ["reference_manifest", "schema_demo_input"] {
        context[side]
            .as_object_mut()
            .unwrap()
            .remove("generationSetId");
    }
    assert!(!decision(&expr, &catalog, &context));
    for side in ["reference_manifest", "schema_demo_input"] {
        let mut one = context.clone();
        one[side]["generationSetId"] = json!("set-a");
        assert!(
            !decision(&expr, &catalog, &one),
            "{side} alone must not pass"
        );
    }
    for (a, b, accepted) in [
        ("", "", false),
        (" ", " ", false),
        ("set-a", "set-a", true),
        ("set-a", "SET-A", false),
        ("01", "1", false),
        ("false", "false", true),
    ] {
        context["reference_manifest"]["generationSetId"] = json!(a);
        context["schema_demo_input"]["generationSetId"] = json!(b);
        assert_eq!(
            decision(&expr, &catalog, &context),
            accepted,
            "{a:?} vs {b:?}"
        );
    }
    context["schema_demo_input"]["generationSetId"] = json!(false);
    expect_type_mismatch(
        &expr,
        &catalog,
        &context,
        "schema_demo_input.generationSetId",
    );
}

#[test]
fn shared_review_gate_requires_a_real_boolean_even_with_manifest_evidence() {
    let (graph, catalog) = template("loom-skill-enhancement");
    let expr = &graph["validation"]["gates"]["gate.bootstrap_shared_context"]["passExpression"];
    let mut context = json!({"shared_review_context":{"source_manifest":[]}});
    assert!(!decision(expr, &catalog, &context));
    for flag in [false, true] {
        context["shared_review_context"]["bounded"] = json!(flag);
        assert_eq!(decision(expr, &catalog, &context), flag);
    }
    for invalid in [json!("false"), json!("true"), json!([true])] {
        context["shared_review_context"]["bounded"] = invalid;
        expect_type_mismatch(expr, &catalog, &context, "shared_review_context.bounded");
    }
}

// Based on the four SubtitleExtractslator profile routes. Keep this independent
// of the fixed eight-step CLI transcript used in cross-host comparisons.
#[test]
fn subtitle_missing_profile_parameters_select_exactly_one_recovery_route() {
    let fields = ["request_kind", "mode", "target_language"]
        .map(|path| json!({"path":path, "type":"string", "nullable":false, "owner":"caller"}));
    let catalog = ContextCatalog::from_json(&json!(fields).to_string()).unwrap();
    let kind = r#"(ctx:has("request_kind") and ctx:get("request_kind") ~= "")"#;
    let mode = r#"(ctx:has("mode") and ctx:get("mode") ~= "")"#;
    let lang = r#"(ctx:has("target_language") and ctx:get("target_language") ~= "")"#;
    // An explicit missing branch is intentional here. Do not negate an entire guarded read.
    let need_kind = r#"(not ctx:has("request_kind") or ctx:get("request_kind") == "")"#;
    let need_mode = r#"(not ctx:has("mode") or ctx:get("mode") == "")"#;
    let need_lang = r#"(not ctx:has("target_language") or ctx:get("target_language") == "")"#;
    let routes = [
        ("ask-kind", need_kind.to_owned()),
        ("ask-mode", format!("{kind} and {need_mode}")),
        ("ask-language", format!("{kind} and {mode} and {need_lang}")),
        ("continue", format!("{kind} and {mode} and {lang}")),
    ]
    .map(|(name, condition)| {
        let source = format!("return ({condition}) == true");
        compile_decision(source.as_bytes(), &catalog).unwrap();
        (name, json!({"source":source}))
    });
    let full = json!({"request_kind":"single","mode":"cli","target_language":"zh"});
    let check = |context: &Value, expected: &str| {
        let selected = routes
            .iter()
            .filter_map(|(name, expr)| decision(expr, &catalog, context).then_some(*name))
            .collect::<Vec<_>>();
        assert_eq!(selected, [expected], "{context}");
    };
    check(&full, "continue");
    check(&json!({}), "ask-kind");
    for (field, route) in [
        ("request_kind", "ask-kind"),
        ("mode", "ask-mode"),
        ("target_language", "ask-language"),
    ] {
        let mut context = full.clone();
        context.as_object_mut().unwrap().remove(field);
        check(&context, route);
        context[field] = json!("");
        check(&context, route);
    }
}

#[test]
fn plan_bootstrap_rejects_bad_payloads_without_consuming_or_replaying_the_wait() {
    use std::process::Command;
    let app = env!("CARGO_BIN_EXE_loom");
    let owner = "loom-plan-execution";
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("loom-bootstrap-{}-{nonce}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let skill = root.join(owner);
    let assets = skill.join("assets/so-workflow");
    fs::create_dir_all(&assets).unwrap();
    let original = skill_root(owner);
    let lock_path = "assets/so-workflow/so-package-lock.json";
    let read = |file: &Path| serde_json::from_slice::<Value>(&fs::read(file).unwrap()).unwrap();
    let mut lock = read(&original.join(lock_path));
    let template = lock["runtime_implementation_selection"]["new_beta_so_workflow"]["template"]
        .as_str()
        .unwrap();
    let graph = read(&original.join(template));
    for file in [
        "SKILL.md",
        template,
        graph["contractBinding"]["path"].as_str().unwrap(),
    ] {
        fs::copy(original.join(file), skill.join(file)).unwrap();
    }
    // Only the disposable test copy selects this Cargo-built apphost.
    let version: Value = serde_json::from_slice(
        &Command::new(app)
            .env("LOOM_NO_COMPAT_HINT", "1")
            .arg("--version")
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let mut candidate = graph;
    candidate["runtimeVersion"] = version["version"].clone();
    fs::write(skill.join(template), candidate.to_string()).unwrap();
    lock["resolved_version"] = version["version"].clone();
    fs::write(skill.join(lock_path), lock.to_string()).unwrap();
    let wf = root.join("loom-plan-execution--replay.json");
    let result = root.join("result.json");
    let call = |args: &[&str], code: i32| {
        let output = Command::new(app)
            .env("LOOM_NO_COMPAT_HINT", "1")
            .arg("skill")
            .args(args)
            .arg("--workflow-file")
            .arg(&wf)
            .output()
            .unwrap();
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert_eq!(
            output.status.code(),
            Some(code),
            "{args:?}: {stdout} {}",
            String::from_utf8_lossy(&output.stderr)
        );
        stdout
    };
    call(
        &[
            "start",
            "--skill-root",
            skill.to_str().unwrap(),
            "--operation-id",
            "start",
        ],
        3,
    );
    let initial = read(&wf);
    let run = initial["runId"].as_str().unwrap();
    assert!(run.starts_with("run-"), "leaked template run id: {run}");
    let wait = &initial["activeWaitGroups"][0]["entries"][0];
    assert_eq!(wait["transitionId"], "transition.reacquire_runtime");
    let event_path = root.join("loom-plan-execution--replay.json.events.jsonl");
    let snapshot = || (fs::read(&wf).unwrap(), fs::read(&event_path).unwrap());
    let envelope = json!({
        "transition_id":wait["transitionId"],"wait_id":wait["waitId"],
        "payload":{"resolved_so_runtime":{},"runtime_preflight_result":"ready",
        "published_package_workflow_evidence":"fixture://verified-package",
        "runtime_package_identity_ref":["package"],"runtime_extraction_directory_ref":"app",
        "resolved_runtime_version_ref":version["version"]}
    });
    let resume = |payload: &Value, exit| {
        fs::write(&result, payload.to_string()).unwrap();
        call(
            &[
                "resume",
                "--result-file",
                result.to_str().unwrap(),
                "--operation-id",
                "bootstrap",
            ],
            exit,
        )
    };
    let before = snapshot();
    for invalid in [json!(false), json!("false"), json!([])] {
        let mut bad = envelope.clone();
        bad["payload"]["resolved_so_runtime"] = invalid;
        let error = resume(&bad, 2);
        let frame: Value = serde_json::from_str(error.lines().nth(1).unwrap()).unwrap();
        assert_eq!(
            frame["payload"]["diagnostic"]["code"], "CONTEXT_TYPE_MISMATCH",
            "{error}"
        );
        assert_eq!(
            frame["payload"]["diagnostic"]["field"],
            "resolved_so_runtime"
        );
        assert!(
            before == snapshot(),
            "bad payload changed the workflow or event log"
        );
    }
    let mut stale = envelope.clone();
    stale["wait_id"] = json!("obsolete");
    assert!(resume(&stale, 2).contains("WAIT_ID_MISMATCH"));
    assert!(before == snapshot(), "stale id consumed an active wait");
    let accepted = resume(&envelope, 3);
    assert_eq!(
        read(&wf)["activeWaitGroups"][0]["entries"][0]["transitionId"],
        "transition.capture_guide"
    );
    assert_eq!(read(&wf)["runId"], run);
    let recorded = fs::read_to_string(&event_path).unwrap();
    assert!(recorded.lines().count() >= 2);
    for line in recorded.lines() {
        assert_eq!(serde_json::from_str::<Value>(line).unwrap()["run_id"], run);
    }
    let after = snapshot();
    assert_eq!(resume(&envelope, 3), accepted);
    assert!(
        after == snapshot(),
        "idempotent replay changed state or events"
    );
    let mut changed = envelope;
    changed["payload"]["runtime_preflight_result"] = json!("different");
    assert!(resume(&changed, 2).contains("operation id used for different input"));
    assert!(
        after == snapshot(),
        "conflicting replay changed state or events"
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn refresh_requires_each_designer_verdict_and_matching_nonblank_evidence() {
    let (w, c) = template("loom-plan-execution");
    let expr = &w["nodes"]["transition.refresh_governed_template"]["passExpression"];
    let valid = json!({"templateRefresh":{"schemaVersion":"loom.plan.so-template-refresh.v1","producerName":"loom-skill-enhancement Workflow Designer","verdict":"passed","candidate_path":"candidate.json","static_review_path":"review.json"},
    "static_contract_review":{"verdict":"passed","path":"review.json"},
    "phase_design_evidence":{"verdict":"passed","record_key":"phaseDesignEvidence","record_path":"review.json"}});
    assert!(decision(expr, &c, &valid));
    // Some malformed evidence is rejected at catalog admission, before any predicate runs.
    let denied = |v: &Value| {
        let result = eval_bool_with_context(
            expr["source"].as_str().unwrap(),
            c.clone(),
            &v.to_string(),
            EvalLimits::default(),
        );
        match c.validate_data(v) {
            Ok(()) => assert_eq!(result, Ok(false)),
            Err(error) => assert_eq!(
                result.unwrap_err(),
                techne_loom_script_engine::ScriptError::Evaluation(error.to_string())
            ),
        }
    };
    for key in [
        "templateRefresh",
        "static_contract_review",
        "phase_design_evidence",
    ] {
        assert_eq!(c.owner(key), Some("agent"));
        assert_eq!(c.owner(&format!("{key}.verdict")), Some("agent"));
        for bad in ["unknown", "failed", ""] {
            let mut v = valid.clone();
            v[key]["verdict"] = json!(bad);
            denied(&v);
        }
        let mut v = valid.clone();
        v.as_object_mut().unwrap().remove(key);
        assert!(!decision(expr, &c, &v));
        for input in [Value::Null, json!({}), json!(false)] {
            v[key] = input;
            denied(&v);
        }
        v[key] = json!(false);
        assert!(c.validate_data(&v).is_err());
    }
    for (path, value) in [
        ("/templateRefresh/candidate_path", " \t"),
        ("/templateRefresh/producerName", "other"),
        ("/templateRefresh/static_review_path", "other"),
        ("/phase_design_evidence/record_path", "other"),
        ("/phase_design_evidence/record_key", "other"),
    ] {
        let mut v = valid.clone();
        *v.pointer_mut(path).unwrap() = json!(value);
        denied(&v);
    }
}

#[test]
fn plan_review_matrices_enforce_ownership_typed_evidence_and_consistency() {
    let (w, c) = template("loom-plan-execution");
    for (transition, key, review) in [
        (
            "transition.review_ao_skill_wording",
            "skillReview",
            json!({"schemaVersion":"loom.plan.skill-review-summary.v2","review_kind":"plan-skill-markdown","checked_in_skill_markdown_asset":"SKILL.md"}),
        ),
        (
            "transition.review_ao_workflow_designer",
            "designerReview",
            json!({"schemaVersion":"loom.plan.designer-review-summary.v2","review_kind":"plan-workflow-designer","producerName":"loom-plan-execution Workflow Designer Contract Reviewer",
        "instanceId":"instance-1","caseId":"case-1","runId":"run-1","transitionId":"transition.review_ao_workflow_designer","checked_in_workflow_designer_asset":"assets/agents/loom-plan-execution-workflow-designer.agent.md","waitId":"wait-1","targetSkillRoot":"skill-root"}),
        ),
    ] {
        let expr = &w["nodes"][transition]["passExpression"];
        let mut context = json!({"target_skill_path":"skill-root",key:review});
        context[key]["reviewPath"] = json!("review.json");
        for (verdict, findings, evidence, expected) in [
            ("needs_changes", 0, 1, false),
            ("needs_changes", 1, 0, false),
            ("needs_changes", 1, 1, true),
            ("passed", 1, 1, false),
            ("unknown", 1, 1, false),
            ("passed", 0, 0, false),
            ("passed", 0, 1, true),
        ] {
            context[key]["verdict"] = json!(verdict);
            context[key]["findingCount"] = json!(findings);
            context[key]["evidenceCount"] = json!(evidence);
            assert_eq!(
                decision(expr, &c, &context),
                expected,
                "{key} {verdict} {findings} {evidence}"
            );
        }
        assert_eq!(c.owner(key), Some("agent"));
        for path in context[key].as_object().unwrap().keys() {
            assert_eq!(c.owner(&format!("{key}.{path}")), Some("agent"), "{path}");
            let mut wrong = context.clone();
            wrong[key][path] = json!(false);
            assert!(c.validate_data(&wrong).is_err(), "{key}.{path}");
        }
        for bad in ["", "  \t", "\r\n"] {
            context[key]["reviewPath"] = json!(bad);
            assert!(!decision(expr, &c, &context));
        }
        context[key].as_object_mut().unwrap().remove("reviewPath");
        assert!(!decision(expr, &c, &context));
        context.as_object_mut().unwrap().remove(key);
        assert!(!decision(expr, &c, &context));
    }
}

#[test]
fn compile_review_requires_runtime_status_and_every_render_path() {
    let (w, c) = template("loom-plan-execution");
    let key = "workflow_compile_feedback";
    let t = &w["nodes"]["transition.compile_template"];
    let p = &t["command"]["parameters"];
    assert_eq!(t["outputPath"], key);
    assert_eq!(p["resumeOutputKey"], key);
    let inputs = p["requiredInputs"].as_array().unwrap();
    assert!(inputs.contains(&json!(key)) && !inputs.contains(&json!("compileAudit")));
    assert!(p["outputBindings"].get(key).is_none());
    assert_eq!(
        p["outputBindings"]["workflow_dataflow_json"],
        "$payload:workflow_dataflow_json"
    );
    for path in [
        key,
        "workflow_compile_feedback.status",
        "workflow_instance_file",
        "last_transition_id",
    ] {
        assert_eq!(c.owner(path), Some("runtime"));
        assert!(c.runtime_output(path).is_some());
        assert!(c.validate_data(&json!({path:123})).is_err(), "{path}");
    }
    let expr = &w["validation"]["gates"]["gate.compile_review_ready"]["passExpression"];
    let mut v = json!({"workflow_mermaid_md":"diagram.md","workflow_html":"diagram.html","workflow_analysis_json":"analysis.json","workflow_dataflow_json":"dataflow.json"});
    assert!(!decision(expr, &c, &v));
    for summary in [
        Value::Null,
        json!({}),
        json!({"status":""}),
        json!({"status":"failed"}),
    ] {
        v[key] = summary;
        assert!(!decision(expr, &c, &v));
    }
    v[key] = json!({"status":"succeeded"});
    assert!(decision(expr, &c, &v));
    for field in [
        "workflow_mermaid_md",
        "workflow_html",
        "workflow_analysis_json",
        "workflow_dataflow_json",
    ] {
        let mut copy = v.clone();
        copy.as_object_mut().unwrap().remove(field);
        assert!(!decision(expr, &c, &copy), "{field}");
    }
}
#[test]
fn plan_scope_recovery_and_wait_contracts_use_typed_owners() {
    let (w, c) = template("loom-plan-execution");
    let expr = &w["nodes"]["transition.collect_governance_scope"]["passExpression"];
    assert!(!decision(expr, &c, &json!({})));
    for value in ["", " \t\r\n\u{a0}", "   "] {
        assert!(!decision(expr, &c, &json!({"governanceScope":value})));
    }
    assert!(decision(
        expr,
        &c,
        &json!({"governanceScope":" Example scope "})
    ));
    let root = skill_root("loom-plan-execution").join("assets/so-workflow");
    let schema: Value =
        serde_json::from_slice(&fs::read(root.join("recovery-proposal.schema.json")).unwrap())
            .unwrap();
    for field in [
        "replan_strategy",
        "replan_anchor",
        "candidate_terminal_path",
        "blocker_report",
        "attempt_history",
    ] {
        assert_eq!(c.owner(field), Some("agent"), "{field}");
        assert!(c.validate_data(&json!({field:false})).is_err(), "{field}");
        assert!(!schema["properties"][field].is_null(), "{field}");
    }
    assert!(!c.declares("completion_manifest_reference"));
}

#[test]
fn enhancement_delivery_gates_verify_generated_artifacts_and_review_evidence() {
    let (w, c) = template("loom-skill-enhancement");
    let ctx = json!({
        "workflow_runtime_copy_json":"copy.json","event_log_file":"events.jsonl","workflow_mermaid_md":"diagram.md",
        "workflow_html":"diagram.html","workflow_analysis_json":"analysis.json","workflow_dataflow_json":"dataflow.json",
        "workflow_compile_feedback":{"status":"succeeded"},
        "mermaid_delivery":{"artifact_generated":true,"status":"workspace_mirror"},
        "review_fix_loop_evidence":{"path":"review.json"},"commit_report_ready":{"status":"ready"},"skill_plan_md":"plan.md",
        "governance_notes_md":"governance.md","checked_in_skill_markdown_asset":"SKILL.md",
        "checked_in_package_lock_asset":"lock.json","node_to_file_map":"map.md","internal_document_evidence":{"target_skill_contract_evidence":{"parsed":true}},
        "completion_manifest_reference":"completion.md","completion_manifest_md":"completion.md","batch_repair_evidence":{"status":"complete"},
        "aggregated_post_fix_validation":{"status":"complete"},"serial_validation_evidence":{"status":"complete"}
    });
    for gate in [
        "gate.bootstrap_compile_review",
        "gate.bootstrap_official_blocked",
        "gate.bootstrap_official_done",
    ] {
        let expr = &w["validation"]["gates"][gate]["passExpression"];
        assert!(decision(expr, &c, &ctx), "{gate}");
        for (status, generated, expected) in [
            ("runtime_path_only", true, true),
            ("runtime_path_only", false, false),
            ("workspace_mirror", false, false),
            ("failed", true, false),
        ] {
            let mut sample = ctx.clone();
            sample["mermaid_delivery"] = json!({"status":status,"artifact_generated":generated});
            assert_eq!(decision(expr, &c, &sample), expected, "{gate} {status}");
        }
        for field in ["workflow_dataflow_json", "mermaid_delivery"] {
            let mut sample = ctx.clone();
            sample.as_object_mut().unwrap().remove(field);
            assert!(!decision(expr, &c, &sample));
        }
    }
    let gate = &w["validation"]["gates"]["gate.bootstrap_official_done"];
    for key in gate["requiredOutputFamilies"].as_array().unwrap() {
        let key = key.as_str().unwrap();
        assert!(ctx.get(key).is_some(), "{key}");
        let mut sample = ctx.clone();
        sample.as_object_mut().unwrap().remove(key);
        assert!(!decision(&gate["passExpression"], &c, &sample), "{key}");
    }
    let params = &w["nodes"]["transition.finalize_lock"]["command"]["parameters"];
    let text = params["content"].as_str().unwrap();
    assert!(text.contains("# Governance Verdict") && text.contains("completion_manifest_md"));
    assert!(
        !text.contains("route_output_gate_evidence") && !text.contains("workflow_location_summary")
    );
    assert!(
        params["outputBindings"]
            .get("route_output_gate_evidence")
            .is_none()
    );
    assert_eq!(
        params["outputBindings"]["review_fix_loop_evidence"],
        "$context:review_fix_loop_evidence"
    );
    assert_eq!(
        params["outputBindings"]["completion_manifest_md"],
        "$result"
    );
    assert_eq!(
        params["outputBindings"]["completion_manifest_reference"],
        "$result"
    );
}

#[test]
fn enhancement_post_fix_requires_all_four_independent_attestations() {
    let (w, c) = template("loom-skill-enhancement");
    let expr = &w["validation"]["gates"]["gate.bootstrap_post_fix_validation"]["passExpression"];
    let key = "aggregated_post_fix_validation";
    let mut ctx = json!({key:{"status":"complete","evidenceQuoteVerified":true,"runtimeDocResolutionPolicyVerified":true,"autopilotAskPolicyVerified":true,"autopilotAskSurfacesVerified":true}});
    ctx["batch_repair_evidence"] = json!({"post_fix_review_sources_file":"sources.json"});
    ctx["post_fix_workflow_governance_validation"] = json!({"autopilot_ask_surfaces":{
        "verdict":"pass","applicableSurfaceCount":1,"reviewedSurfaceCount":1,
        "missingRequirementCount":0,"surfaceEvidenceFile":"surfaces.json"
    }});
    assert!(decision(expr, &c, &ctx));
    for (name, value) in [
        ("reviewedSurfaceCount", json!(0)),
        ("reviewedSurfaceCount", json!(2)),
        ("missingRequirementCount", json!(1)),
        ("surfaceEvidenceFile", json!("")),
        ("verdict", json!("fail")),
    ] {
        let mut broken = ctx.clone();
        broken["post_fix_workflow_governance_validation"]["autopilot_ask_surfaces"][name] = value;
        assert!(!decision(expr, &c, &broken), "{name}");
    }
    let mut missing = ctx.clone();
    missing
        .as_object_mut()
        .unwrap()
        .remove("batch_repair_evidence");
    assert!(!decision(expr, &c, &missing));
    for field in [
        "evidenceQuoteVerified",
        "runtimeDocResolutionPolicyVerified",
        "autopilotAskPolicyVerified",
        "autopilotAskSurfacesVerified",
    ] {
        ctx[key][field] = json!(false);
        assert!(!decision(expr, &c, &ctx));
        ctx[key].as_object_mut().unwrap().remove(field);
        assert!(!decision(expr, &c, &ctx));
        ctx[key][field] = json!(true);
    }
}

#[test]
fn plan_and_enhancement_templates_keep_owner_identity_and_portable_contract_binding() {
    for owner in ["loom-plan-execution", "loom-skill-enhancement"] {
        let (w, _) = template(owner);
        assert_eq!(w["ownerSkillSlug"], owner);
        assert_eq!(w["context"]["target_skill_path"], ".");
        let binding = &w["contractBinding"];
        if owner == "loom-skill-enhancement" {
            assert_eq!(binding["assetRootPath"], ".");
            assert!(binding.get("assetRootInput").is_none());
        } else {
            assert_eq!(binding["assetRootInput"], "target_skill_path");
            assert!(binding.get("assetRootPath").is_none());
        }
        assert!(
            skill_root(owner)
                .join(w["contractBinding"]["path"].as_str().unwrap())
                .is_file()
        );
        if owner == "loom-skill-enhancement" {
            assert_eq!(w["taskType"], "skill_enhancement");
            assert_eq!(w["workflowKind"], "so_self_bootstrap");
            let route = &w["validation"]["routes"]["official_runnable_route"];
            assert_eq!(
                route["requiredBlockedGateIds"][0],
                "gate.bootstrap_official_blocked"
            );
            assert!(
                skill_root(owner)
                    .join("assets/so-workflow/node-to-file-map.md")
                    .is_file()
            );
        }
        for node in w["nodes"].as_object().unwrap().values() {
            assert!(node.get("succeedExpression").is_none());
            for key in ["guardExpression", "passExpression"] {
                if let Some(expr) = node.get(key) {
                    assert!(expr["source"].is_string());
                }
            }
        }
    }
}
