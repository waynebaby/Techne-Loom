use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    time::{SystemTime, UNIX_EPOCH},
};

struct TempRoot(PathBuf);
impl TempRoot {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "loom-schema-roundtrip-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
    fn path(&self) -> &Path {
        &self.0
    }
}
impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(app: &Path, cwd: &Path, args: &[&str]) -> Output {
    Command::new(app)
        .args(args)
        .current_dir(cwd)
        .output()
        .unwrap_or_else(|error| panic!("cannot run {app:?} {args:?}: {error}"))
}

fn assert_success(output: &Output, label: &str) {
    assert!(
        output.status.success(),
        "{label} failed ({}):\nstdout:\n{}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn payloads(output: &Output) -> Vec<Value> {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line.trim()).ok())
        .filter_map(|value| value.get("payload").cloned())
        .collect()
}

fn latest_payload(output: &Output) -> Value {
    payloads(output)
        .into_iter()
        .rev()
        .find(|value| value.get("status").is_some())
        .unwrap_or_else(|| {
            panic!(
                "no CLI status frame in:\n{}",
                String::from_utf8_lossy(&output.stdout)
            )
        })
}

fn reviewed_expression_map() -> Value {
    // Each key is the exact C# expression source from WorkflowSchemaDemoExporter.
    // Translations are manually reviewed Lua 5.4 predicates; no runtime parser
    // or translator participates in this fixture.
    json!({
        "translator":"loom-schema-roundtrip-reviewed-map-v1",
        "reviewer":"Techne Loom Rust integration fixture",
        "expressions":{
            "true":"return (true) == true",
            "context.Get<object>(\"memory.snapshot\") != null":"return (ctx:get(\"memory.snapshot\") ~= nil) == true",
            "context.Get<string>(\"draft.plan\") != null":"return (ctx:get(\"draft.plan\") ~= nil) == true",
            "context.Get<string>(\"memory.persisted\") != null":"return (ctx:get(\"memory.persisted\") ~= nil) == true",
            "context.Get<string>(\"tool.result\") != null":"return (ctx:get(\"tool.result\") ~= nil) == true",
            "context.Get<string>(\"model.result\") != null":"return (ctx:get(\"model.result\") ~= nil) == true",
            "context.Get<string>(\"review.result\") != null":"return (ctx:get(\"review.result\") ~= nil) == true",
            "!context.Get<bool>(\"needs_rework\")":"return (not ctx:get(\"needs_rework\")) == true",
            "context.Get<bool>(\"needs_rework\")":"return (ctx:get(\"needs_rework\") == true) == true",
            "context.Get<bool>(\"needs_rework\") == false":"return (ctx:get(\"needs_rework\") == false) == true",
            "context.Get<string>(\"completion_manifest\") != null":"return (ctx:get(\"completion_manifest\") ~= nil) == true",
            "context.Get<string>(\"tool_summary\") != null":"return (ctx:get(\"tool_summary\") ~= nil) == true"
        }
    })
}

fn source_demo(root: &Path, app: &Path) -> PathBuf {
    let directory = root.join("dotnet-schema-demo");
    fs::create_dir_all(&directory).unwrap();
    let output = run(
        app,
        root,
        &["skill", "--schema-demo-output", directory.to_str().unwrap()],
    );
    assert_success(&output, ".NET --schema-demo-output");
    let demo = directory.join("workflow.demo.json");
    assert!(
        demo.is_file(),
        ".NET schema demo omitted workflow.demo.json"
    );
    demo
}

fn wait_pair(payload: &Value) -> (String, String) {
    let transition = payload["transition_id"]
        .as_str()
        .expect("boundary transition_id");
    let wait = payload["wait_id"].as_str().expect("boundary wait_id");
    assert!(!wait.trim().is_empty());
    assert!(
        payload["pending_waits"]
            .as_array()
            .unwrap()
            .iter()
            .any(|pair| pair["transition_id"] == transition && pair["wait_id"] == wait)
    );
    (transition.to_owned(), wait.to_owned())
}

struct ResumeCase<'a> {
    app: &'a Path,
    workdir: &'a Path,
    workflow: &'a Path,
    result_path: &'a Path,
    transition: String,
    wait: String,
    result: &'a str,
    expected_exit: i32,
    label: &'a str,
}

fn resume_with(case: ResumeCase<'_>) -> Value {
    fs::write(
        case.result_path,
        serde_json::to_vec_pretty(&json!({
            "transition_id": case.transition,
            "correlation_key": null,
            "wait_id": case.wait,
            "payload":{"result":case.result}
        }))
        .unwrap(),
    )
    .unwrap();
    let output = run(
        case.app,
        case.workdir,
        &[
            "skill",
            "resume",
            "--workflow-file",
            case.workflow.to_str().unwrap(),
            "--result-file",
            case.result_path.to_str().unwrap(),
            "--audit-output",
            case.workdir.join("audit").to_str().unwrap(),
        ],
    );
    assert_eq!(
        output.status.code(),
        Some(case.expected_exit),
        "{}: {output:?}",
        case.label
    );
    latest_payload(&output)
}

fn exercise_workflow(app: &Path, root: &Path, label: &str, template: &Path) -> Value {
    let workflow_dir = root.join(label);
    fs::create_dir_all(&workflow_dir).unwrap();
    let workflow = workflow_dir.join("workflow.json");
    fs::copy(template, &workflow).unwrap();
    let compile = run(
        app,
        &workflow_dir,
        &[
            "skill",
            "compile",
            "--workflow-file",
            workflow.to_str().unwrap(),
            "--audit-output",
            workflow_dir.join("compile-audit").to_str().unwrap(),
        ],
    );
    assert_success(&compile, &format!("{label} compile"));

    let initial = run(
        app,
        &workflow_dir,
        &[
            "skill",
            "run",
            "--workflow-file",
            workflow.to_str().unwrap(),
            "--audit-output",
            workflow_dir.join("audit").to_str().unwrap(),
        ],
    );
    assert_eq!(
        initial.status.code(),
        Some(3),
        "{label} should stop at its first external boundary: {initial:?}"
    );
    let initial_payload = latest_payload(&initial);
    assert_eq!(
        initial_payload["current_step_kind"], "ModelThink",
        "{label}"
    );
    let (transition, wait) = wait_pair(&initial_payload);
    assert_eq!(transition, "transition.model_think", "{label}");
    let first = resume_with(ResumeCase {
        app,
        workdir: &workflow_dir,
        workflow: &workflow,
        result_path: &workflow_dir.join("model-result.json"),
        transition,
        wait,
        result: "model reviewed",
        expected_exit: 3,
        label,
    });
    assert_eq!(first["current_step_kind"], "WaitResume", "{label}");
    let after_first: Value = serde_json::from_slice(&fs::read(&workflow).unwrap()).unwrap();
    assert_eq!(
        after_first["context"]["model_summary"], "model reviewed",
        "{label}"
    );

    let (transition, wait) = wait_pair(&first);
    assert_eq!(transition, "transition.wait_resume", "{label}");
    let final_payload = resume_with(ResumeCase {
        app,
        workdir: &workflow_dir,
        workflow: &workflow,
        result_path: &workflow_dir.join("review-result.json"),
        transition,
        wait,
        result: "review accepted",
        expected_exit: 0,
        label,
    });
    assert_eq!(final_payload["status"], "completed", "{label}");
    let final_workflow: Value = serde_json::from_slice(&fs::read(&workflow).unwrap()).unwrap();
    assert_eq!(final_workflow["status"], "succeeded", "{label}");
    assert_eq!(
        final_workflow["context"]["tool_summary"], "tool result",
        "{label}"
    );
    assert_eq!(
        final_workflow["context"]["model_summary"], "model reviewed",
        "{label}"
    );
    assert_eq!(
        final_workflow["context"]["review_summary"], "review accepted",
        "{label}"
    );
    assert_eq!(final_workflow["context"]["needs_rework"], false, "{label}");
    let artifact = final_workflow["context"]["completion_manifest"]
        .as_str()
        .unwrap();
    let artifact_path = if Path::new(artifact).is_absolute() {
        PathBuf::from(artifact)
    } else {
        workflow_dir.join(artifact)
    };
    assert_eq!(
        fs::read_to_string(artifact_path).unwrap(),
        "complex demo artifact",
        "{label}"
    );
    let audit = final_payload["audit_artifacts"]["step_directory"]
        .as_str()
        .expect("audit step directory");
    assert!(
        Path::new(audit).join("workflow.json").is_file(),
        "{label} audit did not preserve workflow.json"
    );
    assert!(
        Path::new(audit).join("workflow.mermaid.md").is_file(),
        "{label} audit has no Mermaid artifact"
    );
    final_workflow
}

fn branch_template(source: &Path, destination: &Path, needs_rework: bool) {
    let mut workflow: Value = serde_json::from_slice(&fs::read(source).unwrap()).unwrap();
    workflow["nodes"]["transition.state_update"]["command"]["parameters"]["updates"]["needs_rework"] =
        json!(needs_rework);
    fs::write(destination, serde_json::to_vec_pretty(&workflow).unwrap()).unwrap();
}

fn string_branch_template(source: &Path, destination: &Path, request: &str) {
    let mut workflow: Value = serde_json::from_slice(&fs::read(source).unwrap()).unwrap();
    workflow["context"]["request"] = json!(request);
    fs::write(destination, serde_json::to_vec_pretty(&workflow).unwrap()).unwrap();
}

fn decision_route(workflow: &Value) -> Vec<&str> {
    workflow["history"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| {
            let id = e["nodeId"].as_str()?;
            if !matches!(
                id,
                "transition.approve" | "transition.rework" | "transition.reset_rework"
            ) {
                return None;
            }
            assert_eq!(e["nodeType"], "transition");
            assert_eq!(e["status"], "succeeded");
            assert!(e["timestamp"].is_string());
            if workflow["runtimeBinding"] == "rust-so" {
                assert_eq!(e["transitionId"], id);
            }
            Some(id)
        })
        .collect()
}

fn assert_branch_run(app: &Path, root: &Path, label: &str, template: &Path, expected_rework: bool) {
    let final_workflow = exercise_workflow(app, root, label, template);
    let expected = if expected_rework {
        vec![
            "transition.rework",
            "transition.reset_rework",
            "transition.approve",
        ]
    } else {
        vec!["transition.approve"]
    };
    assert_eq!(
        decision_route(&final_workflow),
        expected,
        "{label} selected wrong branch"
    );
}

fn assert_string_gate_failure(app: &Path, root: &Path, label: &str, path: &Path) {
    let audit = root.join(format!("{label}-audit"));
    let result = run(
        app,
        root,
        &[
            "skill",
            "run",
            "--workflow-file",
            path.to_str().unwrap(),
            "--audit-output",
            audit.to_str().unwrap(),
        ],
    );
    assert_eq!(
        result.status.code(),
        Some(2),
        "{label} should reject false: {result:?}"
    );
    let state: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    assert_eq!(state["status"], "failed", "{label}");
    assert_eq!(state["currentNodeId"], "state.start");
    let failure = state["history"].as_array().unwrap().last().unwrap();
    assert_eq!(failure["nodeId"], "transition.memory_read");
    assert_eq!(failure["status"], "failed");
    assert!(decision_route(&state).is_empty());
    assert!(state["context"].get("completion_manifest").is_none());
}

#[test]
#[ignore = "requires the managed apphost to generate and execute the baseline"]
fn schema_demo_expression_map_migrates_and_runs_both_hosts() {
    let rust = std::env::var_os("LOOM_RUST_APPHOST")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_loom")));
    let dotnet = PathBuf::from(
        std::env::var_os("LOOM_DOTNET_APPHOST")
            .expect("set LOOM_DOTNET_APPHOST for paired validation"),
    );
    assert!(rust.is_file() && dotnet.is_file(), "expected two apphosts");
    let root = TempRoot::new();
    let original = source_demo(root.path(), &dotnet);
    let source: Value = serde_json::from_slice(&fs::read(&original).unwrap()).unwrap();
    assert_eq!(source["runtimeBinding"], "dotnet-so");
    assert!(
        source["nodes"].as_object().unwrap().len() >= 20,
        "expected the authentic complex .NET schema graph"
    );
    let expressions = source["nodes"]
        .as_object()
        .unwrap()
        .values()
        .flat_map(|node| {
            [
                &node["guardExpression"]["source"],
                &node["passExpression"]["source"],
                &node["succeedExpression"]["source"],
            ]
        })
        .filter_map(Value::as_str)
        .filter(|expression| {
            expression.starts_with("context.Get") || expression.starts_with("!context.Get")
        })
        .collect::<std::collections::BTreeSet<_>>();
    let mapping = reviewed_expression_map();
    for expression in expressions {
        assert!(
            mapping["expressions"].get(expression).is_some(),
            "missing manually reviewed exact expression mapping: {expression}"
        );
    }

    let original_copy = root.path().join("original-workflow.demo.json");
    fs::copy(&original, &original_copy).unwrap();
    let bindings = root.path().join("reviewed-bindings.json");
    fs::write(&bindings, serde_json::to_vec_pretty(&mapping).unwrap()).unwrap();
    let rust_workflow = root.path().join("rust-workflow.json");
    let migration = run(
        &rust,
        root.path(),
        &[
            "skill",
            "migrate-workflow",
            "--input-file",
            original_copy.to_str().unwrap(),
            "--bindings-file",
            bindings.to_str().unwrap(),
            "--output-file",
            rust_workflow.to_str().unwrap(),
        ],
    );
    assert_success(&migration, "Rust workflow migration");
    let migrated: Value = serde_json::from_slice(&fs::read(&rust_workflow).unwrap()).unwrap();
    assert_eq!(migrated["runtimeBinding"], "rust-so");
    assert_eq!(migrated["expressionBinding"]["language"], "lua");

    exercise_workflow(&rust, root.path(), "rust-run", &rust_workflow);

    exercise_workflow(&dotnet, root.path(), "dotnet-run", &original);
}

#[test]
#[ignore = "requires the managed apphost for the reference snapshot"]
fn bounded_asset_text_and_digest_agree_across_hosts() {
    let root = TempRoot::new();
    let dir = root.path();
    let rust = std::env::var_os("LOOM_RUST_APPHOST")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_loom")));
    let managed = PathBuf::from(std::env::var_os("LOOM_DOTNET_APPHOST").expect("paired apphost"));
    let demo = source_demo(dir, &managed);
    let mut w: Value = serde_json::from_slice(&fs::read(demo).unwrap()).unwrap();
    fs::write(dir.join("内容.txt"), "\u{feff}é 🌿&'<>\"+ \\ \n\u{60}\t AB").unwrap();
    w["nodes"]["transition.memory_read"]["command"]["parameters"] = json!({
        "keys":["request"],"checkedInAssets":["内容.txt"],"assetRootPath":dir,
        "boundedContext":true,"maxContentCharacters":17
    });
    let original = dir.join("original.json");
    let translated = dir.join("translated.json");
    let review = dir.join("review.json");
    fs::write(&original, w.to_string()).unwrap();
    fs::write(&review, reviewed_expression_map().to_string()).unwrap();
    let result = run(
        &rust,
        dir,
        &[
            "skill",
            "migrate-workflow",
            "--input-file",
            original.to_str().unwrap(),
            "--bindings-file",
            review.to_str().unwrap(),
            "--output-file",
            translated.to_str().unwrap(),
        ],
    );
    assert_success(&result, "reviewed bounded graph");
    let snapshot = |app: &Path, graph: &Path, audit: &str| {
        let started = run(
            app,
            dir,
            &[
                "skill",
                "run",
                "--workflow-file",
                graph.to_str().unwrap(),
                "--audit-output",
                dir.join(audit).to_str().unwrap(),
            ],
        );
        assert_eq!(started.status.code(), Some(3), "{started:?}");
        let state: Value = serde_json::from_slice(&fs::read(graph).unwrap()).unwrap();
        state["context"]["memory"]["snapshot"].clone()
    };
    let baseline = snapshot(&managed, &original, "net-audit");
    assert_eq!(baseline["context_hash"].as_str().unwrap().len(), 64);
    assert_eq!(snapshot(&rust, &translated, "rust-audit"), baseline);
}

#[test]
#[ignore = "requires paired managed and Rust apphosts for auto migration differential validation"]
fn schema_demo_auto_migration_preserves_boolean_branch_behavior() {
    let rust = std::env::var_os("LOOM_RUST_APPHOST")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_loom")));
    let dotnet = PathBuf::from(
        std::env::var_os("LOOM_DOTNET_APPHOST")
            .expect("set LOOM_DOTNET_APPHOST for paired validation"),
    );
    assert!(rust.is_file() && dotnet.is_file(), "expected two apphosts");
    let root = TempRoot::new();
    let original = source_demo(root.path(), &dotnet);
    let auto_workflow = root.path().join("auto-translated-workflow.json");
    let migration = run(
        &rust,
        root.path(),
        &[
            "skill",
            "migrate-workflow",
            "--input-file",
            original.to_str().unwrap(),
            "--auto",
            "--output-file",
            auto_workflow.to_str().unwrap(),
        ],
    );
    assert_success(&migration, "automatic schema workflow migration");
    let migrated: Value = serde_json::from_slice(&fs::read(&auto_workflow).unwrap()).unwrap();
    assert_eq!(migrated["runtimeBinding"], "rust-so");
    assert_eq!(migrated["expressionBinding"]["language"], "lua");

    // The graph's state update determines whether the true rework guard fires.
    // The reset step then exercises `needs_rework == false`, and both variants
    // exercise the complementary `!needs_rework` approval guard.
    for needs_rework in [false, true] {
        let branch_label = if needs_rework { "true" } else { "false" };
        let original_branch = root.path().join(format!("dotnet-{branch_label}.json"));
        let translated_branch = root.path().join(format!("rust-{branch_label}.json"));
        branch_template(&original, &original_branch, needs_rework);
        branch_template(&auto_workflow, &translated_branch, needs_rework);
        assert_branch_run(
            &dotnet,
            root.path(),
            &format!("dotnet-{branch_label}"),
            &original_branch,
            needs_rework,
        );
        assert_branch_run(
            &rust,
            root.path(),
            &format!("rust-{branch_label}"),
            &translated_branch,
            needs_rework,
        );
    }
}

#[test]
#[ignore = "requires paired managed and Rust apphosts for string-context migration differential validation"]
fn schema_demo_auto_migration_preserves_string_true_false_branches() {
    let rust = std::env::var_os("LOOM_RUST_APPHOST")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_loom")));
    let dotnet = PathBuf::from(
        std::env::var_os("LOOM_DOTNET_APPHOST")
            .expect("set LOOM_DOTNET_APPHOST for paired validation"),
    );
    assert!(rust.is_file() && dotnet.is_file(), "expected two apphosts");
    let root = TempRoot::new();
    let original = source_demo(root.path(), &dotnet);

    let string_source = root.path().join("string-branch-source.json");
    let mut variant: Value = serde_json::from_slice(&fs::read(&original).unwrap()).unwrap();
    // Treat the caller's request as the approval token for the first gate.
    variant["nodes"]["transition.memory_read"]["passExpression"]["source"] =
        json!(r#"context.Get<string>("request") == "true""#);
    fs::write(&string_source, serde_json::to_vec_pretty(&variant).unwrap()).unwrap();

    let auto_workflow = root.path().join("string-auto-workflow.json");
    let migration = run(
        &rust,
        root.path(),
        &[
            "skill",
            "migrate-workflow",
            "--input-file",
            string_source.to_str().unwrap(),
            "--auto",
            "--output-file",
            auto_workflow.to_str().unwrap(),
        ],
    );
    assert_success(&migration, "automatic string-context workflow migration");
    let migrated: Value = serde_json::from_slice(&fs::read(&auto_workflow).unwrap()).unwrap();
    assert_eq!(migrated["runtimeBinding"], "rust-so");
    let translated = migrated["nodes"]["transition.memory_read"]["passExpression"]["source"]
        .as_str()
        .expect("translated string predicate");
    assert!(translated.contains("ctx:has(\"request\")"), "{translated}");
    assert!(
        translated.contains("ctx:get(\"request\") == \"true\""),
        "{translated}"
    );
    assert!(
        migrated["expressionBinding"]["requiredExpressionCapabilities"]
            == json!(["loom.expression.context.get", "loom.expression.context.has"]),
        "auto migration must emit its declared expression capabilities"
    );

    for request in ["false", "true"] {
        let original_branch = root.path().join(format!("managed-{request}.json"));
        let translated_branch = root.path().join(format!("rust-{request}.json"));
        string_branch_template(&string_source, &original_branch, request);
        string_branch_template(&auto_workflow, &translated_branch, request);
        if request == "true" {
            assert_branch_run(
                &dotnet,
                root.path(),
                "managed-approved",
                &original_branch,
                false,
            );
            assert_branch_run(
                &rust,
                root.path(),
                "rust-approved",
                &translated_branch,
                false,
            );
        } else {
            assert_string_gate_failure(&dotnet, root.path(), "managed-rejected", &original_branch);
            assert_string_gate_failure(&rust, root.path(), "rust-rejected", &translated_branch);
        }
    }

    let mixed_source = root.path().join("mixed-type-source.json");
    let mut mixed: Value = serde_json::from_slice(&fs::read(&string_source).unwrap()).unwrap();
    mixed["nodes"]["transition.approve"]["guardExpression"]["source"] =
        json!(r#"context.Get<string>("request") == true"#);
    fs::write(&mixed_source, serde_json::to_vec_pretty(&mixed).unwrap()).unwrap();
    let rejected_output = root.path().join("must-not-be-written.json");
    let rejection = run(
        &rust,
        root.path(),
        &[
            "skill",
            "migrate-workflow",
            "--input-file",
            mixed_source.to_str().unwrap(),
            "--auto",
            "--output-file",
            rejected_output.to_str().unwrap(),
        ],
    );
    assert!(
        !rejection.status.success(),
        "mixed string/bool comparison was accepted"
    );
    let message = format!(
        "{}\n{}",
        String::from_utf8_lossy(&rejection.stdout),
        String::from_utf8_lossy(&rejection.stderr)
    );
    assert!(
        message.contains("nodes[transition.approve].guardExpression")
            && message.contains("string")
            && message.contains("--bindings-file"),
        "unexpected mixed-type migration diagnostic: {message}"
    );
    assert!(
        !rejected_output.exists(),
        "rejected migration wrote an output file"
    );
}
