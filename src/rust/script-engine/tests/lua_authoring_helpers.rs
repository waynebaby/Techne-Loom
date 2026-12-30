use serde_json::{Value, json};
use techne_loom_script_engine::{EvalLimits, eval_authoring_json};

const BUILDER: &str = include_str!("../examples/lua_workflow_builder.lua");

fn evaluate(input: Value) -> Result<Value, String> {
    let source = format!("{BUILDER}\nreturn build(input)");
    let output = eval_authoring_json(&source, &input.to_string(), EvalLimits::default())
        .map_err(|error| error.to_string())?;
    serde_json::from_str(&output).map_err(|error| error.to_string())
}

fn valid_input() -> Value {
    let input = json!({
        "sourceFile": "sample.lua",
        "instanceId": "sample", "runtimeBinding": "rust-so", "runtimeVersion": "0.1.0",
        "base": {"instanceId":"demo", "description":"Preserve this intent."},
        "states": [
            {"key":"start", "name":"Start", "description":"Begin the task.", "line":2, "transitionIds":["transition.collect"]},
            {"key":"review", "name":"Review", "description":"Review returned evidence.", "line":8, "transitionIds":["transition.wait"]},
            {"key":"route", "name":"Route", "description":"Choose the result route.", "line":13, "transitionIds":["transition.accept","transition.reject"]},
            {"key":"done", "name":"Done", "description":"Finish after a valid result.", "line":22, "transitionIds":[]}
        ],
        "tasks": [
            {"key":"collect", "name":"collect", "line":4, "target":"state.review", "commandName":"sample.collect", "description":"Collect evidence.", "parameters":{"emptyObject":{},"emptyArray":[],"nullable":null}},
            {"id":"transition.wait", "name":"Wait for evidence", "line":10, "target":"state.route", "commandName":"sample.wait", "wait":true, "description":"One external boundary."}
        ],
        "conditions": [{"name":"result", "line":14, "requiredOutputs":["result"], "branches":[
            {"key":"accept", "name":"accept", "line":15, "target":"state.done", "guard":"return (ctx:has('result')) == true", "pass":"return (ctx:has('result')) == true", "produces":["result"], "description":"Accept complete result."},
            {"key":"reject", "name":"reject", "line":19, "target":"state.done", "guard":"return (not ctx:has('result')) == true", "pass":"return (not ctx:has('result')) == true", "produces":["result"], "description":"Route incomplete result."}
        ]}]
    });
    json!({"input": input})
}

#[test]
fn lua_helper_composes_sequence_condition_and_one_external_wait_with_source_map() {
    let output = evaluate(valid_input()).expect("authoring helper should build candidate");
    let workflow = &output["workflow"];
    assert_eq!(workflow["description"], "Preserve this intent.");
    assert_eq!(
        workflow["nodes"]["transition.collect"]["stepKind"],
        "subagentCall"
    );
    assert_eq!(
        workflow["nodes"]["transition.wait"]["stepKind"],
        "waitResume"
    );
    assert_eq!(
        workflow["nodes"]["transition.wait"]["command"]["parameters"],
        json!({})
    );
    assert_eq!(
        workflow["nodes"]["transition.accept"]["guardExpression"]["source"],
        "return (ctx:has('result')) == true"
    );
    let fields = techne_loom_script_engine::ContextCatalog::from_json(
        r#"[{"path":"result","kind":"string","nullable":false}]"#,
    )
    .unwrap();
    for name in ["transition.accept", "transition.reject"] {
        for stage in ["guardExpression", "passExpression"] {
            let expr = workflow["nodes"][name][stage]["source"].as_str().unwrap();
            techne_loom_script_engine::compile_predicate(expr.as_bytes(), &fields).unwrap();
        }
    }
    assert_eq!(
        workflow["nodes"]["transition.reject"]["targetNodeId"],
        "state.done"
    );
    assert_eq!(
        workflow["nodes"]["state.start"]["groups"][0]["transitionIds"][0],
        "transition.collect"
    );
    assert_eq!(
        output["sourceMap"]["transition.accept"],
        json!({"file":"sample.lua","line":15})
    );
    assert!(
        workflow["sourceMap"].is_null(),
        "source map stays outside canonical candidate"
    );
}

#[test]
fn lua_helper_keeps_explicit_null_empty_containers_and_missing_distinct() {
    let output = evaluate(valid_input()).expect("typed inputs should survive");
    let parameters = &output["workflow"]["nodes"]["transition.collect"]["command"]["parameters"];
    assert_eq!(parameters["emptyObject"], json!({}));
    assert_eq!(parameters["emptyArray"], json!([]));
    assert!(parameters["nullable"].is_null());
    assert!(parameters.get("notSupplied").is_none());
    let wait_parameters = &output["workflow"]["nodes"]["transition.wait"]["command"]["parameters"];
    assert_eq!(wait_parameters, &json!({}));
}

#[test]
fn lua_helper_rejects_duplicate_ids_and_unknown_targets() {
    let mut duplicate = valid_input();
    duplicate["input"]["states"][0]["id"] = json!("state.review");
    assert!(
        evaluate(duplicate)
            .unwrap_err()
            .contains("LOOM.BUILDER.ID_CONFLICT")
    );

    let mut missing = valid_input();
    missing["input"]["tasks"][0]["target"] = json!("state.absent");
    assert!(
        evaluate(missing)
            .unwrap_err()
            .contains("LOOM.BUILDER.TARGET_UNKNOWN")
    );
}

#[test]
fn lua_helper_rejects_invalid_types_and_branch_without_required_producer() {
    let mut invalid_type = valid_input();
    invalid_type["input"]["tasks"][0]["parameters"] = json!("not an object");
    assert!(
        evaluate(invalid_type)
            .unwrap_err()
            .contains("LOOM.BUILDER.PARAMETERS_TYPE")
    );

    let mut missing_producer = valid_input();
    missing_producer["input"]["conditions"][0]["branches"][1]["produces"] = json!([]);
    assert!(
        evaluate(missing_producer)
            .unwrap_err()
            .contains("LOOM.BUILDER.BRANCH_PRODUCER_MISSING")
    );
}

#[test]
fn lua_helper_rejects_parallel_projection_conflicts_without_adding_fanout() {
    let mut conflict = valid_input();
    conflict["input"]["parallelProjections"] = json!([
        {"result":"left"}, {"result":"right"}
    ]);
    assert!(
        evaluate(conflict)
            .unwrap_err()
            .contains("LOOM.BUILDER.MERGE_CONFLICT")
    );
}

#[test]
fn lua_helper_distinguishes_missing_and_explicit_null_base() {
    let mut missing = valid_input();
    missing["input"].as_object_mut().unwrap().remove("base");
    assert!(
        evaluate(missing).is_ok(),
        "missing base creates an empty object"
    );

    let mut explicit_null = valid_input();
    explicit_null["input"]["base"] = Value::Null;
    assert!(
        evaluate(explicit_null)
            .unwrap_err()
            .contains("LOOM.BUILDER.BASE_NULL")
    );
}

#[test]
fn real_skill_build_and_compile_accept_the_lua_helper_candidate() {
    use std::process::Command;

    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let script = root.join("examples/lua_workflow_builder.lua");
    let output_root = std::env::temp_dir().join(format!(
        "loom-lua-authoring-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&output_root).unwrap();
    let input = output_root.join("input.json");
    let workflow = output_root.join("workflow.json");
    std::fs::write(&input, include_str!("fixtures/lua_authoring_input.json")).unwrap();

    let build = Command::new(env!("CARGO_BIN_EXE_loom"))
        .env("LOOM_NO_COMPAT_HINT", "1")
        .args([
            "skill",
            "--workflow-script",
            "--mode",
            "build",
            "--script-file",
        ])
        .arg(&script)
        .arg("--input-file")
        .arg(&input)
        .arg("--output-file")
        .arg(&workflow)
        .output()
        .unwrap();
    assert!(
        build.status.success(),
        "Build failed: {}",
        String::from_utf8_lossy(&build.stdout)
    );
    assert!(workflow.is_file());

    let compile = Command::new(env!("CARGO_BIN_EXE_loom"))
        .env("LOOM_NO_COMPAT_HINT", "1")
        .args(["skill", "compile", "--workflow-file"])
        .arg(&workflow)
        .output()
        .unwrap();
    assert!(
        compile.status.success(),
        "compile failed: {}",
        String::from_utf8_lossy(&compile.stdout)
    );
    let read_workflow =
        || serde_json::from_slice::<Value>(&std::fs::read(&workflow).unwrap()).unwrap();
    let run = Command::new(env!("CARGO_BIN_EXE_loom"))
        .env("LOOM_NO_COMPAT_HINT", "1")
        .args(["skill", "run", "--workflow-file"])
        .arg(&workflow)
        .output()
        .unwrap();
    assert_eq!(
        run.status.code(),
        Some(3),
        "{:?}",
        String::from_utf8_lossy(&run.stdout)
    );
    for (index, id) in ["transition.collect", "transition.wait"]
        .into_iter()
        .enumerate()
    {
        let before = read_workflow();
        let waits = &before["activeWaitGroups"][0]["entries"];
        assert_eq!(waits.as_array().unwrap().len(), 1);
        assert_eq!(waits[0]["transitionId"], id);
        assert_eq!(waits[0]["completed"], false);
        let result = output_root.join(format!("input-{index}.json"));
        let payload = json!({"transition_id":id,"wait_id":waits[0]["waitId"],"payload":{}});
        std::fs::write(&result, payload.to_string()).unwrap();
        let request = || {
            Command::new(env!("CARGO_BIN_EXE_loom"))
                .env("LOOM_NO_COMPAT_HINT", "1")
                .args(["skill", "resume", "--workflow-file"])
                .arg(&workflow)
                .arg("--result-file")
                .arg(&result)
                .arg("--operation-id")
                .arg(format!("resume-{index}"))
                .output()
                .unwrap()
        };
        let response = request();
        assert_eq!(
            response.status.code(),
            Some(if index == 0 { 3 } else { 0 }),
            "{:?}",
            String::from_utf8_lossy(&response.stdout)
        );
        let after = read_workflow();
        assert_eq!(request().stdout, response.stdout);
        assert_eq!(read_workflow(), after);
    }
    assert_eq!(read_workflow()["status"], "succeeded");
    let _ = std::fs::remove_dir_all(output_root);
}

// A line-number citation is part of the recovery instructions the user
// receives. Verify both published template formats against the same text.
#[test]
fn skill_template_evidence_quotes_match_their_local_line_ranges() {
    use std::{fs, path::Path};
    let skills = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../.agents/skills");
    for owner in ["loom-plan-execution", "loom-skill-enhancement"] {
        let root = skills.join(owner).canonicalize().unwrap();
        for suffix in ["json", "lua.json"] {
            let name = format!("{owner}--so-template.{suffix}");
            let template = root.join("assets/so-workflow").join(&name);
            let graph: Value = serde_json::from_slice(&fs::read(&template).unwrap()).unwrap();
            let mut count = 0;
            for (gate, definition) in graph["validation"]["gates"].as_object().unwrap() {
                let Some(guidance) = definition.get("failureGuidance") else {
                    continue;
                };
                let refs = guidance["evidenceReferences"].as_array().unwrap();
                assert!(!refs.is_empty(), "{name}: {gate}");
                for reference in refs {
                    let file = Path::new(reference["path"].as_str().unwrap());
                    assert!(file.is_relative() && !file.as_os_str().is_empty());
                    let path = root.join(file).canonicalize().unwrap();
                    assert!(path.starts_with(&root), "{}", file.display());
                    let text = fs::read_to_string(path).unwrap();
                    let lines = text.lines().collect::<Vec<_>>();
                    let first = reference["startLine"].as_u64().unwrap() as usize;
                    let last = reference["endLine"].as_u64().unwrap() as usize;
                    let quote = reference["quote"].as_str().unwrap();
                    let location = format!("{name}: {gate} {}:{first}-{last}", file.display());
                    assert!(
                        first > 0 && first <= last && last <= lines.len(),
                        "{location}"
                    );
                    assert!(
                        !quote.trim().is_empty()
                            && lines[first - 1..last].join("\n").contains(quote),
                        "{location} missing {quote:?}"
                    );
                    count += 1;
                }
            }
            assert!(count > 0, "{name} has no evidence references");
        }
    }
}
