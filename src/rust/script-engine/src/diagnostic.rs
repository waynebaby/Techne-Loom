//! Stable CLI diagnostic codes and their default expected/actual values.

use serde_json::{Value, json};

const DIAGNOSTICS: &[(&str, Option<&str>, Option<&str>)] = &[
    ("MISSING_REQUIRED_INPUT", Some("present"), Some("missing")),
    ("RUNTIME_OWNED_FIELD", Some("runtime"), Some("external")),
    ("FILE_NOT_FOUND", Some("existing file"), Some("missing")),
    ("FILE_PATH_REQUIRED", Some("path"), Some("missing")),
    ("INVALID_FILE_PATH", Some("valid path"), Some("invalid")),
    ("EXPECTED_FILE", Some("file"), Some("directory")),
    ("FILE_UNREADABLE", Some("readable file"), Some("unreadable")),
    (
        "FILE_IDENTITY_CHECK_FAILED",
        Some("distinct files"),
        Some("unverified"),
    ),
    (
        "INLINE_CONTENT_NOT_SUPPORTED",
        Some("file path"),
        Some("inline content"),
    ),
    ("SAME_FILE_PATH", Some("distinct files"), Some("same file")),
    ("CONTEXT_TYPE_MISMATCH", None, None),
    ("COMPILE_FAILED", None, None),
    ("COMMAND_FAILED", None, None),
];

/// Returns the v1 diagnostic catalog in stable code order.
pub fn catalog_v1() -> Value {
    let mut catalog = serde_json::Map::new();
    for (code, expected, actual) in DIAGNOSTICS {
        catalog.insert(
            code.to_string(),
            json!({"expected": expected, "actual": actual}),
        );
    }
    Value::Object(catalog)
}

/// Default expected and actual values for a stable diagnostic code.
pub fn defaults(code: &str) -> (Option<&'static str>, Option<&'static str>) {
    DIAGNOSTICS
        .iter()
        .find(|(candidate, _, _)| *candidate == code)
        .map_or((None, None), |(_, expected, actual)| (*expected, *actual))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_has_stable_defaults_and_generic_entries() {
        let catalog = catalog_v1();
        let codes = catalog
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect::<Vec<_>>();
        let expected = [
            "COMMAND_FAILED",
            "COMPILE_FAILED",
            "CONTEXT_TYPE_MISMATCH",
            "EXPECTED_FILE",
            "FILE_IDENTITY_CHECK_FAILED",
            "FILE_NOT_FOUND",
            "FILE_PATH_REQUIRED",
            "FILE_UNREADABLE",
            "INLINE_CONTENT_NOT_SUPPORTED",
            "INVALID_FILE_PATH",
            "MISSING_REQUIRED_INPUT",
            "RUNTIME_OWNED_FIELD",
            "SAME_FILE_PATH",
        ]
        .map(str::to_owned);
        assert_eq!(codes, expected);
        assert_eq!(catalog["MISSING_REQUIRED_INPUT"]["expected"], "present");
        assert_eq!(catalog["FILE_NOT_FOUND"]["actual"], "missing");
        assert!(catalog["CONTEXT_TYPE_MISMATCH"]["expected"].is_null());
        assert_eq!(defaults("UNKNOWN"), (None, None));
    }
}
