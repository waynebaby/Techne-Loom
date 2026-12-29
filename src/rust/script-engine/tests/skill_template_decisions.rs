use std::{fs, path::Path};

use serde_json::{Value, json};
use techne_loom_script_engine::{
    ContextCatalog, EvalLimits, compile_decision, eval_bool_with_context,
};

fn template(owner: &str) -> (Value, ContextCatalog) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../.agents/skills")
        .join(owner);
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
    for owner in ["loom-plan-execution", "loom-skill-enhancement"] {
        let (graph, catalog) = template(owner);
        let check = |id: &str, key: &str, expression: &Value| {
            let source = expression["source"].as_str().unwrap();
            compile_decision(source.as_bytes(), &catalog)
                .unwrap_or_else(|error| panic!("{owner} {id}.{key}: {error}"));
            // At the first handoff most fields have no producer result yet.
            // Even a blocked decision must return one boolean without a Lua error.
            let _ = decision(expression, &catalog, &json!({}));
        };
        for (id, node) in graph["nodes"].as_object().unwrap() {
            if node["$kind"] != "state" {
                for key in ["guardExpression", "passExpression"] {
                    check(id, key, &node[key]);
                }
            }
        }
        for (id, gate) in graph["validation"]["gates"].as_object().unwrap() {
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

#[test]
fn enhancement_draft_requires_a_nonnegative_node_count_and_consistent_optional_set_ids() {
    let (graph, catalog) = template("loom-skill-enhancement");
    let expr = &graph["nodes"]["transition.draft_template"]["passExpression"];
    let report = |kind: &str| {
        json!({
            "schemaVersion":format!("workflow-designer.{kind}.v1"),
            "verdict":"passed","runtimeVersion":graph["runtimeVersion"],"path":format!("{kind}.json")
        })
    };
    let mut context = json!({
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
    // The old unguarded order comparison raised "attempt to compare number with nil".
    assert!(!decision(expr, &catalog, &context));
    for (count, accepted) in [(-1, false), (0, true), (1, true)] {
        context["phase_design_evidence"]["authored_state_node_count"] = json!(count);
        assert_eq!(decision(expr, &catalog, &context), accepted);
    }
    context["reference_manifest"]["generationSetId"] = json!("set-a");
    assert!(!decision(expr, &catalog, &context));
    context["schema_demo_input"]["generationSetId"] = json!("set-b");
    assert!(!decision(expr, &catalog, &context));
    context["schema_demo_input"]["generationSetId"] = json!("set-a");
    assert!(decision(expr, &catalog, &context));
}
