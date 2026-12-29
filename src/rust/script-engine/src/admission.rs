use serde_json::{Value, json};

#[derive(Clone, Copy)]
pub(crate) struct OwnerPolicy {
    pub name: &'static str,
    pub context_delta: bool,
    pub resume_payload: bool,
    pub wait_resume_output: bool,
}

const OWNERS: [OwnerPolicy; 4] = [
    OwnerPolicy {
        name: "caller",
        context_delta: true,
        resume_payload: true,
        wait_resume_output: true,
    },
    OwnerPolicy {
        name: "user",
        context_delta: true,
        resume_payload: true,
        wait_resume_output: true,
    },
    OwnerPolicy {
        name: "agent",
        context_delta: true,
        resume_payload: true,
        wait_resume_output: true,
    },
    OwnerPolicy {
        name: "runtime",
        context_delta: false,
        resume_payload: false,
        wait_resume_output: true,
    },
];

pub(crate) fn owner_policy(name: &str) -> Option<&'static OwnerPolicy> {
    OWNERS.iter().find(|policy| policy.name == name)
}

/// Shared, versioned context type and ownership admission decisions.
/// The host remains responsible for schema decoding and values.
pub fn catalog_v1() -> Value {
    let owners: serde_json::Map<String, Value> = OWNERS
        .iter()
        .map(|policy| {
            (
                policy.name.to_owned(),
                json!({
                    "context_delta": policy.context_delta,
                    "resume_payload": policy.resume_payload,
                    "wait_resume_output": policy.wait_resume_output,
                }),
            )
        })
        .collect();
    json!({
        "schema_version": "loom.context-admission.v1",
        "types": {
            "string": {"nullable": true},
            "boolean": {"nullable": true},
            "integer": {"nullable": true, "minimum": -9223372036854775808_i64, "maximum": 9223372036854775807_i64},
            "number": {"nullable": true},
            "object": {"nullable": true},
            "array": {"nullable": true}
        },
        "owners": owners
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_describes_context_types_and_owner_admission() {
        let catalog = catalog_v1();
        assert_eq!(catalog["schema_version"], "loom.context-admission.v1");
        for kind in ["string", "boolean", "integer", "number", "object", "array"] {
            assert!(catalog["types"][kind].is_object(), "missing {kind}");
        }
        assert_eq!(catalog["owners"]["runtime"]["context_delta"], false);
        assert_eq!(catalog["owners"]["runtime"]["resume_payload"], false);
        assert_eq!(catalog["owners"]["runtime"]["wait_resume_output"], true);
        for owner in ["caller", "user", "agent"] {
            assert_eq!(catalog["owners"][owner]["context_delta"], true);
            assert_eq!(catalog["owners"][owner]["resume_payload"], true);
        }
    }
}
