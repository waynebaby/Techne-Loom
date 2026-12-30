use super::*;
use std::collections::{HashMap, HashSet};
use techne_loom_script_engine::decisions::{self, Outcome, meaningful};
mod contracts;
pub(super) mod enhancement;
#[cfg(test)]
mod parity;
mod recovery;
pub(super) use recovery::can_resume;
mod admission;
pub(super) use admission::validate_delta;

fn list<'a>(v: &'a V, key: &str) -> Result<&'a [V]> {
    match v.get(key) {
        None => Ok(&[]),
        Some(V::Array(a)) => Ok(a),
        _ => Err(format!("expected array {key}").into()),
    }
}
fn source(v: &V) -> Result<&str> {
    field(v, "source")
}
fn clock_ms() -> Result<u64> {
    Ok(std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis()
        .try_into()?)
}

fn timeout_target(group: &V) -> Result<&str> {
    if !group["timeoutTargetStateId"].is_null() {
        return field(group, "timeoutTargetStateId");
    }
    field(&group["timeoutTransition"], "targetNodeId")
        .map_err(|_| "missing timeoutTargetStateId or timeoutTransition.targetNodeId".into())
}

fn timeout_ms(group: &V) -> Result<Option<u64>> {
    if group.get("groupTimeout").is_none() {
        return Ok(None);
    }
    timeout_target(group)?;
    let value = field(group, "groupTimeout")?;
    let mut parts = value.split(':');
    let mut total = 0u64;
    for limit in [24, 60, 60] {
        let text = parts.next().ok_or("invalid groupTimeout")?;
        let n = text.parse::<u64>()?;
        if text.len() != 2 || !text.bytes().all(|ch| ch.is_ascii_digit()) || n >= limit {
            return Err("invalid groupTimeout".into());
        }
        total = total * 60 + n;
    }
    if parts.next().is_some() {
        return Err("invalid groupTimeout".into());
    }
    Ok(Some(total * 1000))
}

fn strategy(g: &V) -> Result<&str> {
    if g.get("strategy").is_none() {
        Ok("firstPass")
    } else {
        field(g, "strategy")
    }
}

const CONTEXT_FIELDS_SCHEMA_VERSION: &str = "loom.context-fields.v1";

fn path_overlaps(left: &str, right: &str) -> bool {
    left == right
        || left
            .strip_prefix(right)
            .is_some_and(|tail| tail.starts_with('.'))
        || right
            .strip_prefix(left)
            .is_some_and(|tail| tail.starts_with('.'))
}

fn projection_kind(value: &V) -> Option<&'static str> {
    match value {
        V::Null => Some("null"),
        V::Bool(_) => Some("boolean"),
        V::Number(number) if number.is_i64() || number.is_u64() => Some("integer"),
        V::Number(_) => Some("decimal"),
        V::String(_) => Some("string"),
        V::Array(_) => Some("array"),
        V::Object(_) => Some("object"),
    }
}

fn validate_output_bindings(w: &V, catalog: &ContextCatalog, doc: Option<&V>) -> Result<()> {
    let fields: HashMap<&str, &V> = doc
        .and_then(|d| d.pointer("/context_fields/fields"))
        .and_then(V::as_array)
        .into_iter()
        .flatten()
        .filter_map(|field| Some((field.get("path")?.as_str()?, field)))
        .collect();

    let nodes = w["nodes"].as_object().ok_or("missing nodes")?;
    for (id, tr) in nodes {
        if tr["$kind"] != "command" {
            continue;
        }
        let params = &tr["command"]["parameters"];
        let restricted = matches!(
            tr["stepKind"].as_str(),
            Some("modelThink" | "plan" | "mcpCall" | "subagentCall" | "askUser")
        );
        if let Some(path) = tr["outputPath"].as_str() {
            if restricted && let Some(owner) = catalog.runtime_output(path) {
                return Err(format!("LOOM.CONTEXT.PROJECTION.RUNTIME_OWNED: transition:{id}/outputPath cannot write runtime-owned context field '{owner}' outside WaitResume.").into());
            }
            if doc.is_some() && !catalog.declares(path) {
                return Err(format!("LOOM.CONTEXT.PROJECTION.TARGET_UNDECLARED: transition:{id}/outputPath '{path}' is not declared in context_fields. Declare the destination context path.").into());
            }
        }
        let Some(bindings) = params.get("outputBindings").filter(|v| !v.is_null()) else {
            continue;
        };
        let bindings = bindings.as_object().ok_or_else(|| {
            format!("LOOM.CONTEXT.PROJECTION.INVALID_BINDINGS: transition:{id}/outputBindings must be an object")
        })?;
        let output_path = tr.get("outputPath").and_then(V::as_str);
        let required: HashSet<&str> = params
            .get("requiredInputs")
            .and_then(V::as_array)
            .into_iter()
            .flatten()
            .filter_map(V::as_str)
            .collect();
        let destinations: Vec<&str> = bindings.keys().map(String::as_str).collect();
        for (target, source) in bindings {
            let context_passthrough = source
                .as_str()
                .and_then(|value| value.strip_prefix("$context:"))
                == Some(target.as_str());
            if restricted
                && !context_passthrough
                && let Some(owner) = catalog.runtime_output(target)
            {
                return Err(format!("LOOM.CONTEXT.PROJECTION.RUNTIME_OWNED: transition:{id}/outputBindings/{target} cannot write runtime-owned context field '{owner}' outside WaitResume.").into());
            }
            if !catalog.declares(target) {
                return Err(format!("LOOM.CONTEXT.PROJECTION.TARGET_UNDECLARED: transition:{id}/outputBindings/{target} is not declared in context_fields." ).into());
            }
            let (kind, nullable, item_type) =
                fields
                    .get(target.as_str())
                    .map_or((None, None, None), |field| {
                        (
                            field
                                .get("type")
                                .or_else(|| field.get("kind"))
                                .and_then(V::as_str),
                            field.get("nullable").and_then(V::as_bool),
                            field.get("itemType").and_then(V::as_str),
                        )
                    });
            let compatible = |source_path: &str| -> Result<()> {
                if !catalog.declares(source_path) {
                    return Err(format!("LOOM.CONTEXT.PROJECTION.SOURCE_UNDECLARED: transition:{id}/outputBindings/{target} references undeclared context field '{source_path}'.").into());
                }
                let source_field = fields.get(source_path).copied();
                if let (Some(target_kind), Some(source_field)) = (kind, source_field) {
                    let source_kind = source_field
                        .get("type")
                        .or_else(|| source_field.get("kind"))
                        .and_then(V::as_str);
                    if source_kind.is_some_and(|source_kind| source_kind != target_kind) {
                        return Err(format!("LOOM.CONTEXT.PROJECTION.TYPE_MISMATCH: transition:{id}/outputBindings/{target} expects {target_kind}, source '{source_path}' is {}.", source_kind.unwrap()).into());
                    }
                    if source_field.get("nullable").and_then(V::as_bool) == Some(true)
                        && nullable == Some(false)
                    {
                        return Err(format!("LOOM.CONTEXT.PROJECTION.NULLABILITY: transition:{id}/outputBindings/{target} may receive null from '{source_path}'.").into());
                    }
                    if target_kind == "array"
                        && item_type != source_field.get("itemType").and_then(V::as_str)
                    {
                        return Err(format!("LOOM.CONTEXT.PROJECTION.ITEM_TYPE: transition:{id}/outputBindings/{target} has an incompatible array itemType.").into());
                    }
                }
                Ok(())
            };
            match source.as_str() {
                Some("$result") => {
                    if let Some(output_path) = output_path {
                        compatible(output_path)?;
                    }
                }
                Some(text) if text.starts_with("$payload:") => {
                    if !matches!(tr["stepKind"].as_str(), Some("modelThink" | "plan" | "mcpCall" | "subagentCall" | "askUser" | "waitResume")) {
                        return Err(format!("LOOM.CONTEXT.PROJECTION.PAYLOAD_SOURCE: transition:{id} cannot bind payload from this step kind.").into());
                    }
                    let path = &text[9..];
                    if path.is_empty() || !required.contains(path) {
                        return Err(format!("LOOM.CONTEXT.PROJECTION.REQUIRED_INPUT: transition:{id}/outputBindings/{target} requires exact path '{path}' in requiredInputs.").into());
                    }
                    compatible(path)?;
                }
                Some(text) if text.starts_with("$context:") => {
                    let path = &text[9..];
                    compatible(path)?;
                    if path != target && destinations.iter().any(|other| *other != target && path_overlaps(path, other)) {
                        return Err(format!("LOOM.CONTEXT.PROJECTION.SIBLING_SOURCE: transition:{id}/outputBindings/{target} reads sibling destination '{path}'.").into());
                    }
                }
                Some(text) if text.starts_with('$') => return Err(format!("LOOM.CONTEXT.PROJECTION.UNKNOWN_MARKER: transition:{id}/outputBindings/{target} uses unsupported marker '{text}'.").into()),
                _ => {
                    if let (Some(expected), Some(actual)) = (kind, projection_kind(source)) {
                        if actual == "null" {
                            if nullable == Some(false) {
                                return Err(format!("LOOM.CONTEXT.PROJECTION.NULLABILITY: transition:{id}/outputBindings/{target} is non-nullable.").into());
                            }
                        } else if expected != actual {
                            return Err(format!("LOOM.CONTEXT.PROJECTION.TYPE_MISMATCH: transition:{id}/outputBindings/{target} expects {expected}, literal is {actual}.").into());
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

pub(super) fn load_context_catalog(doc: &V, path: &Path) -> Result<ContextCatalog> {
    contracts::bounded(&doc["context_fields"], 512, 256, 0)?;
    if serde_json::to_vec(&doc["context_fields"])?.len() > 256 * 1024 {
        return Err("Context field catalog exceeds max bytes 262144".into());
    }
    let fields_json = doc["context_fields"]["fields"].to_string();
    let Some(version) = doc.pointer("/context_fields/schemaVersion") else {
        return Ok(ContextCatalog::from_unversioned_fields(&fields_json)?);
    };
    let catalog = ContextCatalog::from_json(&fields_json)?;
    let version = version
        .as_str()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| "context_fields.schemaVersion must be a non-empty string".to_owned())?;
    if version != CONTEXT_FIELDS_SCHEMA_VERSION {
        return Err(format!(
            "context_fields.schemaVersion '{version}' is unsupported; expected '{CONTEXT_FIELDS_SCHEMA_VERSION}'."
        )
        .into());
    }
    let fields = doc
        .pointer("/context_fields/fields")
        .and_then(V::as_array)
        .ok_or("context_fields.fields must be an array")?;
    for field in fields {
        let field_path = field
            .get("path")
            .and_then(V::as_str)
            .ok_or("context_fields.fields[].path must be a non-empty string")?;
        if field["type"] == "array"
            && catalog
                .field_spec(field_path)
                .is_none_or(|spec| spec.item_kind.is_none())
        {
            return Err(format!(
                "Context field catalog '{field_path}' requires a valid array itemType."
            )
            .into());
        }
        if field
            .get("description")
            .and_then(V::as_str)
            .is_none_or(|description| description.trim().is_empty())
        {
            return Err(format!(
                "Context field catalog '{}' is invalid: context_fields.fields[{field_path}].description must be a non-empty string.",
                path.display()
            )
            .into());
        }
    }
    Ok(catalog)
}

pub(super) fn validate_file(w: &V, path: &Path) -> Result<()> {
    let owner = w["ownerSkillSlug"].as_str().unwrap_or_default();
    super::governance::check_directory(owner, path)?;
    if owner.trim().is_empty() {
        if w["templateKind"] == "so-governed-target-skill"
            || matches!(
                w["workflowKind"].as_str(),
                Some("so_self_bootstrap" | "target_skill_enhancement" | "target_skill_business")
            )
        {
            return Err(
                "Skill-owned workflow templates and instances must declare ownerSkillSlug.".into(),
            );
        }
        return Ok(());
    }
    if owner.split('-').any(|part| {
        part.is_empty()
            || !part
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    }) {
        return Err(format!(
            "ownerSkillSlug '{owner}' must be a lowercase kebab-case skill directory slug."
        )
        .into());
    }
    let name = path
        .file_name()
        .and_then(|v| v.to_str())
        .unwrap_or_default();
    let prefix = format!("{owner}--");
    if !name.starts_with(&prefix) {
        return Err(format!(
            "Workflow file '{name}' must begin with '{prefix}' to match ownerSkillSlug."
        )
        .into());
    }
    if !name.ends_with(".json") {
        return Err(format!("Workflow file '{name}' must use the '.json' extension.").into());
    }
    if name.len() <= prefix.len() + 5 {
        return Err(format!(
            "Workflow file '{name}' must include a non-empty purpose before the '.json' extension."
        )
        .into());
    }
    Ok(())
}
// Validation and compile feedback must identify the same conflicting paths.
// A binding of the primary path itself counts as one output per branch.
pub(super) fn overlapping_outputs(w: &V) -> Option<[&str; 6]> {
    let nodes = w.get("nodes")?.as_object()?;
    for (state, node) in nodes {
        let Some(groups) = node.get("groups").and_then(V::as_array) else {
            continue;
        };
        for group in groups {
            if strategy(group).ok()? == "firstPass" {
                continue;
            }
            let mut seen: Vec<(&str, &str)> = Vec::new();
            for tid in group.get("transitionIds")?.as_array()? {
                let id = tid.as_str()?;
                let tr = nodes.get(id)?;
                let primary = tr.get("outputPath")?.as_str()?;
                let aliases = tr["command"]["parameters"]["outputBindings"]
                    .as_object()
                    .into_iter()
                    .flat_map(|map| map.keys().map(String::as_str))
                    .filter(|path| *path != primary);
                for path in std::iter::once(primary).chain(aliases) {
                    // Any-response publishes only the winner, so separate
                    // branches can intentionally share the same destination.
                    if let Some(&(previous_id, previous)) = seen.iter().find(|(other, p)| {
                        (*other == id || group["strategy"] != "whenAnyResponse")
                            && path_overlaps(path, p)
                    }) {
                        return Some([
                            state,
                            group.get("id")?.as_str()?,
                            previous_id,
                            id,
                            previous,
                            path,
                        ]);
                    }
                    seen.push((id, path));
                }
            }
        }
    }
    None
}

pub(super) fn contract_path(w: &V) -> Result<std::path::PathBuf> {
    let b = &w["contractBinding"];
    if b["format"]
        .as_str()
        .is_some_and(|v| !v.eq_ignore_ascii_case("json"))
    {
        return Err("only JSON contracts are supported".into());
    }
    contracts::owner_path(w)
}

fn local_step(tr: &V) -> bool {
    tr["$kind"] == "command"
        && matches!(
            tr["command"]["kind"].as_str(),
            Some("nativeCode" | "tool" | "commandLine" | "http")
        )
        && matches!(
            tr["stepKind"].as_str(),
            Some(
                "stateUpdate"
                    | "memoryWrite"
                    | "memoryRead"
                    | "toolCall"
                    | "artifactEmit"
                    | "conditionBranch"
            )
        )
        && local::supports(tr)
}

pub fn validate(w: &V, binding: &str) -> Result<ContextCatalog> {
    if binding == "rust-ao" {
        plan::validate(w)?;
    }
    field(w, "instanceId")?;
    if w["runtimeBinding"] != binding || w["runtimeVersion"] != VERSION {
        return Err("incompatible workflow runtime".into());
    }
    let b = &w["expressionBinding"];
    if b["language"] != "lua"
        || b["languageVersion"] != "5.4"
        || b["contractId"] != "loom.expression.lua"
        || b["contractVersion"] != "1"
    {
        return Err("LOOM.EXPR.ROUTER.UNSUPPORTED_LANGUAGE".into());
    }
    let nodes = w["nodes"].as_object().ok_or("missing nodes")?;
    let mut invalid = Vec::new();
    for (id, node) in nodes {
        if node
            .get("maxRetries")
            .is_some_and(|n| n.as_u64().is_none_or(|v| v > i32::MAX as u64))
        {
            invalid.push(format!("{id}: maxRetries must be a non-negative integer"));
        }
        if node.get("succeedExpression").is_some() {
            invalid.push(format!(
                "{id}: migrate legacy succeedExpression to passExpression"
            ));
        }
        for group in list(node, "groups")? {
            if group["strategy"] == "firstResponse" {
                invalid.push(format!("{id}: migrate firstResponse to whenAnyResponse"));
            }
            if let Some(target) = group["noPassTargetStateId"].as_str()
                && nodes.get(target).is_none_or(|n| n["$kind"] != "state")
            {
                invalid.push(format!("{id}: invalid noPassTargetStateId '{target}'"));
            }
        }
    }
    let state = |id: &str| -> Result<()> {
        if nodes.get(id).is_none_or(|n| n["$kind"] != "state") {
            return Err(format!("unknown state {id}").into());
        }
        Ok(())
    };
    for key in ["startNodeId", "currentNodeId", "endNodeId"] {
        state(field(w, key)?)?;
    }
    if !matches!(
        field(w, "status")?,
        "readyToStart"
            | "drafting"
            | "running"
            | "waitingExternal"
            | "succeeded"
            | "failed"
            | "blocked"
    ) || !w["context"].is_object()
    {
        return Err("invalid workflow status or context".into());
    }
    list(w, "history")?;
    let waits = list(w, "activeWaitGroups")?;
    // Older SO sessions can record each active transition as its own
    // group. Preserve this view for run/status without selecting a result.
    if waits.len() > 1 {
        validate_parallel_wait_view(w, waits)?;
    }
    if (w["status"] == "waitingExternal") == waits.is_empty() {
        return Err("inconsistent pending waits".into());
    }
    contracts::validate_refs(w)?;
    let contract_doc = if w.get("contractBinding").is_some() {
        let path = contract_path(w)?;
        Some((
            serde_json::from_reader::<_, V>(fs::File::open(&path)?)?,
            path,
        ))
    } else {
        None
    };
    let catalog = if let Some((doc, path)) = contract_doc.as_ref() {
        load_context_catalog(doc, path)?
    } else {
        ContextCatalog::default()
    };
    let check = |definition: &V, location: String| -> Result<()> {
        let expression =
            source(definition).map_err(|e| format!("LOOM.LUA.EXPR.DEFINITION: {location}: {e}"))?;
        if definition.get("kind").is_some_and(|v| v != "predicate")
            || definition.get("resultType").is_some_and(|v| v != "bool")
            || !definition["entryPoint"].is_null()
            || [
                "language",
                "languageVersion",
                "expressionBinding",
                "runtimeBinding",
            ]
            .iter()
            .any(|k| definition.get(k).is_some())
        {
            return Err(format!("LOOM.LUA.EXPR.DEFINITION: {location}: expected a boolean predicate using the root binding").into());
        }
        super::governance::capabilities(&w["expressionBinding"], expression, &location)?;
        techne_loom_script_engine::compile_predicate(expression.as_bytes(), &catalog).map_err(
            |err| {
                let detail = err.to_string();
                let (code, reason) = detail
                    .split_once(": ")
                    .unwrap_or(("LOOM.LUA.COMPILE.SYNTAX", &detail));
                format!("{code}: {location}: {reason}")
            },
        )?;
        Ok(())
    };
    if !invalid.is_empty() {
        for (id, node) in nodes {
            for group in list(node, "groups")? {
                if group["strategy"] == "whenExpression"
                    && let Err(e) = check(
                        &group["passExpression"],
                        format!("nodes[{id}] group passExpression"),
                    )
                {
                    invalid.push(e.to_string());
                }
            }
        }
        return Err(invalid.join("\n").into());
    }
    if let Some(gates) = w.pointer("/validation/gates") {
        for (id, gate) in gates.as_object().ok_or("invalid validation gates")? {
            if !gate["passExpression"].is_null() {
                check(
                    &gate["passExpression"],
                    format!("validation.gates[{id}].passExpression"),
                )?;
            }
        }
    }
    let mut owned = HashSet::new();
    for (id, n) in nodes {
        if field(n, "id")? != id {
            return Err("node id mismatch".into());
        }
        match field(n, "$kind")? {
            "state" => {
                let mut ids = HashSet::new();
                for g in list(n, "groups")? {
                    if !ids.insert(field(g, "id")?) {
                        return Err("duplicate group".into());
                    }
                    timeout_ms(g)?;
                    let s = strategy(g)?;
                    if !matches!(
                        s,
                        "firstPass"
                            | "whenAnyPass"
                            | "whenAnyResponse"
                            | "whenAllPass"
                            | "whenExpression"
                    ) {
                        return Err("unsupported strategy".into());
                    }
                    if matches!(s, "whenAllPass" | "whenExpression") {
                        state(
                            field(g, "joinTargetStateId")
                                .map_err(|_| format!("{s} requires joinTargetStateId"))?,
                        )?;
                    } else if g.get("joinTargetStateId").is_some() {
                        return Err("non-aggregation strategy rejects joinTargetStateId".into());
                    }
                    if s == "whenExpression" {
                        check(
                            &g["passExpression"],
                            format!(
                                "nodes[{id}].groups[{}].passExpression (group passExpression)",
                                field(g, "id")?
                            ),
                        )?;
                    } else if g.get("passExpression").is_some() {
                        return Err("only whenExpression accepts group passExpression".into());
                    }
                    if matches!(s, "firstPass" | "whenAnyResponse")
                        && g.get("noPassTargetStateId").is_some()
                    {
                        return Err("strategy rejects noPassTargetStateId".into());
                    }
                    if s == "firstPass"
                        && [
                            "errorHandlingTargetStateId",
                            "timeoutTargetStateId",
                            "timeoutTransition",
                            "groupTimeout",
                        ]
                        .iter()
                        .any(|key| g.get(key).is_some())
                    {
                        return Err("firstPass rejects fan-out routes".into());
                    }
                    for key in [
                        "noPassTargetStateId",
                        "errorHandlingTargetStateId",
                        "timeoutTargetStateId",
                    ] {
                        if g.get(key).is_some() {
                            state(field(g, key)?)?;
                        }
                    }
                    if !g["timeoutTransition"].is_null() {
                        let target = field(&g["timeoutTransition"], "targetNodeId")?;
                        state(target)
                            .map_err(|_| format!("invalid timeoutTargetStateId '{target}'"))?;
                    }
                    for t in list(g, "transitionIds")? {
                        let tid = t.as_str().ok_or("invalid transition id")?;
                        let tr = nodes.get(tid).ok_or("missing transition")?;
                        if !owned.insert(tid) || tr["$kind"] == "state" {
                            return Err("invalid transition ownership".into());
                        }
                        if s != "firstPass" {
                            if tr["stepKind"] == "askUser"
                                || tr["$kind"] != "command"
                                || !matches!(
                                    tr["command"]["kind"].as_str(),
                                    Some("tool" | "nativeCode")
                                )
                                || local_step(tr)
                                || !list(tr, "contractRefs")?.is_empty()
                            {
                                return Err(
                                    "fan-out requires external commands without contractRefs"
                                        .into(),
                                );
                            }
                            field(tr, "outputPath")?;
                        }
                    }
                }
            }
            "command" | "expr" => {
                ask::validate_workflow_contract(n)?;
                if n["$kind"] == "command"
                    && !local_step(n)
                    && (!matches!(n["command"]["kind"].as_str(), Some("tool" | "nativeCode"))
                        || !matches!(
                            field(n, "stepKind")?,
                            "askUser"
                                | "waitResume"
                                | "subagentCall"
                                | "modelThink"
                                | "plan"
                                | "mcpCall"
                        ))
                {
                    return Err("unsupported command step".into());
                }
                state(field(n, "targetNodeId")?)?;
                for key in ["guardExpression", "passExpression"] {
                    check(&n[key], format!("nodes[{id}].{key}"))?;
                }
            }
            _ => return Err("unsupported node kind".into()),
        }
    }
    if nodes
        .iter()
        .any(|(id, n)| n["$kind"] != "state" && !owned.contains(id.as_str()))
    {
        return Err("orphan transition".into());
    }
    catalog.validate_data(&w["context"])?;
    if overlapping_outputs(w).is_some() {
        return Err("overlapping outputs".into());
    }
    validate_output_bindings(w, &catalog, contract_doc.as_ref().map(|(doc, _)| doc))?;
    super::governance::validate(w)?;
    Ok(catalog)
}
fn predicate(e: &V, c: &ContextCatalog, w: &V) -> Result<bool> {
    Ok(eval_bool_with_context(
        source(e)?,
        c.clone(),
        &w["context"].to_string(),
        EvalLimits::default(),
    )?)
}
fn record(w: &mut V, mut event: V) -> Result<()> {
    if let Some(id) = event.get("transitionId").cloned() {
        // Retain the native payload and expose the same transition identity as WorkflowHistoryEntry.
        event["nodeId"] = id;
        event["nodeType"] = json!("transition");
        event["timestamp"] = json!(ask::utc_text(ask::now_seconds()));
        event["status"] = if event["passed"] == true {
            json!("succeeded")
        } else {
            json!("failed")
        };
    }
    let next = w
        .get("version")
        .map_or(Some(0), V::as_u64)
        .and_then(|n| n.checked_add(1))
        .ok_or("invalid version")?;
    w["version"] = json!(next);
    if w.get("history").is_none() {
        w["history"] = json!([])
    }
    w["history"]
        .as_array_mut()
        .ok_or("invalid history")?
        .push(event);
    Ok(())
}
fn set_output(context: &mut V, path: &str, value: V) -> Result<()> {
    if path.contains('.') && context.get(path).is_some() {
        context[path] = value;
        return Ok(());
    }
    let mut slot = context;
    for part in path.split('.') {
        if part.trim().is_empty() {
            return Err("empty output segment".into());
        }
        slot = slot
            .as_object_mut()
            .ok_or("output path collision")?
            .entry(part)
            .or_insert_with(|| json!({}));
    }
    *slot = value;
    Ok(())
}

fn projection_source<'a>(root: &'a V, path: &str) -> Result<&'a V> {
    if path.split('.').any(|key| key.trim().is_empty()) {
        return Err("empty projection source segment".into());
    }
    // Presence, including an explicit null, is checked separately from the
    // destination's type and nullability.
    root.get(path)
        .or_else(|| path.split('.').try_fold(root, |v, key| v.get(key)))
        .ok_or_else(|| {
            cli::problem(
                "MISSING_REQUIRED_INPUT",
                path,
                format!("Resume projection source '{path}' is missing."),
            )
        })
}

fn projections<'a>(
    c: &ContextCatalog,
    base: &V,
    tr: &'a V,
    payload: &V,
) -> Result<Vec<(&'a str, V)>> {
    let params = &tr["command"]["parameters"];
    let result = if params.get("resumeOutputKey").is_some() {
        let key = field(params, "resumeOutputKey")?;
        payload
            .get(key)
            .or_else(|| {
                key.split('.')
                    .try_fold(payload, |v, part| v.get(part).filter(|_| !part.is_empty()))
            })
            .ok_or_else(|| {
                cli::problem(
                    "MISSING_REQUIRED_INPUT",
                    key,
                    format!("Resume payload is missing declared resumeOutputKey '{key}'."),
                )
            })?
    } else {
        payload
    };
    let mut writes = Vec::new();
    let output = tr
        .get("outputPath")
        .map(|_| field(tr, "outputPath"))
        .transpose()?;
    if let Some(path) = output {
        writes.push((path, result.clone()));
    }
    let Some(bindings) = params.get("outputBindings").filter(|v| !v.is_null()) else {
        return Ok(writes);
    };
    // All bindings read the same post-outputPath snapshot. Neither map order
    // nor an earlier sibling in a fan-out may affect what a binding sees.
    let bindings = bindings.as_object().ok_or("invalid outputBindings")?;
    let projected;
    let context = if let Some(path) = output {
        let mut next = base.clone();
        set_output(&mut next, path, result.clone())?;
        // An invalid primary result must be diagnosed before secondary sources
        // are read, even if the same submission also omits a binding.
        c.validate_data(&next)?;
        projected = next;
        &projected
    } else {
        base
    };
    for (path, source) in bindings {
        if !c.declares(path) {
            return Err(format!("undeclared output binding destination '{path}'").into());
        }
        let value = match source.as_str() {
            Some("$result") if Some(path.as_str()) == output => continue,
            Some("$result") => result,
            Some(text) if text.starts_with("$payload:") => {
                projection_source(payload, &text["$payload:".len()..])?
            }
            Some(text) if text.starts_with("$context:") => {
                let key = &text["$context:".len()..];
                if !c.declares(key) {
                    return Err(format!("undeclared output binding source '{key}'").into());
                }
                projection_source(context, key)?
            }
            _ => source,
        };
        writes.push((path.as_str(), value.clone()));
    }
    Ok(writes)
}

fn project(c: &ContextCatalog, w: &mut V, tr: &V, payload: &V) -> Result<()> {
    for (path, value) in projections(c, &w["context"], tr, payload)? {
        set_output(&mut w["context"], path, value)?;
    }
    Ok(())
}
fn lookup<'a>(data: &'a V, path: &str) -> Option<&'a V> {
    data.get(path)
        .or_else(|| path.split('.').try_fold(data, |v, segment| v.get(segment)))
        .filter(|v| !v.is_null())
}
fn validate_inputs(tr: &V, context: &V, payload: &V) -> Result<()> {
    let params = &tr["command"]["parameters"];
    let mut missing = Vec::new();
    for input in list(params, "requiredInputs")? {
        let key = input.as_str().ok_or("invalid required input path")?;
        if lookup(payload, key).is_none() && lookup(context, key).is_none() {
            missing.push(key);
        }
    }
    if !missing.is_empty() {
        return Err(cli::problem(
            "MISSING_REQUIRED_INPUT",
            missing[0],
            format!(
                "Resume payload for transition '{}' is missing required inputs: {}.",
                field(tr, "id")?,
                missing.join(", ")
            ),
        ));
    }
    admission::payload_matches(params, payload)?;
    // Check identity echoes against the pre-projection snapshot. outputPath
    // could otherwise overwrite the value that a $context binding reuses.
    for input in list(params, "mustMatchContextInputs")? {
        let key = input
            .as_str()
            .filter(|path| path.split('.').all(|s| !s.trim().is_empty()))
            .ok_or("invalid mustMatchContextInputs path")?;
        let expected = lookup(context, key).ok_or("missing context identity")?;
        if lookup(payload, key) != Some(expected) {
            return Err(cli::problem(
                "CONTEXT_INPUT_MISMATCH",
                key,
                format!("Resume must preserve the existing value of '{key}'."),
            ));
        }
    }
    Ok(())
}
fn validate_external_outputs(
    c: &ContextCatalog,
    tr: &V,
    payload: &serde_json::Map<String, V>,
) -> Result<()> {
    let wait = tr["stepKind"] == "waitResume";
    let output = tr["outputPath"].as_str();
    let params = &tr["command"]["parameters"];
    let mut declared = HashSet::new();
    let check = |path: &str| -> Result<()> {
        if !wait && let Some(owner) = c.runtime_output(path) {
            return Err(cli::problem(
                "RUNTIME_OWNED_FIELD",
                owner,
                format!(
                    "External transition '{}' cannot project runtime-owned context field '{owner}' outside a WaitResume boundary.",
                    field(tr, "id")?
                ),
            ));
        }
        Ok(())
    };
    if let Some(path) = output {
        check(path)?;
        declared.insert(path);
    }
    if let Some(key) = params["resumeOutputKey"].as_str() {
        declared.insert(key);
    }
    if let Some(bindings) = params["outputBindings"].as_object() {
        for (path, source) in bindings {
            declared.insert(path.as_str());
            // Forwarding the identical context path does not change ownership.
            // Redirecting any other source is a write, including a $context alias.
            let passthrough =
                source.as_str().and_then(|s| s.strip_prefix("$context:")) == Some(path.as_str());
            if !passthrough {
                check(path)?;
            }
        }
    }
    for (key, value) in payload {
        admission::check_payload(c, key, value, wait, &declared)?;
    }
    Ok(())
}

// Evaluate against the projected context. Gate facts belong to the handoff
// and must not require a synthetic catalog entry in the user's context.
fn published_gates(w: &V, c: &ContextCatalog, t: &V, mut report: V) -> Result<V> {
    if !w["validation"].is_object() {
        return Ok(report);
    }
    let mut ids = list(t, "satisfiesGateIds")?;
    if ids.is_empty() {
        ids = list(&t["command"]["parameters"], "satisfiesGateIds")?;
    }
    for id in ids {
        let id = id.as_str().ok_or("invalid gate id")?;
        let gate = w["validation"]["gates"]
            .get(id)
            .ok_or_else(|| format!("unknown gate '{id}'"))?;
        if let Some(binding) = gate["instanceBinding"].as_str()
            && !matches!(binding, "" | "current" | "current_workflow_instance")
        {
            return Err(format!("invalid binding for gate '{id}'").into());
        }
        report["gateId"] = json!(id);
        let mut seen = HashSet::new();
        let mut missing = vec![];
        let mut empty = vec![];
        for group in [
            "requiredOutputFamilies",
            "requiredMachineReadableOutputFamilies",
            "requiredHumanReviewableOutputFamilies",
        ] {
            for key in list(gate, group)? {
                let key = key.as_str().ok_or("invalid output family")?;
                if !seen.insert(key) {
                    continue;
                }
                let Some(value) = lookup(&w["context"], key) else {
                    missing.push(key);
                    continue;
                };
                report["resolvedOutputPaths"][key] = json!(key);
                if !meaningful(value, gate["valueSemantics"][key].as_str()) {
                    empty.push(key)
                }
            }
        }
        let failed = if !missing.is_empty() {
            "missing_output_family"
        } else if !empty.is_empty() {
            "empty_output_family"
        } else if gate["passExpression"].is_object() && !predicate(&gate["passExpression"], c, w)? {
            "pass_expression"
        } else {
            continue;
        };
        report["passed"] = json!(false);
        report["failedCheck"] = json!(failed);
        report["instanceBinding"] = gate["instanceBinding"].clone();
        report["missingOutputFamilies"] = json!(missing);
        report["emptyOutputFamilies"] = json!(empty);
        report["passExpressionSource"] = gate["passExpression"]["source"].clone();
        report["nextAction"]=gate["failureGuidance"]["nextAction"].as_str().map(|s|json!(s)).unwrap_or_else(||json!(if failed=="pass_expression"{
            "Repair the gate passExpression using the resolved evidence and retry the transition."
        } else {
            "Publish each required output family through outputPath or explicit outputBindings, then retry from a fresh valid boundary."
        }));
        break;
    }
    Ok(report)
}

fn resume(w: &mut V, c: &ContextCatalog, mut r: V) -> Result<()> {
    if r.get("wait_id")
        .and_then(V::as_str)
        .is_some_and(str::is_empty)
    {
        return Err(cli::problem(
            "MISSING_REQUIRED_INPUT",
            "wait_id",
            "wait_id must be a non-empty string.",
        ));
    }
    if plan::is_consumed_replay(w, &r) {
        return Ok(());
    }
    let transition_id = field(&r, "transition_id")?.to_owned();
    let wait_id = field(&r, "wait_id")?.to_owned();
    let tid = transition_id.as_str();
    let wait = wait_id.as_str();
    if list(w, "fanoutCancellationSignals")?
        .iter()
        .any(|x| x["waitId"] == wait && x["transitionId"] == tid)
    {
        return Ok(());
    }
    let mut pending = w["activeWaitGroups"][0].clone();
    if let Some(expected) = pending.get("correlationKey").filter(|v| !v.is_null())
        && (!expected.is_string() || expected != &r["correlation_key"])
    {
        return Err(cli::problem(
            "CONTEXT_INPUT_MISMATCH",
            "correlation_key",
            "Resume correlation_key does not match the pending wait.",
        ));
    }
    let index = list(&pending, "entries")?
        .iter()
        .position(|e| e["transitionId"] == tid && e["waitId"] == wait && e["completed"] == false)
        .ok_or("unknown or stale wait_id")?;
    let tr = w["nodes"][tid].clone();
    let plan_result_id = plan::validate_result_id(&tr, &r)?;
    let g = list(&w["nodes"][field(w, "currentNodeId")?], "groups")?
        .iter()
        .find(|g| g["id"] == pending["concurrencyGroupId"])
        .ok_or("unknown pending group")?
        .clone();
    let s = strategy(&g)?;
    let original = w["context"].clone();
    let e = &mut pending["entries"][index];
    let mut warnings = Vec::new();
    if r.get("execution_error").is_some() {
        if s == "firstPass"
            || (!r["payload"].is_null() && !r["payload"].as_object().is_some_and(|p| p.is_empty()))
        {
            return Err("invalid execution_error".into());
        }
        let error = field(&r, "execution_error")?;
        let retries = e["retry"].as_u64().ok_or("invalid retry")?;
        w["nodes"][tid]["currentRetryCount"] =
            json!(retries.checked_add(1).ok_or("invalid retry")?);
        if decisions::retry(retries, tr["maxRetries"].as_u64().unwrap_or(10)) {
            e["retry"] = json!(retries + 1);
            e["waitId"] = json!(format!("{wait}-retry"));
            w["activeWaitGroups"][0] = pending;
            return record(w, json!({"transitionId":tid,"error":error,"waitId":wait}));
        }
        e["error"] = json!(error);
        e["passed"] = json!(false);
    } else {
        if !w["contractBinding"].is_null() && tr["stepKind"] != "askUser" {
            warnings = admission::filter_payload(c, &tr, &mut r["payload"]);
        }
        let payload = r["payload"].as_object().ok_or("missing payload")?;
        validate_external_outputs(c, &tr, payload)?;
        // A named result has a more specific diagnostic in projections().
        if payload.is_empty()
            && tr["outputPath"].is_string()
            && tr["command"]["parameters"].get("resumeOutputKey").is_none()
        {
            return Err(cli::problem(
                "MISSING_REQUIRED_INPUT",
                "payload",
                format!(
                    "Resume payload for transition '{tid}' must provide a non-empty result for outputPath '{}'.",
                    field(&tr, "outputPath")?
                ),
            ));
        }
        if s == "firstPass" {
            let bindings = &tr["command"]["parameters"]["outputBindings"];
            for (key, value) in payload {
                // Only caller inputs pass through implicitly. Explicit bindings
                // are resolved together after extracting the primary result.
                // Transport fields (including a dotted key's root) do not
                // become context just because they are declared as caller input.
                let transport = tr
                    .pointer("/command/parameters/resumeOutputKey")
                    .and_then(V::as_str)
                    .is_some_and(|path| path == key || path.split('.').next() == Some(key));
                let bound = bindings.as_object().is_some_and(|map| {
                    map.values().filter_map(V::as_str).any(|source| {
                        source
                            .strip_prefix("$payload:")
                            .is_some_and(|path| path == key || path.split('.').next() == Some(key))
                    })
                });
                if plan::is_plan(&tr)
                    && tr["outputPath"].is_null()
                    && bindings.is_null()
                    && (key == "plan" || key.starts_with("plan."))
                    && c.declares_path_or_container(key)
                {
                    if key.starts_with("plan.") && payload.contains_key("plan") {
                        return Err("ambiguous nested Plan result path".into());
                    }
                    admission::merge_plan(&mut w["context"], c, key, value)?;
                } else if c.is_caller_input(key) && !transport && !bound {
                    w["context"][key] = value.clone();
                }
            }
        } else {
            // Keep branch results private until the join selects its outputs.
            e["payload"] = r["payload"].clone();
        }
        project(c, w, &tr, &r["payload"])?;
        c.validate_data(&w["context"])?;
        if w["runtimeBinding"] == "rust-so" && tr["stepKind"] != "askUser" {
            validate_inputs(&tr, &original, &r["payload"])?;
            enhancement::check(w, &tr, &original, &r["payload"])?;
        }
        let mut passed = predicate(&tr["passExpression"], c, w)?;
        if w["runtimeBinding"] == "rust-so" {
            let evaluation = published_gates(w, c, &tr, handoff::gate(w, &r))?;
            passed &= evaluation["passed"] == true;
            w["lastGateEvaluation"] = evaluation;
        }
        e["passed"] = json!(passed);
    }
    e["completed"] = json!(true);
    let mut event = json!({"transitionId":tid,"waitId":wait,"passed":e["passed"]});
    if !warnings.is_empty() {
        event["contextFieldWarnings"] = json!(warnings);
    }
    if e["passed"] == false && w["runtimeBinding"] == "rust-so" {
        let keys: Vec<_> = r["payload"]
            .as_object()
            .into_iter()
            .flat_map(|m| m.keys())
            .collect();
        event["contextChanges"] = json!({"received_payload_top_level_keys":keys});
    }
    record(w, event)?;
    let entries = list(&pending, "entries")?;
    if s == "firstPass"
        && entries[index]["passed"] == false
        && w["runtimeBinding"] == "rust-so"
        && !plan::is_plan(&tr)
    {
        if let Some(target) = tr
            .pointer("/command/parameters/gateFailureTargetStateId")
            .and_then(V::as_str)
            .filter(|v| !v.is_empty())
        {
            w["currentNodeId"] = json!(target);
            w["status"] = json!("running");
            w["activeWaitGroups"] = json!([]);
            return Ok(());
        }
        w["context"] = original;
        return Ok(());
    }
    if s != "firstPass" {
        let mut merged = original.clone();
        for entry in entries.iter().filter(|v| v.get("payload").is_some()) {
            let branch = &w["nodes"][field(entry, "transitionId")?];
            for (path, value) in projections(c, &original, branch, &entry["payload"])? {
                set_output(&mut merged, path, value)?;
            }
        }
        c.validate_data(&merged)?;
        w["context"] = merged;
    }
    let all = entries.iter().all(|v| v["completed"] == true);
    let error = entries.iter().any(|v| v.get("error").is_some());
    let current_passed = entries[index]["passed"] == true;
    let mut outcome = if s == "firstPass" {
        if current_passed {
            Outcome::Winner
        } else {
            Outcome::NoPass
        }
    } else {
        decisions::join(
            s,
            all,
            current_passed,
            entries.iter().all(|v| v["passed"] == true),
            error,
            entries[index].get("error").is_some(),
        )
    };
    if outcome == Outcome::Evaluate {
        let evaluation = predicate(&g["passExpression"], c, w);
        outcome = decisions::expression(all, evaluation.as_ref().ok().copied());
        if let Err(reason) = evaluation
            && outcome == Outcome::Error
        {
            record(
                w,
                json!({"transitionId":g["id"], "error":reason.to_string(), "contextChanges":{"executionError":reason.to_string()}}),
            )?;
        }
    }
    if outcome == Outcome::Wait {
        w["context"] = original;
        if let Some(result_id) = plan_result_id.as_deref() {
            plan::record_consumed(w, &tr, result_id)?;
        }
        w["activeWaitGroups"][0] = pending;
        return Ok(());
    }
    let instance = field(w, "instanceId")?.to_owned();
    if outcome == Outcome::Error && error {
        let reason = entries
            .iter()
            .find_map(|e| e["error"].as_str())
            .unwrap_or("fanout execution failed");
        record(
            w,
            json!({"transitionId":g["id"],"contextChanges":{"executionError":reason}}),
        )?;
    }
    for loser in entries.iter().filter(|v| v["completed"] == false) {
        record(
            w,
            json!({"nodeType":"transition","nodeId":loser["transitionId"],"status":"skipped","timestamp":ask::utc_text(ask::now_seconds()),"message":format!("Cancellation for pending transition '{}'",field(loser,"transitionId")?)}),
        )?;
        if w.get("fanoutCancellationSignals").is_none() {
            w["fanoutCancellationSignals"] = json!([])
        }
        w["fanoutCancellationSignals"].as_array_mut().ok_or("invalid cancellation list")?.push(json!({"signalId":format!("{instance}:{}",field(loser,"waitId")?),"instanceId":instance,"concurrencyGroupId":g["id"],"requestedAtUtc":ask::utc_text(ask::now_seconds()),"waitId":loser["waitId"],"transitionId":loser["transitionId"],"cancelRequested":g["cancelLosers"]!=false,"lateResultsIgnored":true,"reason":"fanout_completed"}));
    }
    w["activeWaitGroups"] = json!([]);
    if outcome == Outcome::Error {
        w["context"] = original;
    } else if s != "firstPass" && outcome == Outcome::Winner {
        w["context"] = original;
        project(c, w, &tr, &r["payload"])?;
    }
    if s != "firstPass"
        && let Some(result_id) = plan_result_id.as_deref()
    {
        plan::record_consumed(w, &tr, result_id)?;
    }
    let target = if s == "firstPass" && outcome == Outcome::Winner {
        if let Some(result_id) = plan_result_id.as_deref() {
            plan::record_consumed(w, &tr, result_id)?;
        }
        plan::weave_back_target(&tr)
            .map(|node| json!(node))
            .unwrap_or_else(|| tr["targetNodeId"].clone())
    } else {
        match outcome {
            Outcome::Winner => plan::weave_back_target(&tr)
                .map(|node| json!(node))
                .unwrap_or_else(|| tr["targetNodeId"].clone()),
            Outcome::Join => g["joinTargetStateId"].clone(),
            Outcome::Error => g["errorHandlingTargetStateId"].clone(),
            Outcome::NoPass => g["noPassTargetStateId"].clone(),
            _ => return Err("unresolved fan-out decision".into()),
        }
    };
    if target.is_string() {
        w["currentNodeId"] = target.clone();
        w["status"] = json!("running")
    } else {
        w["status"] = json!("failed")
    }
    Ok(())
}
fn state_event(w: &mut V, status: &str, message: &str) -> Result<()> {
    let event = json!({"timestamp":ask::utc_text(ask::now_seconds()),"nodeId":w["currentNodeId"],"nodeType":"state","status":status,"message":message});
    if w.get("history").is_none() {
        w["history"] = json!([]);
    }
    w["history"]
        .as_array_mut()
        .ok_or("invalid history")?
        .push(event);
    Ok(())
}

fn validate_parallel_wait_view(w: &V, waits: &[V]) -> Result<()> {
    if w["runtimeBinding"] != "rust-so" || w["status"] != "waitingExternal" {
        return Err("inconsistent pending waits".into());
    }
    let mut transitions = HashSet::new();
    let mut attempts = HashSet::new();
    let groups = list(&w["nodes"][field(w, "currentNodeId")?], "groups")?;
    for pending in waits {
        let group = groups
            .iter()
            .find(|g| g["id"] == pending["concurrencyGroupId"])
            .ok_or("unknown pending group")?;
        let entries = list(pending, "entries")?;
        if pending["instanceId"] != w["instanceId"]
            || entries.is_empty()
            || timeout_ms(group)?.is_some()
            || !entries.iter().any(|e| e["completed"] == false)
        {
            return Err("invalid parallel wait group".into());
        }
        for e in entries {
            let tid = field(e, "transitionId")?;
            if !list(group, "transitionIds")?.contains(&e["transitionId"])
                || !transitions.insert(tid)
                || !attempts.insert(field(e, "waitId")?)
            {
                return Err("invalid parallel wait entry".into());
            }
        }
    }
    Ok(())
}

pub fn advance(
    w: &mut V,
    c: ContextCatalog,
    result: Option<V>,
    stream: bool,
    progress: &mut dyn FnMut(&V) -> Result<()>,
) -> Result<()> {
    advance_inner(w, c, result, progress, false, stream)
}

// A preflight uses the same admission logic as resume. Never execute the next
// transition or publish artifacts when validating an uncommitted submission.
pub(super) fn preflight(w: &mut V, c: ContextCatalog, result: V) -> Result<()> {
    advance_inner(w, c, Some(result), &mut |_| Ok(()), true, false)
}

fn advance_inner(
    w: &mut V,
    c: ContextCatalog,
    mut result: Option<V>,
    progress: &mut dyn FnMut(&V) -> Result<()>,
    preflight: bool,
    stream: bool,
) -> Result<()> {
    if let Some(r) = result.as_ref()
        && plan::is_consumed_replay(w, r)
    {
        if r.get("wait_id").is_some() {
            field(r, "wait_id")?;
        }
        return Ok(());
    }
    if let Some(r) = result.as_ref() {
        if let (Some(tid), Some(wait)) = (r["transition_id"].as_str(), r["wait_id"].as_str())
            && list(w, "fanoutCancellationSignals")?
                .iter()
                .any(|e| e["transitionId"] == tid && e["waitId"] == wait)
        {
            return Ok(());
        }
        match field(w, "status")? {
            "failed" if w["runtimeBinding"] == "rust-so" => {
                recovery::restore(w, r)?;
                if preflight {
                    return Ok(());
                }
                result = None;
            }
            "succeeded" => return Err("workflow is terminally Succeeded. Use a fresh runtime workflow copy and do not resume this persisted state.".into()),
            "waitingExternal" => {}
            _ => return Err("resume requires a WaitingExternal workflow".into()),
        }
    }
    // A false guard blocks one invocation. Re-evaluate it on the next run
    // after applying any new context, including existing blocked snapshots.
    if w["runtimeBinding"] == "rust-so" && w["status"] == "blocked" {
        w["status"] = json!("running");
    }
    let entry = decisions::tick(field(w, "status")?, false, true);
    if entry == "start" && w["runtimeBinding"] == "rust-ao" {
        let name = w["nodes"][field(w, "currentNodeId")?]["name"]
            .as_str()
            .unwrap_or("Start")
            .to_owned();
        state_event(w, "started", &name)?;
    }
    if entry == "wait" {
        let pending = &w["activeWaitGroups"][0];
        if list(w, "activeWaitGroups")?.len() > 1 && result.is_none() {
            return validate_parallel_wait_view(w, list(w, "activeWaitGroups")?);
        }
        if list(w, "activeWaitGroups")?.len() != 1 {
            return Err("Active wait group is ambiguous or belongs to another instance".into());
        }
        let mismatched = pending
            .get("instanceId")
            .is_some_and(|id| id != &w["instanceId"]);
        if mismatched && result.is_some() {
            return Err("Active wait group belongs to another instance".into());
        }
        let group = list(&w["nodes"][field(w, "currentNodeId")?], "groups")?
            .iter()
            .find(|g| g["id"] == pending["concurrencyGroupId"])
            .ok_or("unknown pending group")?;
        let entries = list(pending, "entries")?;
        let ids = list(group, "transitionIds")?;
        let mut seen = HashSet::new();
        if entries.is_empty()
            || entries.iter().any(|e| {
                !ids.contains(&e["transitionId"])
                    || !seen.insert(&e["transitionId"])
                    || e["waitId"].as_str().is_none_or(str::is_empty)
            })
        {
            return Err("invalid wait entries".into());
        }
        if let Some(r) = &mut result {
            if r.get("wait_id").is_none() {
                // Only a single serial result is unambiguous without an attempt ID.
                let reason = if r.get("execution_error").is_some() {
                    Some("An execution_error resume requires a wait_id for the pending attempt.")
                } else if strategy(group)? != "firstPass" || entries.len() != 1 {
                    Some("A fan-out resume requires the wait_id for the pending attempt.")
                } else {
                    None
                };
                if let Some(message) = reason {
                    return Err(cli::problem("MISSING_REQUIRED_INPUT", "wait_id", message));
                }
                field(r, "transition_id")?;
                r["wait_id"] = entries[0]["waitId"].clone();
            }
            let tid = field(r, "transition_id")?;
            let wait = field(r, "wait_id").map_err(|_| {
                cli::problem(
                    "MISSING_REQUIRED_INPUT",
                    "wait_id",
                    "wait_id must be a non-empty string.",
                )
            })?;
            if list(w, "fanoutCancellationSignals")?
                .iter()
                .any(|e| e["transitionId"] == tid && e["waitId"] == wait)
            {
                return Ok(());
            }
            if !entries
                .iter()
                .any(|e| e["transitionId"] == tid && e["waitId"] == wait && e["completed"] == false)
            {
                if w["runtimeBinding"] == "rust-ao"
                    && !entries.iter().any(|e| e["transitionId"] == tid)
                {
                    return Err(cli::problem(
                        "TRANSITION_NOT_PENDING",
                        "transition_id",
                        format!("Active wait group '{tid}' was not found."),
                    ));
                }
                return Err(cli::problem(
                    "WAIT_ID_MISMATCH",
                    "wait_id",
                    format!(
                        "wait_id '{wait}' does not match a pending wait entry for transition '{tid}'."
                    ),
                ));
            }
        }
        if let Some(duration) = timeout_ms(group)? {
            let started = pending["startedUnixMs"]
                .as_u64()
                .ok_or("invalid wait start")?;
            if decisions::expired(clock_ms()?, started.saturating_add(duration)) {
                if mismatched {
                    return Err("Active wait group belongs to another instance".into());
                }
                let target = json!(timeout_target(group)?);
                let signals=entries.iter().filter(|e|e["completed"]==false).map(|e|json!({"signalId":format!("{}:{}",w["instanceId"].as_str().unwrap_or_default(),e["waitId"].as_str().unwrap_or_default()),"instanceId":w["instanceId"],"concurrencyGroupId":group["id"],"requestedAtUtc":ask::utc_text(ask::now_seconds()),"waitId":e["waitId"],"transitionId":e["transitionId"],"cancelRequested":group["cancelLosers"]!=false,"lateResultsIgnored":true,"reason":"fanout_timeout"})).collect::<Vec<_>>();
                if w.get("fanoutCancellationSignals").is_none() {
                    w["fanoutCancellationSignals"] = json!([])
                }
                w["fanoutCancellationSignals"]
                    .as_array_mut()
                    .ok_or("invalid cancellation list")?
                    .extend(signals);
                w["currentNodeId"] = target;
                w["activeWaitGroups"] = json!([]);
                w["status"] = json!("running");
                record(
                    w,
                    json!({"timedOut":true,"message":"WaitTimeoutTransitionApplied"}),
                )?;
                if preflight {
                    return Err("pending wait has expired".into());
                }
                return advance(w, c, None, stream, progress);
            }
        }
        if result.is_none() {
            return Ok(());
        }
    }
    if let Some(r) = result {
        resume(w, &c, r)?;
        if preflight {
            return Ok(());
        }
        if w["status"] != "running" {
            return Ok(());
        }
    } else if !matches!(entry, "select" | "start") {
        return Err("workflow not runnable".into());
    }
    if entry == "start" {
        w["status"] = json!("running");
    }
    for _ in 0..64 {
        let state = &w["nodes"][field(w, "currentNodeId")?];
        let terminal = w["currentNodeId"] == w["endNodeId"] && list(state, "groups")?.is_empty();
        if decisions::tick(field(w, "status")?, terminal, false) == "finish" {
            w["status"] = json!("succeeded");
            if w["runtimeBinding"] == "rust-ao" {
                state_event(w, "succeeded", "Reached terminal state")?;
            }
            return Ok(());
        }
        let mut selected = None;
        for group in list(state, "groups")? {
            let mut eligible = vec![];
            for t in list(group, "transitionIds")? {
                let tr = &w["nodes"][t.as_str().ok_or("invalid transition")?];
                if predicate(&tr["guardExpression"], &c, w)? {
                    eligible.push(tr);
                }
            }
            eligible.sort_by_key(|tr| tr["priority"].as_i64().unwrap_or(100));
            if strategy(group)? == "firstPass" {
                eligible.truncate(1);
            }
            if !eligible.is_empty() {
                selected = Some((group, eligible));
                break;
            }
        }
        let Some((g, ts)) = selected else {
            w["status"] = json!("blocked");
            return record(
                w,
                json!({"status":"blocked","reason":"no eligible transition","state":w["currentNodeId"]}),
            );
        };
        let t = ts[0];
        if local_step(t) {
            let tr = t.clone();
            contracts::inject(w, field(&tr, "id")?)?;
            let skill = w["runtimeBinding"] == "rust-so";
            let result = match local::dispatch(&tr, &mut w["context"], skill, stream) {
                Ok(value) => value,
                Err(error) => {
                    w["status"] = json!("failed");
                    w["lastError"] = json!(error.to_string());
                    return record(
                        w,
                        json!({"transitionId":tr["id"], "passed":false,"message":error.to_string()}),
                    );
                }
            };
            project(&c, w, &tr, &result)?;
            c.validate_data(&w["context"])?;
            let mut passed = predicate(&tr["passExpression"], &c, w)?;
            if passed && w["runtimeBinding"] == "rust-so" && w["validation"].is_object() {
                let report =
                    published_gates(w, &c, &tr, handoff::expression_gate(w, field(&tr, "id")?))?;
                passed = report["passed"] == true;
                w["lastGateEvaluation"] = report;
            }
            let mut event = json!({"transitionId":tr["id"], "passed":passed, "result":result});
            let changes = local::evidence(&tr, &result);
            if !changes.is_null() {
                event["contextChanges"] = changes;
            }
            record(w, event)?;
            if !passed {
                w["status"] = json!("failed");
                return Ok(());
            }
            w["currentNodeId"] = tr["targetNodeId"].clone();
            w["status"] = json!("running");
            if skill && w["currentNodeId"] != w["endNodeId"] {
                progress(w)?;
            }
            continue;
        }
        if t["$kind"] == "expr" {
            let id = field(t, "id")?.to_owned();
            contracts::inject(w, &id)?;
            let t = &w["nodes"][id.as_str()];
            let mut passed = predicate(&t["passExpression"], &c, w)?;
            let evaluation = if passed && w["runtimeBinding"] == "rust-so" {
                let report =
                    published_gates(w, &c, t, handoff::expression_gate(w, field(t, "id")?))?;
                passed = report["passed"] == true;
                Some(report)
            } else {
                None
            };
            let id = t["id"].clone();
            let target = t["targetNodeId"].clone();
            if let Some(report) = evaluation {
                w["lastGateEvaluation"] = report;
            }
            record(w, json!({"transitionId":id,"passed":passed}))?;
            if !passed {
                w["status"] = json!("failed");
                return Ok(());
            }
            w["currentNodeId"] = target;
            w["status"] = json!("running");
            if w["runtimeBinding"] == "rust-so" && w["currentNodeId"] != w["endNodeId"] {
                progress(w)?;
            }
        } else {
            let instance = field(w, "instanceId")?;
            let generation = w["version"].as_u64().unwrap_or(0);
            let entries=ts.iter().enumerate().map(|(i,tr)|json!({"waitId":format!("{instance}-{generation}-{i}"),"transitionId":tr["id"],"completed":false,"retry":0})).collect::<Vec<_>>();
            let mut pending = json!({"startedUnixMs":clock_ms()?,"instanceId":w["instanceId"],"concurrencyGroupId":g["id"],"originStrategy":strategy(g)?,"entries":entries});
            if let Some(path) = state["correlationKeyPath"]
                .as_str()
                .filter(|p| !p.trim().is_empty())
            {
                pending["correlationKey"] = match lookup(&w["context"], path) {
                    None => json!(""),
                    Some(V::String(key)) => json!(key),
                    Some(V::Bool(v)) => json!(if *v { "True" } else { "False" }),
                    Some(V::Number(n)) => json!(n.to_string()),
                    _ => return Err("correlationKeyPath must resolve to a scalar value".into()),
                };
            }
            contracts::inject(w, field(&pending["entries"][0], "transitionId")?)?;
            if pending["originStrategy"] != "firstPass" {
                for entry in list(&pending, "entries")? {
                    let tr = &mut w["nodes"][field(entry, "transitionId")?];
                    if tr.get("currentRetryCount").is_some() {
                        tr["currentRetryCount"] = json!(0);
                    }
                }
            }
            w["activeWaitGroups"] = json!([pending]);
            w["status"] = json!("waitingExternal");
            return record(
                w,
                json!({"status":"waitingExternal","state":w["currentNodeId"]}),
            );
        }
    }
    Err("Execution step budget exceeded. (workflow tick budget exceeded)".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resume_cannot_replace_the_runtime_copy_before_projection() {
        let tr = json!({"command":{"parameters":{
            "resumeOutputKey":"workflow_runtime_copy_json",
            "mustMatchContextInputs":["workflow_runtime_copy_json"]
        }}});
        let ctx = json!({"workflow_runtime_copy_json":"owner--same.json"});
        validate_inputs(&tr, &ctx, &ctx).unwrap();
        for wrong in [json!("other.json"), json!(null), json!(false), json!(42)] {
            let payload = json!({"workflow_runtime_copy_json":wrong});
            assert!(validate_inputs(&tr, &ctx, &payload).is_err());
        }
        assert!(validate_inputs(&tr, &ctx, &json!({})).is_err());
        assert!(validate_inputs(&tr, &json!({}), &ctx).is_err());
    }

    #[test]
    fn identity_checks_respect_nested_paths_and_json_types() {
        let tr = json!({"command":{"parameters":{"mustMatchContextInputs":["run.id"]}}});
        let ctx = json!({"run":{"id":"1"}});
        validate_inputs(&tr, &ctx, &json!({"run.id":"1"})).unwrap();
        assert!(validate_inputs(&tr, &ctx, &json!({"run":{"id":1}})).is_err());
        assert!(validate_inputs(&tr, &ctx, &json!({"run.id":"2"})).is_err());
        assert!(validate_inputs(&json!({}), &ctx, &json!({})).is_ok());
    }

    fn projection_catalog() -> ContextCatalog {
        ContextCatalog::from_json(
            r#"[
                {"path":"review","type":"object","nullable":false},
                {"path":"review.strategy","type":"string","nullable":false},
                {"path":"evidence","type":"object","nullable":false},
                {"path":"evidence.strategy","type":"string","nullable":false},
                {"path":"decision.strategy","type":"string","nullable":false},
                {"path":"strategy","type":"string","nullable":false},
                {"path":"copy","type":"object","nullable":false},
                {"path":"copy.strategy","type":"string","nullable":false},
                {"path":"flag","type":"boolean","nullable":false},
                {"path":"label","type":"string","nullable":false},
                {"path":"saved","type":"string","nullable":false}
            ]"#,
        )
        .unwrap()
    }

    fn binding_doc() -> V {
        json!({"context_fields":{"fields":[
            {"path":"result","type":"object","nullable":false,"owner":"caller"},
            {"path":"result.child","type":"string","nullable":false,"owner":"caller"},
            {"path":"target","type":"string","nullable":false,"owner":"caller"},
            {"path":"sibling","type":"string","nullable":false,"owner":"caller"},
            {"path":"input","type":"string","nullable":false,"owner":"caller"},
            {"path":"number","type":"integer","nullable":false,"owner":"caller"}
        ]}})
    }

    fn binding_workflow(source: V) -> V {
        json!({"nodes":{"t":{"$kind":"command","stepKind":"waitResume","outputPath":"result",
            "command":{"parameters":{"requiredInputs":["input"],"outputBindings":{"target":source}}}}}})
    }

    #[test]
    fn output_bindings_compile_validation_rejects_unsafe_sources() {
        let doc = binding_doc();
        let catalog =
            ContextCatalog::from_json(&doc["context_fields"]["fields"].to_string()).unwrap();
        for source in [
            json!("$typo:input"),
            json!("$payload:not-required"),
            json!("$context:missing"),
            json!(3),
        ] {
            assert!(
                validate_output_bindings(&binding_workflow(source), &catalog, Some(&doc)).is_err()
            );
        }
        let mut sibling = binding_workflow(json!("$context:sibling"));
        sibling["nodes"]["t"]["command"]["parameters"]["outputBindings"]["sibling"] =
            json!("$context:result.child");
        assert!(validate_output_bindings(&sibling, &catalog, Some(&doc)).is_err());
        let mut mismatch = binding_workflow(json!("$payload:number"));
        mismatch["nodes"]["t"]["command"]["parameters"]["requiredInputs"] = json!(["number"]);
        assert!(validate_output_bindings(&mismatch, &catalog, Some(&doc)).is_err());
    }

    #[test]
    fn output_bindings_allow_same_target_passthrough_and_primary_snapshot_source() {
        let doc = binding_doc();
        let catalog =
            ContextCatalog::from_json(&doc["context_fields"]["fields"].to_string()).unwrap();
        let mut workflow = binding_workflow(json!("$context:target"));
        workflow["nodes"]["t"]["command"]["parameters"]["outputBindings"]["sibling"] =
            json!("$context:result.child");
        validate_output_bindings(&workflow, &catalog, Some(&doc)).unwrap();
    }

    #[test]
    fn ao_continues_across_local_commands_and_expressions_until_boundary() {
        let mut w = json!({"runtimeBinding":"rust-ao","instanceId":"multi","version":0,"status":"readyToStart","history":[],"context":{},
        "startNodeId":"start","currentNodeId":"start","endNodeId":"end","nodes":{
          "start":{"groups":[{"strategy":"firstPass","transitionIds":["update"]}]},
          "check":{"groups":[{"strategy":"firstPass","transitionIds":["test"]}]},
          "wait":{"groups":[{"id":"hold","strategy":"firstPass","transitionIds":["review"]}]},
          "update":{"id":"update","$kind":"command","stepKind":"stateUpdate","command":{"kind":"nativeCode","name":"state.update","parameters":{"updates":{"x":1}}},
            "guardExpression":{"source":"return (true) == true"},"passExpression":{"source":"return (true) == true"},"targetNodeId":"check"},
          "test":{"id":"test","$kind":"expr","guardExpression":{"source":"return (true) == true"},"passExpression":{"source":"return (true) == true"},"targetNodeId":"wait"},
          "review":{"id":"review","$kind":"command","stepKind":"waitResume","guardExpression":{"source":"return (true) == true"},"targetNodeId":"end","command":{"kind":"nativeCode","name":"wait"}},
          "end":{"groups":[]}
        }});
        advance(&mut w, ContextCatalog::default(), None, false, &mut |_| {
            panic!("unexpected AO progress frame")
        })
        .unwrap();
        assert_eq!(w["status"], "waitingExternal");
        assert_eq!(w["currentNodeId"], "wait");
        assert_eq!(w["context"]["x"], 1);
        assert_eq!(
            w["activeWaitGroups"][0]["entries"][0]["transitionId"],
            "review"
        );
    }
    #[test]
    fn projection_reads_new_result_and_one_context_snapshot() {
        let mut w = json!({"context":{"review":{"strategy":"old"},"label":"original"}});
        let t = json!({"outputPath":"review","command":{"parameters":{
            "resumeOutputKey":"answer.review",
            "outputBindings":{
                "evidence":"$context:review","decision.strategy":"$context:review.strategy",
                "copy":"$result","flag":"$payload:answer.ok",
                "label":"updated","saved":"$context:label"
            }
        }}});
        let input = json!({"answer":{"review":{"strategy":"structural_refactor"},"ok":false}});
        let catalog = projection_catalog();
        project(&catalog, &mut w, &t, &input).unwrap();
        catalog.validate_data(&w["context"]).unwrap();
        let context = &w["context"];
        assert_eq!(context["decision"]["strategy"], "structural_refactor");
        assert_eq!(context["evidence"], input["answer"]["review"]);
        assert_eq!(context["copy"], context["review"]);
        assert_eq!(context["flag"], false);
        assert_eq!(context["label"], "updated");
        assert_eq!(context["saved"], "original");
    }

    #[test]
    fn projection_does_not_reuse_stale_context_or_missing_payload() {
        let mut w = json!({"context":{"review":{"strategy":"old"}}});
        for source in ["$context:review.strategy", "$payload:missing"] {
            let t = json!({"outputPath":"review","command":{"parameters":{
                "resumeOutputKey":"result","outputBindings":{"strategy":source}
            }}});
            let error =
                project(&projection_catalog(), &mut w, &t, &json!({"result":{}})).unwrap_err();
            assert!(error.to_string().contains("missing"));
        }
    }

    #[test]
    fn runtime_outputs_are_writable_only_by_local_and_explicit_wait_steps() {
        let catalog = ContextCatalog::from_json(
            r#"[{"path":"locked","type":"string","nullable":false,"owner":"runtime"}]"#,
        )
        .unwrap();
        let mut w = json!({"nodes":{"t":{"$kind":"command","outputPath":"locked","command":{"parameters":{}}}}});
        for (kind, allowed) in [
            ("toolCall", true),
            ("memoryWrite", true),
            ("waitResume", true),
            ("modelThink", false),
            ("subagentCall", false),
            ("plan", false),
        ] {
            w["nodes"]["t"]["stepKind"] = json!(kind);
            assert_eq!(
                validate_output_bindings(&w, &catalog, None).is_ok(),
                allowed,
                "{kind}"
            );
        }
    }

    #[test]
    fn projection_cannot_redirect_a_context_value_to_a_runtime_owned_field() {
        let catalog = ContextCatalog::from_json(
            r#"[{"path":"locked","type":"string","nullable":false,"owner":"runtime"}]"#,
        )
        .unwrap();
        let mut t = json!({"id":"t","stepKind":"modelThink","command":{"parameters":{
            "outputBindings":{"locked":"$context:other"}
        }}});
        let payload = serde_json::Map::new();
        assert!(validate_external_outputs(&catalog, &t, &payload).is_err());
        t["command"]["parameters"]["outputBindings"]["locked"] = json!("$context:locked");
        validate_external_outputs(&catalog, &t, &payload).unwrap();
    }

    fn catalog(description: Option<&str>, versioned: bool) -> V {
        let mut field = json!({
            "path": "batch_state_update.evidence",
            "type": "object",
            "nullable": true,
            "owner": "agent",
        });
        if let Some(description) = description {
            field["description"] = json!(description);
        }
        let mut context_fields = json!({"fields":[field]});
        if versioned {
            context_fields["schemaVersion"] = json!(CONTEXT_FIELDS_SCHEMA_VERSION);
        }
        json!({"context_fields":context_fields})
    }

    #[test]
    fn output_gate_reports_missing_empty_and_pass_without_context_mutation() {
        let mut w = json!({"instanceId":"w","nodes":{"t":{"stepKind":"modelThink","satisfiesGateIds":["g"]}},
        "context":{},"validation":{"gates":{"g":{"requiredOutputFamilies":["file"],"valueSemantics":{"file":"nonEmptyString"}}}}});
        for (input, expected) in [
            (json!({}), json!("missing_output_family")),
            (json!({"file":" "}), json!("empty_output_family")),
            (json!({"file":"a.srt"}), V::Null),
        ] {
            w["context"] = input.clone();
            let result = published_gates(
                &w,
                &ContextCatalog::default(),
                &w["nodes"]["t"],
                handoff::expression_gate(&w, "t"),
            )
            .unwrap();
            assert_eq!(result["failedCheck"], expected);
            assert_eq!(result["passed"], expected.is_null());
            assert_eq!(w["context"], input);
        }
    }
    #[test]
    fn versioned_context_catalog_requires_nonempty_descriptions() {
        let error =
            load_context_catalog(&catalog(None, true), Path::new("/contracts/contract.json"))
                .unwrap_err()
                .to_string();
        assert!(error.contains("context_fields.fields[batch_state_update.evidence].description must be a non-empty string"));
    }

    #[test]
    fn unversioned_context_catalog_keeps_legacy_description_behavior() {
        let catalog =
            load_context_catalog(&catalog(None, false), Path::new("/contracts/contract.json"));
        assert!(catalog.is_ok());
    }

    #[test]
    fn versioned_context_catalog_accepts_nonempty_description() {
        let catalog = load_context_catalog(
            &catalog(Some("Recorded field description."), true),
            Path::new("/contracts/contract.json"),
        );
        assert!(catalog.is_ok());
    }
}
