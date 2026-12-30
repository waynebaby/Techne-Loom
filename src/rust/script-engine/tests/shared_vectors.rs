use serde_json::Value;
use std::path::Path;

use techne_loom_script_engine::{
    ContextCatalog, EvalLimits, eval_bool_with_context, eval_json_with_context,
};

#[test]
fn shared_d01_d03_vectors_match_lua_engine_contract() {
    let vector_ids = ["D01", "D02", "D03"];
    let mut emitted_checks = Vec::new();
    let mut vector_snapshots = serde_json::Map::new();
    for id in vector_ids {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../plans/rust-runtime/cases")
            .join(id)
            .join("vectors.json");
        let vector_bytes = std::fs::read(&path).expect("read shared vector");
        vector_snapshots.insert(
            id.to_owned(),
            Value::String(
                String::from_utf8(vector_bytes.clone()).expect("shared vectors are UTF-8"),
            ),
        );
        let document: Value = serde_json::from_slice(&vector_bytes).expect("parse shared vector");
        assert_eq!(document["id"], id, "{}", path.display());
        for case in document["cases"].as_array().expect("cases array") {
            let name = case["name"].as_str().expect("case name");
            let catalog = ContextCatalog::from_json(&case["fields"].to_string())
                .unwrap_or_else(|error| panic!("{id}/{name}: invalid vector catalog: {error}"));
            let context = case["context"].to_string();
            for (check_index, check) in case["checks"]
                .as_array()
                .expect("checks array")
                .iter()
                .enumerate()
            {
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
                                let marker =
                                    expected["contains"].as_str().expect("error substring");
                                assert!(
                                    message.contains(marker),
                                    "{id}/{name}: unexpected error: {message}"
                                );
                                let diagnostic_code =
                                    marker.split(':').next().expect("diagnostic code");
                                emitted_checks.push(serde_json::json!({
                                    "case_id": id,
                                    "case_name": name,
                                    "check_index": check_index,
                                    "kind": "error",
                                    "diagnostic_code": diagnostic_code,
                                }));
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
                emitted_checks.push(serde_json::json!({
                    "case_id": id,
                    "case_name": name,
                    "check_index": check_index,
                    "kind": expected["kind"],
                    "value": actual,
                }));
            }
        }
    }
    if let Some(output_path) = std::env::var_os("LOOM_VECTOR_RESULTS") {
        let output_path = std::path::PathBuf::from(output_path);
        if output_path.exists() {
            panic!(
                "refusing to overwrite vector results {}",
                output_path.display()
            );
        }
        if let Some(parent) = output_path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            std::fs::create_dir_all(parent).expect("create vector result directory");
        }
        let output = serde_json::json!({
            "schema_version": "loom.lua-vector-results.v1",
            "runtime": "rust",
            "vector_ids": vector_ids,
            "vector_snapshots": vector_snapshots,
            "checks": emitted_checks,
        });
        std::fs::write(
            &output_path,
            format!(
                "{}\n",
                serde_json::to_string_pretty(&output).expect("serialize vector results")
            ),
        )
        .unwrap_or_else(|error| panic!("write vector results {}: {error}", output_path.display()));
    }
}
