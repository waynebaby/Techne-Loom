use super::*;
use crate::governance::tests::governed;
use techne_loom_script_engine::{compile_decision, context_capabilities, static_reads};
const GET: &str = "loom.expression.context.get";
const HAS: &str = "loom.expression.context.has";
fn catalog() -> ContextCatalog {
    ContextCatalog::from_json(
        &json!([
        {"path":"approved","type":"string","nullable":false},
        {"path":"other","type":"string","nullable":false},
        {"path":"items","type":"array","itemType":"string","nullable":false}])
        .to_string(),
    )
    .unwrap()
}

#[test]
fn lua_contract_rejects_undeclared_capabilities_and_propagates_each_code_once() {
    for (source, expected) in [
        (
            "return (ctx:has('absent')) == true",
            "CONTEXT.FIELD_UNDECLARED",
        ),
        (
            "return (ctx:bool('absent')) == true",
            "CONTEXT.FIELD_UNDECLARED",
        ),
        (
            "return (ctx:list('absent') ~= nil) == true",
            "CONTEXT.FIELD_UNDECLARED",
        ),
        (
            "return (ctx:get([=[absent]=]) == 'x') == true",
            "CONTEXT.FIELD_UNDECLARED",
        ),
        (
            "return (ctx:has('other')) == true",
            "CAPABILITY.REQUIRED_MISSING",
        ),
        (
            "return (ctx:get('approved') == 'true') == true",
            "CAPABILITY.REQUIRED_MISSING",
        ),
        (
            "return (ctx:bool('approved')) == true",
            "CAPABILITY.REQUIRED_MISSING",
        ),
        (
            "return (ctx:list('items') ~= nil) == true",
            "CAPABILITY.REQUIRED_MISSING",
        ),
        (
            "return (ctx:get('approved') and true) == true",
            "EXPR.TYPE_MISMATCH",
        ),
        ("return (ctx:list('items')) == true", "EXPR.TYPE_MISMATCH"),
        ("return ctx:bool('approved')", "EXPR.TYPE_MISMATCH"),
        (
            "return (ctx:get('approved') == false) == true",
            "EXPR.TYPE_MISMATCH",
        ),
    ] {
        let c = catalog();
        let err = if expected.starts_with("CAPABILITY") {
            let mut graph = governed();
            graph["expressionBinding"]["requiredExpressionCapabilities"] =
                json!([if source.contains("ctx:has") { GET } else { HAS }]);
            graph["nodes"]["write"]["passExpression"]["source"] = json!(source);
            workflow::validate(&graph, "rust-so")
                .unwrap_err()
                .to_string()
        } else {
            compile_decision(source.as_bytes(), &c)
                .unwrap_err()
                .to_string()
        };
        let code = format!("LOOM.LUA.{expected}");
        assert_eq!(err.matches(&code).count(), 1, "{source} {err}");
    }
}
#[test]
fn lua_compilation_distinguishes_methods_symbols_capabilities_and_line_breaks() {
    use std::collections::BTreeSet;
    for (source, expected, has) in [
        (
            "return (ctx:has('approved') and ctx:bool('approved') and ctx:has('approved')) == true",
            "bool:approved has:approved",
            true,
        ),
        (
            "return (ctx:nonblank('approved') and ctx:text('other') == ctx:text('approved')) == true",
            "nonblank:approved text:approved text:other",
            false,
        ),
        (
            "-- ctx:has('absent')\nreturn (ctx:list('items') ~= nil and ctx:integer('other') > 0) == true",
            "integer:other list:items",
            false,
        ),
        (
            "return (ctx:get([=[approved]=]) == 'false') == true",
            "get:approved",
            false,
        ),
    ] {
        compile_decision(source.as_bytes(), &catalog()).unwrap();
        let reads = static_reads(source)
            .into_iter()
            .map(|(m, p)| format!("{m}:{p}"))
            .collect::<BTreeSet<_>>();
        assert_eq!(reads.into_iter().collect::<Vec<_>>().join(" "), expected);
        let caps = context_capabilities(source);
        assert!(caps.contains(GET));
        assert_eq!(caps.contains(HAS), has);
    }
    for newline in ["\r", "\n", "\r\n", "\n\r"] {
        let source = format!(
            "-- ctx:get('approved'){newline}return (ctx:get('missing') == \"ctx:get('other')\") == true"
        );
        let err = compile_decision(source.as_bytes(), &catalog()).unwrap_err();
        assert!(err.to_string().contains("missing"));
        assert_eq!(
            static_reads(&source),
            [("get".to_string(), "missing".to_string())]
        );
    }
}
#[test]
fn repeated_lua_decisions_always_use_current_context_and_verified_binding() {
    for (read, low, high) in [
        ("ctx:bool('approved')", "false", "true"),
        ("ctx:integer('approved') > 5", "4", "10"),
        ("ctx:nonblank('approved')", " ", "ok"),
        ("ctx:get('approved') == 'true'", "false", "true"),
    ] {
        let source = format!("return ({read}) == true");
        compile_decision(source.as_bytes(), &catalog()).unwrap();
        for (value, expected) in [(low, false), (high, true), (low, false)] {
            assert_eq!(
                eval_bool_with_context(
                    &source,
                    catalog(),
                    &json!({"approved":value}).to_string(),
                    EvalLimits::default()
                )
                .unwrap(),
                expected
            );
        }
        assert!(compile_decision(source.as_bytes(), &ContextCatalog::default()).is_err());
    }
    for field in [
        "language",
        "languageVersion",
        "contractId",
        "contractVersion",
    ] {
        let mut w = governed();
        w["expressionBinding"][field] = json!("other");
        let err = workflow::validate(&w, "rust-so").unwrap_err().to_string();
        assert!(err.contains("UNSUPPORTED_LANGUAGE"), "{field} {err}");
    }
}
#[test]
fn nested_expression_diagnostics_expose_versioned_snake_case_metadata() {
    let mut w = governed();
    w["nodes"]["write"]["passExpression"]["source"] = json!("return (ctx:has('missing')) == true");
    let path = env::temp_dir().join(format!("loom-feedback-{}.json", std::process::id()));
    fs::write(&path, w.to_string()).unwrap();
    let reason = workflow::validate(&w, "rust-so").unwrap_err().to_string();
    let output = feedback::compile(&path, "skill", &reason);
    fs::remove_file(path).unwrap();
    for k in "schema_version product runtime status workflow_path workflow_hash candidate_path candidate_hash runtime_identity runtime_version counts diagnostics phases truncated".split_whitespace(){
        assert!(output.get(k).is_some(),"{k}");
    }
    let info = &output["diagnostics"][0]["expression_feedback"];
    assert_eq!(info["transition_id"], "write", "{reason} {info}");
    assert_eq!(info["referenced_symbols"], json!(["ctx:has('missing')"]));
    for key in "status language language_version contract_id contract_version workflow_id gate_id transition_id field source_span diagnostic_code diagnostic_category severity message suggested_fix referenced_symbols compiler_identity kind entry_point result_type capabilities warnings diagnostics truncated diagnostic_count".split_whitespace(){
        assert!(info.get(key).is_some(),"{key}");
    }
    for key in ["start_line", "start_column", "end_line", "end_column"] {
        assert!(info["source_span"][key].is_number());
    }
    for key in "code category severity message source_span suggested_fix".split_whitespace() {
        assert!(info["diagnostics"][0].get(key).is_some());
    }
    assert!(
        info.get("languageVersion").is_none()
            && info.get("diagnosticCode").is_none()
            && info["source_span"].get("startLine").is_none()
    );
}

#[test]
fn binding_and_validation_clones_are_independent_and_keep_strategy_wire_names() {
    for strategy in [
        "firstPass",
        "whenAllPass",
        "whenAnyPass",
        "whenAnyResponse",
        "whenExpression",
        "firstSuccess",
        "firstResponse",
        "all",
    ] {
        let mut w = governed();
        w["expressionBinding"]["requiredExpressionCapabilities"] = json!([GET, HAS]);
        w["validation"]["gates"]["complete"]["passExpression"] =
            json!({"source":"return (true) == true"});
        w["nodes"]["s"]["groups"][0]["strategy"] = json!(strategy);
        let mut clone: V = serde_json::from_str(&w.to_string()).unwrap();
        assert_eq!(clone["nodes"]["s"]["groups"][0]["strategy"], strategy);
        assert_eq!(clone, w);
        clone["validation"]["gates"]["complete"]["passExpression"]["source"] = json!("edited");
        clone["expressionBinding"]["requiredExpressionCapabilities"][0] = V::Null;
        clone["nodes"]["s"]["workflowPhase"] = V::Null;
        clone["ownerSkillSlug"] = json!("other");
        assert_eq!(w["ownerSkillSlug"], "sample-skill");
        assert_eq!(w["nodes"]["s"]["workflowPhase"], "Intake");
        assert_eq!(
            w["expressionBinding"]["requiredExpressionCapabilities"][0],
            GET
        );
        assert_eq!(
            w["validation"]["gates"]["complete"]["passExpression"]["source"],
            "return (true) == true"
        );
        if ["firstSuccess", "firstResponse", "all"].contains(&strategy) {
            assert!(workflow::validate(&w, "rust-so").is_err());
        }
    }
}

#[test]
fn lua_authoring_rejects_host_apis_and_nondeterministic_globals() {
    for name in [
        "io",
        "os",
        "debug",
        "load",
        "dofile",
        "loadfile",
        "require",
        "package",
        "collectgarbage",
        "coroutine",
        "_G",
        "getmetatable",
        "setmetatable",
    ] {
        let source = format!("return {name}()");
        assert!(
            eval_authoring_json(&source, "{}", EvalLimits::default()).is_err(),
            "{name}"
        );
    }
    for api in ["math.random", "math.randomseed", "string.dump"] {
        let source = format!("return {api}()");
        assert!(
            eval_authoring_json(&source, "{}", EvalLimits::default()).is_err(),
            "{api}"
        );
    }
}

#[test]
fn legacy_empty_lists_and_explicit_capability_subsets_remain_distinct() {
    for (access, key, other) in [
        ("get", GET, HAS),
        ("bool", GET, HAS),
        ("has", HAS, GET),
        ("integer", GET, HAS),
    ] {
        let source = format!("ctx:{access}('x')");
        for accepted in [
            json!({}),
            json!({"requiredExpressionCapabilities":[]}),
            json!({"requiredExpressionCapabilities":[key]}),
        ] {
            governance::capabilities(&accepted, &source, "probe").unwrap();
        }
        for rejected in [json!([other]), json!([key, false]), json!("bad"), V::Null] {
            assert!(
                governance::capabilities(
                    &json!({"requiredExpressionCapabilities":rejected}),
                    &source,
                    "probe"
                )
                .is_err()
            );
        }
    }
}
