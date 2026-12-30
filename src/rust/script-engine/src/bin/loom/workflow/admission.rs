use super::*;

// Versioned context deltas require declared roots. Older contracts accepted
// opaque host metadata. Neither form can forge reserved runtime output.
pub(in super::super) fn validate_delta(
    w: &V,
    c: &ContextCatalog,
    delta: &serde_json::Map<String, V>,
    workflow_file: &Path,
) -> Result<()> {
    if w["contractBinding"].is_null() {
        return Ok(());
    }
    let reserved = list(&w["validation"], "reservedRuntimeOwnedFields")?;
    for (key, value) in delta {
        // Locked SO templates may echo the runtime file as reserved metadata
        // outside the Lua field catalog. Never accept another file's identity.
        if key == "workflow_file"
            && w["runtimeBinding"] == "rust-so"
            && reserved.iter().any(|v| v == key)
        {
            if value != &json!(std::path::absolute(workflow_file)?) {
                return Err("workflow_file must match the absolute --workflow-file path".into());
            }
            continue;
        }
        if reserved.iter().filter_map(V::as_str).any(|path| {
            path == key
                || path.strip_prefix(key).is_some_and(|s| s.starts_with('.'))
                || key.strip_prefix(path).is_some_and(|s| s.starts_with('.'))
        }) {
            return Err(
                format!("context delta cannot write reserved runtime field '{key}'").into(),
            );
        }
        if !c.declares_path_or_container(key) {
            if c.is_unversioned() && !key.contains('.') && !key.trim().is_empty() {
                continue;
            }
            return Err(format!("undeclared context field '{key}'").into());
        }
        if let Some(owner) = c.runtime_output(key) {
            return Err(format!(
                "context delta cannot write runtime-owned context field '{owner}'"
            )
            .into());
        }
    }
    let context = &w["context"];
    c.validate_data(context)?;
    Ok(())
}

pub(super) fn filter_payload(c: &ContextCatalog, tr: &V, payload: &mut V) -> Vec<String> {
    let mut warnings = vec![];
    let params = &tr["command"]["parameters"];
    let allowed = |key: &str, path: &str| key == path || path.split('.').next() == Some(key);
    if let Some(fields) = payload.as_object_mut() {
        fields.retain(|key, _| {
            let keep = c.declares_path_or_container(key)
                || (params["resumeOutputKey"].is_null()
                    && tr["outputPath"].as_str().is_some_and(|output| {
                        c.declares_path_or_container(&format!("{output}.{key}"))
                    }))
                || params["resumeOutputKey"]
                    .as_str()
                    .is_some_and(|path| allowed(key, path))
                || params["requiredInputs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(V::as_str)
                    .any(|path| allowed(key, path));
            if !keep {
                warnings.push(format!("Filtered undeclared resume payload field '{key}'."));
            }
            keep
        });
    }
    warnings
}

pub(super) fn payload_matches(params: &V, payload: &V) -> Result<()> {
    let Some(pairs) = params.get("mustMatchPayloadInputs") else {
        return Ok(());
    };
    for (left, right) in pairs.as_object().ok_or("invalid mustMatchPayloadInputs")? {
        let right = right
            .as_str()
            .ok_or("invalid mustMatchPayloadInputs path")?;
        if [left.as_str(), right]
            .iter()
            .any(|path| path.split('.').any(|s| s.trim().is_empty()))
        {
            return Err("empty mustMatchPayloadInputs path".into());
        }
        let a = lookup(payload, left);
        let b = lookup(payload, right);
        let operation = left == "operation_id" || right == "mcp_startup_evidence.operation_id";
        if a.is_none()
            || b.is_none()
            || operation
                && [a, b]
                    .iter()
                    .any(|v| !v.and_then(V::as_str).is_some_and(journal::valid_operation))
        {
            let expected = if operation {
                "valid operation IDs"
            } else {
                "non-null payload values"
            };
            return Err(cli::problem(
                "MISSING_REQUIRED_INPUT",
                if a.is_none() { left } else { right },
                format!("Resume requires {expected} '{left}' and '{right}'."),
            ));
        }
        if a != b {
            return Err(cli::problem(
                "CONTEXT_INPUT_MISMATCH",
                left,
                format!("Resume must keep '{left}' aligned with '{right}'."),
            ));
        }
    }
    Ok(())
}

// A declared child can be agent-owned even when an adjacent field or its
// containing map is runtime-owned. Check actual writes, including dotted paths.
pub(super) fn check_payload(
    c: &ContextCatalog,
    path: &str,
    value: &V,
    wait: bool,
    declared: &HashSet<&str>,
) -> Result<()> {
    if wait
        && declared.iter().any(|out| {
            path == *out
                || path
                    .strip_prefix(*out)
                    .is_some_and(|tail| tail.starts_with('.'))
        })
    {
        return Ok(());
    }
    if let Some(owner) = c.runtime_output(path) {
        if let Some(children) = value.as_object().filter(|obj| !obj.is_empty())
            && (owner != path
                || children
                    .keys()
                    .any(|child| c.declares_path_or_container(&format!("{path}.{child}"))))
        {
            for (child, v) in children {
                let nested = format!("{path}.{child}");
                check_payload(c, &nested, v, wait, declared)?;
            }
            return Ok(());
        }
        return Err(cli::problem(
            "RUNTIME_OWNED_FIELD",
            owner,
            format!("Resume payload cannot write runtime-owned context field '{owner}'."),
        ));
    }
    Ok(())
}

// Legacy Plan waits can return a structured plan with no outputPath. Merge only
// declared input leaves. Replacing the plan object would erase runtime evidence.
pub(super) fn merge_plan(context: &mut V, c: &ContextCatalog, path: &str, value: &V) -> Result<()> {
    if let Some(children) = value.as_object().filter(|o| !o.is_empty()) {
        for (key, child) in children {
            if key.contains('.') {
                return Err("ambiguous nested Plan result path".into());
            }
            merge_plan(context, c, &format!("{path}.{key}"), child)?;
        }
        return Ok(());
    }
    if !matches!(c.owner(path), Some("agent" | "caller")) || c.runtime_output(path).is_some() {
        return Err(format!("Plan result must name a declared writable input '{path}'").into());
    }
    set_output(context, path, value.clone())
}
