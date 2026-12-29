//! Versioned, host-consumable rules for projecting a workflow wait boundary.
//!
//! The catalog is intentionally declarative: Rust owns the rule names and
//! semantics, while independent .NET builds can consume this exact policy.

use serde_json::{Value, json};

const MEMORY_KEY_PARTS: [&str; 3] = ["memory", "summary", "note"];

/// Export the stable v1 handoff policy consumed by the .NET host.
pub fn catalog_v1() -> Value {
    json!({
        "version": 1,
        "projection": {
            "requiredInputs": "/command/parameters/requiredInputs",
            "resumeOutputKey": "/command/parameters/resumeOutputKey",
            "outputPath": "/outputPath",
            "projectionMode": "/command/parameters/projectionMode"
        },
        "memoryForNextStep": {
            "contextKeyContainsAny": MEMORY_KEY_PARTS,
            "comparison": "ordinalIgnoreCase"
        }
    })
}

/// Required inputs are strings declared by the command parameters.
pub fn required_inputs(transition: &Value) -> Vec<String> {
    projection_value(transition, "requiredInputs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|key| !key.trim().is_empty())
        .map(str::to_owned)
        .collect()
}

/// Resolve one catalogued projection value from a serialized transition.
pub fn projection_value<'a>(transition: &'a Value, rule: &str) -> Option<&'a Value> {
    static RULES: std::sync::LazyLock<Value> = std::sync::LazyLock::new(catalog_v1);
    let path = RULES["projection"].get(rule)?.as_str()?;
    transition.pointer(path)
}

/// Select the compact context view used to brief the next step.
pub fn memory_for_next_step(context: &Value) -> Value {
    let mut selected = serde_json::Map::new();
    if let Some(fields) = context.as_object() {
        for (key, value) in fields {
            let lower = key.to_lowercase();
            if MEMORY_KEY_PARTS.iter().any(|part| lower.contains(part)) {
                selected.insert(key.clone(), value.clone());
            }
        }
    }
    Value::Object(selected)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_names_the_projection_and_filtering_contract() {
        let catalog = catalog_v1();
        assert_eq!(catalog["version"], 1);
        assert_eq!(
            catalog["projection"]["resumeOutputKey"],
            "/command/parameters/resumeOutputKey"
        );
        assert_eq!(catalog["projection"]["outputPath"], "/outputPath");
        assert_eq!(
            catalog["memoryForNextStep"]["comparison"],
            "ordinalIgnoreCase"
        );
    }

    #[test]
    fn required_inputs_and_memory_filter_match_wait_projection_rules() {
        let transition =
            json!({"command":{"parameters":{"requiredInputs":["request", 7, "approval"]}}});
        assert_eq!(required_inputs(&transition), ["request", "approval"]);
        let context = json!({"Memory_Note":"keep", "SUMMARY":"brief", "noteCount":2, "other":true});
        assert_eq!(
            memory_for_next_step(&context),
            json!({"Memory_Note":"keep", "SUMMARY":"brief", "noteCount":2})
        );
        assert_eq!(memory_for_next_step(&json!(null)), json!({}));
    }
}
