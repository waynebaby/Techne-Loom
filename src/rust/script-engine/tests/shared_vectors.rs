use serde_json::Value;
use std::path::Path;

use techne_loom_script_engine::{
    ContextCatalog, EvalLimits, eval_bool_with_context, eval_json_with_context,
};

#[test]
fn shared_d01_d03_vectors_match_lua_engine_contract() {
    for id in ["D01", "D02", "D03"] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../plans/rust-runtime/cases")
            .join(id)
            .join("vectors.json");
        let document: Value =
            serde_json::from_slice(&std::fs::read(&path).expect("read shared vector"))
                .expect("parse shared vector");
        assert_eq!(document["id"], id, "{}", path.display());
        for case in document["cases"].as_array().expect("cases array") {
            let name = case["name"].as_str().expect("case name");
            let catalog = ContextCatalog::from_json(&case["fields"].to_string())
                .unwrap_or_else(|error| panic!("{id}/{name}: invalid vector catalog: {error}"));
            let context = case["context"].to_string();
            for check in case["checks"].as_array().expect("checks array") {
                let source = check["source"].as_str().expect("source");
                let expected = &check["expected"];
                let result = match expected["kind"].as_str().expect("expected kind") {
                    "boolean" => eval_bool_with_context(
                        source,
                        catalog.clone(),
                        &context,
                        EvalLimits::default(),
                    )
                    .map(Value::Bool),
                    "json" => eval_json_with_context(
                        source,
                        catalog.clone(),
                        &context,
                        EvalLimits::default(),
                    )
                    .map(|json| serde_json::from_str(&json).expect("engine emitted JSON")),
                    "error" => {
                        let result = if check["operation"].as_str() == Some("json") {
                            eval_json_with_context(
                                source,
                                catalog.clone(),
                                &context,
                                EvalLimits::default(),
                            )
                            .map(|json| serde_json::from_str(&json).expect("engine emitted JSON"))
                        } else {
                            eval_bool_with_context(
                                source,
                                catalog.clone(),
                                &context,
                                EvalLimits::default(),
                            )
                            .map(Value::Bool)
                        };
                        match result {
                            Ok(value) => panic!(
                                "{id}/{name}: expected error containing {:?}, got {value}",
                                expected["contains"]
                            ),
                            Err(error) => {
                                let message = error.to_string();
                                assert!(
                                    message.contains(
                                        expected["contains"].as_str().expect("error substring")
                                    ),
                                    "{id}/{name}: unexpected error: {message}"
                                );
                                continue;
                            }
                        }
                    }
                    other => panic!("{id}/{name}: unsupported vector expectation {other}"),
                };
                let actual =
                    result.unwrap_or_else(|error| panic!("{id}/{name}: unexpected error: {error}"));
                let expected_value = if expected["kind"] == "json" {
                    serde_json::from_str(
                        expected["value"].as_str().expect("JSON expectation string"),
                    )
                    .expect("parse expected JSON")
                } else {
                    expected["value"].clone()
                };
                assert_eq!(actual, expected_value, "{id}/{name}: {source}");
            }
        }
    }
}
