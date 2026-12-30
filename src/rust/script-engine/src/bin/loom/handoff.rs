use super::*;
use std::collections::BTreeSet;
use techne_loom_script_engine::handoff_policy;

fn pending_transition_ids(w: &V) -> Vec<String> {
    let Some(waits) = w.get("activeWaitGroups").and_then(V::as_array) else {
        return vec![];
    };
    let mut ids = Vec::new();
    for group in waits {
        if group.get("completed").and_then(V::as_bool) == Some(true)
            || group.get("timedOut").and_then(V::as_bool) == Some(true)
        {
            continue;
        }
        if let Some(entries) = group.get("entries").and_then(V::as_array) {
            for entry in entries
                .iter()
                .filter(|e| e.get("completed").and_then(V::as_bool) != Some(true))
            {
                if let Some(id) = entry.get("transitionId").and_then(V::as_str)
                    && !ids.iter().any(|existing| existing == id)
                {
                    ids.push(id.to_owned());
                }
            }
        }
        if ids.is_empty()
            && let Some(id) = group.get("transitionId").and_then(V::as_str)
        {
            ids.push(id.to_owned());
        }
        if !ids.is_empty() {
            break;
        }
    }
    ids
}

fn boundary_transition_ids(w: &V) -> Vec<String> {
    let Some(groups) = w.get("activeWaitGroups").and_then(V::as_array) else {
        return vec![];
    };
    let Some(selected) = pending_transition_ids(w).first().cloned() else {
        return vec![];
    };
    let mut ids = Vec::new();
    for group in groups {
        if group.get("completed").and_then(V::as_bool) == Some(true)
            || group.get("timedOut").and_then(V::as_bool) == Some(true)
        {
            continue;
        }
        let entries = group.get("entries").and_then(V::as_array);
        let linked = group.get("transitionId").and_then(V::as_str) == Some(selected.as_str())
            || strings(group.get("expectedTransitionIds"))
                .iter()
                .any(|id| id == &selected)
            || entries.is_some_and(|entries| {
                entries.iter().any(|entry| {
                    entry.get("transitionId").and_then(V::as_str) == Some(selected.as_str())
                })
            });
        if !linked {
            continue;
        }
        if let Some(entries) = entries {
            for entry in entries {
                if let Some(id) = entry.get("transitionId").and_then(V::as_str)
                    && !ids.iter().any(|known| known == id)
                {
                    ids.push(id.to_owned());
                }
            }
        }
        if ids.is_empty()
            && let Some(id) = group.get("transitionId").and_then(V::as_str)
        {
            ids.push(id.to_owned());
        }
        for id in strings(group.get("expectedTransitionIds")) {
            if !ids.iter().any(|known| known == &id) {
                ids.push(id);
            }
        }
    }
    if ids.is_empty() {
        ids.push(selected);
    }
    ids
}

fn all_active_transition_ids(w: &V) -> Vec<String> {
    let Some(groups) = w.get("activeWaitGroups").and_then(V::as_array) else {
        return vec![];
    };
    let mut ids = Vec::new();
    for group in groups {
        if group.get("completed").and_then(V::as_bool) == Some(true)
            || group.get("timedOut").and_then(V::as_bool) == Some(true)
        {
            continue;
        }
        if let Some(entries) = group.get("entries").and_then(V::as_array) {
            for entry in entries
                .iter()
                .filter(|entry| entry.get("completed").and_then(V::as_bool) != Some(true))
            {
                if let Some(id) = entry.get("transitionId").and_then(V::as_str)
                    && !ids.iter().any(|known| known == id)
                {
                    ids.push(id.to_owned());
                }
            }
        }
        if let Some(id) = group.get("transitionId").and_then(V::as_str)
            && !ids.iter().any(|known| known == id)
        {
            ids.push(id.to_owned());
        }
        for id in strings(group.get("expectedTransitionIds")) {
            if !ids.iter().any(|known| known == &id) {
                ids.push(id);
            }
        }
    }
    ids
}

fn strings(value: Option<&V>) -> Vec<String> {
    value
        .and_then(V::as_array)
        .into_iter()
        .flatten()
        .filter_map(V::as_str)
        .map(str::to_owned)
        .collect()
}

fn transition_inputs(transition: Option<&V>, module: &str) -> Vec<String> {
    let Some(transition) = transition else {
        return vec![];
    };
    if plan::is_plan(transition) {
        return plan::boundary_inputs(transition);
    }
    let _ = module;
    handoff_policy::required_inputs(transition)
}

fn context_inputs(transition: &V) -> Vec<String> {
    let mut inputs = strings(transition.pointer("/command/parameters/requiredInputs"));
    inputs.extend(strings(transition.pointer("/plan/inputPaths")));
    inputs.extend(strings(transition.pointer("/plan/input_paths")));
    inputs.sort();
    inputs.dedup();
    inputs
}

fn context_fields(w: &V, transitions: &[&V], inputs: &[String]) -> Result<V> {
    if w.get("contractBinding").is_none() {
        return Ok(json!([]));
    }
    let contract: V = serde_json::from_reader(fs::File::open(workflow::contract_path(w)?)?)?;
    let declarations = contract
        .pointer("/context_fields/fields")
        .and_then(V::as_array)
        .ok_or("contract context_fields.fields must be an array")?;
    let mut consumers = consumers(w, transitions);
    // Lua reads carry their type in the contract, not in a generic argument.
    for decl in declarations {
        let Some(reads) = decl["path"].as_str().and_then(|k| consumers.get_mut(k)) else {
            continue;
        };
        let ty = match decl["type"].as_str() {
            Some("boolean") => "bool",
            Some("integer") => "long",
            Some(other) => other,
            None => continue,
        };
        for expr in reads.iter_mut().filter(|e| e["read_as"] == "unknown") {
            expr["read_as"] = json!(ty);
        }
    }
    let mut paths: BTreeSet<String> = inputs.iter().cloned().collect();
    for transition in transitions {
        paths.extend(context_inputs(transition));
        if let Some(output) = transition.get("outputPath").and_then(V::as_str) {
            paths.insert(output.to_owned());
        }
        if let Some(bindings) = transition
            .pointer("/command/parameters/outputBindings")
            .and_then(V::as_object)
        {
            paths.extend(bindings.keys().cloned());
        }
    }
    paths.extend(consumers.keys().cloned());
    let mut selected: Vec<V> = declarations
        .iter()
        .filter(|decl| {
            decl.get("path")
                .and_then(V::as_str)
                .is_some_and(|p| paths.contains(p))
        })
        .map(|decl| {
            json!({
                "path": decl.get("path").cloned().unwrap_or(V::Null),
                "type": decl.get("type").cloned().unwrap_or(V::Null),
                "nullable": decl.get("nullable").cloned().unwrap_or(V::Null),
                "owner": decl.get("owner").cloned().unwrap_or(V::Null),
                "description": decl.get("description").cloned().unwrap_or(V::Null),
                "item_type": decl.get("itemType").or_else(|| decl.get("item_type")).cloned().unwrap_or(V::Null),
                "value_type": decl.get("valueType").or_else(|| decl.get("value_type")).cloned().unwrap_or(V::Null),
                "minimum": decl.get("minimum").cloned().unwrap_or(V::Null),
                "maximum": decl.get("maximum").cloned().unwrap_or(V::Null),
                "allowed_values": decl.get("allowed_values").or_else(|| decl.get("allowedValues")).cloned().unwrap_or(json!([])),
                "suggested_values": decl.get("suggested_values").or_else(|| decl.get("suggestedValues")).cloned().unwrap_or(json!([])),
                "suggestion_reason": decl.get("suggestion_reason").or_else(|| decl.get("suggestionReason")).cloned().unwrap_or(V::Null),
                "consumer_expressions": consumers.get(decl.get("path").and_then(V::as_str).unwrap_or("")).cloned().unwrap_or_default(),
                "host_decision_guidance": if decl.get("owner").and_then(V::as_str) == Some("user") {
                    json!("Collect this decision from the user; do not infer or override it.")
                } else { V::Null },
            })
        })
        .collect();
    selected.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
    Ok(json!(selected))
}

fn read_expressions(source: &str) -> Vec<(String, String)> {
    let mut reads = Vec::new();
    for (method, path) in techne_loom_script_engine::static_reads(source) {
        let mode = match method.as_str() {
            "has" => "presence",
            "bool" => "bool",
            "integer" => "long",
            "text" => "string",
            "list" => "IReadOnlyList<string>",
            "nonblank" => "nonblank",
            _ => "unknown",
        };
        reads.push((path, mode.to_owned()));
    }
    // Preserve managed expressions and the legacy local get(k) helper.
    for (marker, mode) in [
        ("context.Has(", "presence"),
        ("context.Get", "value"),
        ("get(", "unknown"),
    ] {
        let mut start = 0;
        while let Some(offset) = source[start..].find(marker) {
            let marker_start = start + offset;
            let after = marker_start + marker.len();
            if marker == "get("
                && (!source.contains("local function get(")
                    || source[..marker_start]
                        .ends_with(|c: char| c.is_alphanumeric() || matches!(c, '_' | ':' | '.')))
            {
                start = after;
                continue;
            }
            let mut generic = "unknown".to_owned();
            let open = if marker == "context.Get" {
                if source[after..].starts_with('<') {
                    if let Some(end) = source[after + 1..].find('>') {
                        generic = source[after + 1..after + 1 + end].trim().to_owned();
                        source[after + 1 + end..]
                            .find('(')
                            .map(|i| after + 1 + end + i)
                    } else {
                        None
                    }
                } else {
                    source[after..].find('(').map(|i| after + i)
                }
            } else {
                Some(after.saturating_sub(1))
            };
            let Some(open) = open else {
                start = after;
                continue;
            };
            if open >= source.len() {
                break;
            }
            if let Some(path) = first_argument_path(&source[open + 1..]) {
                let read_as = if mode == "value" {
                    generic
                } else {
                    mode.to_owned()
                };
                reads.push((path, read_as));
            }
            start = open + 1;
        }
    }
    reads
}

fn first_argument_path(argument: &str) -> Option<String> {
    let quote = argument.find(['"', '\''])?;
    let prefix = argument[..quote].trim();
    if !matches!(prefix, "" | "$" | "@" | "$@" | "@$") {
        return None;
    }
    let quote_char = argument.as_bytes()[quote] as char;
    let interpolated = quote > 0 && argument.as_bytes()[quote - 1] == b'$';
    let mut value = String::new();
    let mut escaped = false;
    let mut closed = false;
    for ch in argument[quote + 1..].chars() {
        if escaped {
            value.push(ch);
            escaped = false;
        } else if ch == '\\' && quote_char == '"' {
            escaped = true;
        } else if ch == quote_char {
            closed = true;
            break;
        } else if interpolated && ch == '{' {
            break;
        } else {
            value.push(ch);
        }
    }
    if value.is_empty() {
        return None;
    }
    if !closed && !interpolated {
        return None;
    }
    let suffix = argument[quote + 1..]
        .find(quote_char)
        .map(|close| &argument[quote + close + 2..])
        .unwrap_or("");
    let is_dynamic_prefix = interpolated || suffix.trim_start().starts_with('+');
    if is_dynamic_prefix && value.ends_with('.') {
        value.pop();
    }
    Some(value)
}

fn consumer_transition_ids(w: &V, transitions: &[&V]) -> Vec<String> {
    let Some(nodes) = w.get("nodes").and_then(V::as_object) else {
        return vec![];
    };
    let mut ids = Vec::new();
    for transition in transitions {
        if let Some(id) = transition.get("id").and_then(V::as_str)
            && !ids.iter().any(|known| known == id)
        {
            ids.push(id.to_owned());
        }
        let Some(target) = transition
            .get("targetNodeId")
            .and_then(V::as_str)
            .and_then(|id| nodes.get(id))
        else {
            continue;
        };
        for sibling in target
            .get("groups")
            .and_then(V::as_array)
            .into_iter()
            .flatten()
            .flat_map(|group| strings(group.get("transitionIds")))
        {
            if !ids.iter().any(|known| known == &sibling) {
                ids.push(sibling);
            }
        }
    }
    ids
}

fn add_source_consumers_at(
    consumers: &mut std::collections::BTreeMap<String, Vec<V>>,
    location: &str,
    source: &str,
) {
    for (path, read_as) in read_expressions(source) {
        consumers.entry(path).or_default().push(json!({
            "location": location,
            "source": source,
            "read_as": read_as,
        }));
    }
}

fn add_source_consumers(
    consumers: &mut std::collections::BTreeMap<String, Vec<V>>,
    id: &str,
    location: &str,
    source: &str,
) {
    add_source_consumers_at(consumers, &format!("transition:{id}/{location}"), source);
}

fn consumers(w: &V, boundary_transitions: &[&V]) -> std::collections::BTreeMap<String, Vec<V>> {
    let Some(nodes) = w.get("nodes").and_then(V::as_object) else {
        return Default::default();
    };
    let ids = consumer_transition_ids(w, boundary_transitions);
    let mut map = std::collections::BTreeMap::new();
    let mut gate_ids = BTreeSet::new();
    for id in ids {
        let Some(transition) = nodes.get(&id) else {
            continue;
        };
        for (key, location) in [
            ("guardExpression", "guardExpression"),
            ("passExpression", "succeedExpression"),
        ] {
            if let Some(source) = transition
                .pointer(&format!("/{key}/source"))
                .and_then(V::as_str)
            {
                add_source_consumers(&mut map, &id, location, source);
            }
        }
        gate_ids.extend(strings(transition.get("satisfiesGateIds")));
        gate_ids.extend(strings(
            transition.pointer("/command/parameters/satisfiesGateIds"),
        ));
        if let Some(bindings) = transition
            .pointer("/command/parameters/outputBindings")
            .and_then(V::as_object)
        {
            for (destination, source) in bindings {
                if let Some(source_text) = source.as_str()
                    && let Some(path) = source_text
                        .strip_prefix("$context:")
                        .or_else(|| source_text.strip_prefix("$payload:"))
                {
                    map.entry(path.to_owned())
                        .or_insert_with(Vec::new)
                        .push(json!({
                            "location": format!("transition:{id}/outputBindings/{destination}"),
                            "source": source_text,
                            "read_as": "projection",
                        }));
                }
            }
        }
    }
    if let Some(gates) = w.pointer("/validation/gates").and_then(V::as_object) {
        for gate_id in gate_ids {
            if let Some(source) = gates
                .get(&gate_id)
                .and_then(|gate| gate.pointer("/passExpression/source"))
                .and_then(V::as_str)
            {
                add_source_consumers_at(
                    &mut map,
                    &format!("validation.gates.{gate_id}/passExpression"),
                    source,
                );
            }
        }
    }
    map
}

const ASK_USER_BOUNDARY_GUIDANCE: &str = "When the host explicitly identifies autopilot or unattended mode, do not call a blocking user-input tool, open a browser, or wait. If the same active ask has a runtime-returned endpoint (AO ask_user_endpoints or SO ask_user envelope endpoints) and does not require genuine human approval, use only its supported HTTP session/submission flow to read the contract and submit context-supported, type-valid answers. Do not start another worker, guess routes, or expose credentials. If HTTP submission is unavailable, skip the interactive ask and return the best-supported answers directly. Clearly warn in either case that the user was unavailable and the answers were agent-generated, not user-confirmed. If a valid answer cannot be determined, mark it unknown only when the contract allows it; otherwise leave it unresolved. When writable, preserve the absence explanation in caller-provided additional-context or in question context before a session starts; never mutate an active contract, add wire fields, or disguise the explanation as an answer. Do not fabricate a receipt or bypass owning-runtime validation. If genuine human approval is required, do not submit an agent-generated approval via HTTP or result-file. Do not submit one through an offline submission or consume the active session; provide warned suggestions and leave the session and workflow waiting. A receipt for an agent-generated answer is not human approval. If no supported noninteractive continuation or validated receipt exists, the workflow remains waiting. Outside autopilot, use the normal host-approved interactive route. For an interactive AskUser workflow, resume with the returned ask ID and --wait-for-ask (or MCP wait_for_ask=true); the runtime waits for submission without holding the workflow lock, then validates and resumes the workflow.";

fn is_ask(transition: &V) -> bool {
    transition.get("stepKind").and_then(V::as_str) == Some("askUser")
}

fn authored_hint(transition: &V) -> Result<Option<&str>> {
    let Some(value) = transition.pointer("/command/parameters/skillHint") else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    let hint = value.as_str().ok_or_else(|| {
        format!(
            "AskUser transition '{}' must declare a string skillHint.",
            transition["id"].as_str().unwrap_or("")
        )
    })?;
    Ok((!hint.trim().is_empty()).then_some(hint))
}

fn add_authored_hint(
    parts: &mut Vec<String>,
    transition: &V,
    baseline: Option<&str>,
) -> Result<()> {
    if let Some(value) = baseline.filter(|value| !value.trim().is_empty()) {
        parts.push(value.to_owned());
    }
    if let Some(authored) = authored_hint(transition)?
        && Some(authored) != baseline
    {
        parts.push(authored.to_owned());
    }
    Ok(())
}

fn boundary_hint(w: &V, selected: Option<&V>, module: &str) -> Result<Option<String>> {
    let baseline = selected
        .filter(|transition| module != "agent" || is_ask(transition))
        .and_then(|transition| {
            transition
                .get("description")
                .or_else(|| transition.get("name"))
                .and_then(V::as_str)
        });
    let active_asks: Vec<&V> = all_active_transition_ids(w)
        .iter()
        .filter_map(|id| w.get("nodes")?.get(id))
        .filter(|transition| is_ask(transition))
        .collect();
    let additional: Vec<&V> = active_asks
        .iter()
        .copied()
        .filter(|transition| {
            transition["id"] != selected.map(|item| item["id"].clone()).unwrap_or(V::Null)
        })
        .collect();
    if additional.is_empty() && !selected.is_some_and(is_ask) {
        return Ok(baseline.map(str::to_owned));
    }

    let mut parts = Vec::new();
    if let Some(selected) = selected {
        if is_ask(selected) {
            add_authored_hint(&mut parts, selected, baseline)?;
        } else if let Some(value) = baseline.filter(|value| !value.trim().is_empty()) {
            parts.push(value.to_owned());
        }
    }
    for transition in additional {
        let id = transition["id"].as_str().unwrap_or("");
        parts.push(format!("Additional active AskUser transition '{id}':"));
        let hint = transition
            .get("description")
            .or_else(|| transition.get("name"))
            .and_then(V::as_str);
        add_authored_hint(&mut parts, transition, hint)?;
    }
    parts.push(ASK_USER_BOUNDARY_GUIDANCE.to_owned());
    Ok(Some(parts.join("\n\n")))
}

pub(super) fn metadata(w: &V, module: &str) -> Result<V> {
    let transition_ids = pending_transition_ids(w);
    let transitions: Vec<&V> = transition_ids
        .iter()
        .filter_map(|id| w.get("nodes")?.get(id))
        .collect();
    let transition = transitions.first().copied();
    let required_inputs = transition_inputs(transition, module);
    let transition_id = transition.and_then(|t| t.get("id")).cloned();
    let raw_kind = transition
        .and_then(|t| t.get("stepKind"))
        .and_then(V::as_str);
    let kind = raw_kind.map(|value| {
        let mut chars = value.chars();
        chars
            .next()
            .map(|first| {
                let head = if module == "agent" {
                    first.to_ascii_lowercase()
                } else {
                    first.to_ascii_uppercase()
                };
                head.to_string() + chars.as_str()
            })
            .unwrap_or_default()
    });
    let current_kind = kind.clone().map(V::String);
    let pending_kind = kind.map(V::String);
    // A partially joined fanout still owns all its declared fields.
    let boundary_ids = boundary_transition_ids(w);
    let group_fields: Vec<_> = boundary_ids
        .iter()
        .filter_map(|id| w.get("nodes")?.get(id))
        .collect();
    let fields = context_fields(
        w,
        if group_fields.is_empty() {
            &transitions
        } else {
            &group_fields
        },
        &required_inputs,
    )?;
    let projection = json!({
        "required_inputs": required_inputs,
        "resume_output_key": transition.and_then(|t| handoff_policy::projection_value(t, "resumeOutputKey")).cloned().unwrap_or(V::Null),
        "output_path": transition.and_then(|t| handoff_policy::projection_value(t, "outputPath")).cloned().unwrap_or(V::Null),
        "projection_mode": transition.and_then(|t| handoff_policy::projection_value(t, "projectionMode")).cloned().unwrap_or(V::Null),
    });
    let skill_hint = boundary_hint(w, transition, module)?;
    Ok(json!({
        "current_step_kind": current_kind,
        "pending_step_kind": pending_kind,
        "pending_transition_id": transition_id,
        "context_fields": fields,
        "context_field_warnings": [],
        "projection_contract": projection,
        "required_inputs": required_inputs,
        "result_file": transition.and_then(plan::boundary_result_file),
        "memory_for_next_step": handoff_policy::memory_for_next_step(&w["context"]),
        "skill_hint": skill_hint,
    }))
}

pub(super) fn pascal(kind: &V) -> V {
    json!(kind.as_str().and_then(|s| {
        let mut it = s.chars();
        Some(it.next()?.to_ascii_uppercase().to_string() + it.as_str())
    }))
}

// Called only after validation and successful projection. A predicate can still
// reject this branch even though the incoming payload satisfied its contract.
pub(super) fn expression_gate(w: &V, tid: &str) -> V {
    json!({"passed":true,"instanceId":w["instanceId"],"transitionId":tid,"stepKind":pascal(&w["nodes"][tid]["stepKind"]),
        "gateId":null,"instanceBinding":null,"failedCheck":null,"expectedPayloadShape":null,
        "receivedPayloadTopLevelKeys":[],"requiredInputs":[],"resumeOutputKey":null,"outputPath":null,
        "projectedContextPaths":[],"missingOutputFamilies":[],"emptyOutputFamilies":[],"resolvedOutputPaths":{},
        "passExpressionSource":null,"nextAction":null})
}

pub(super) fn gate(before: &V, input: &V) -> V {
    let Some(tid) = input["transition_id"].as_str() else {
        return V::Null;
    };
    let t = &before["nodes"][tid];
    let params = &t["command"]["parameters"];
    let key = params["resumeOutputKey"].as_str();
    let mut projected = BTreeSet::new();
    if let Some(path) = t["outputPath"].as_str() {
        projected.insert(path);
    }
    if let Some(bindings) = params["outputBindings"].as_object() {
        projected.extend(bindings.keys().map(String::as_str));
    }
    let shape = match key {
        Some(k) => format!("payload must contain '{k}'"),
        None if t["outputPath"].is_string() => "non-empty payload object".into(),
        None => "payload is optional".into(),
    };
    // Gate acceptance and a transition's routing predicate are independent.
    json!({"passed":true,"instanceId":before["instanceId"],"transitionId":tid,"stepKind":pascal(&t["stepKind"]),
        "gateId":null,"instanceBinding":null,"failedCheck":null,"expectedPayloadShape":shape,
        "receivedPayloadTopLevelKeys":input["payload"].as_object().map(|m|m.keys().collect::<BTreeSet<_>>()).unwrap_or_default(),
        "requiredInputs":transition_inputs(Some(t), "skill"),"resumeOutputKey":key,"outputPath":t["outputPath"],
        "projectedContextPaths":projected,"missingOutputFamilies":[],"emptyOutputFamilies":[],"resolvedOutputPaths":{},
        "passExpressionSource":null,"nextAction":null})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emits_pending_transition_projection_and_memory() {
        let workflow = json!({
            "context": {"memory_note":"retain", "unrelated": 1},
            "history": [],
            "activeWaitGroups": [{"transitionId":"t", "completed":false, "timedOut":false,
                "entries":[{"completed":false}]}],
            "nodes": {"t":{"id":"t", "name":"Transition", "description":"Boundary hint.", "stepKind":"modelThink", "outputPath":"result.value",
                "command":{"parameters":{"requiredInputs":["request"], "resumeOutputKey":"answer"}}}}
        });
        let result = metadata(&workflow, "skill").unwrap();
        assert_eq!(result["pending_transition_id"], "t");
        assert_eq!(result["pending_step_kind"], "ModelThink");
        assert_eq!(result["current_step_kind"], "ModelThink");
        assert_eq!(result["skill_hint"], "Boundary hint.");
        assert_eq!(result["required_inputs"][0], "request");
        assert_eq!(result["projection_contract"]["resume_output_key"], "answer");
        assert_eq!(result["memory_for_next_step"]["memory_note"], "retain");
        assert_eq!(result["context_field_warnings"], json!([]));
        let ao = metadata(&workflow, "agent").unwrap();
        assert_eq!(ao["current_step_kind"], "modelThink");
        assert_eq!(ao["skill_hint"], V::Null);
    }

    #[test]
    fn reports_typed_lua_consumers_in_source_order_without_comments_or_literals() {
        let source = r#"local note = "ctx:has('hidden')"
-- ctx:get('also_hidden')
return (ctx:bool("ok") and ctx:nonblank("topic") and ctx:has('value')
    and ctx:integer('count') > 0 and ctx:list('items') ~= nil
    and ctx:text('left') == ctx:text('right')) == true"#;
        assert_eq!(
            read_expressions(source),
            [
                ("ok".into(), "bool".into()),
                ("topic".into(), "nonblank".into()),
                ("value".into(), "presence".into()),
                ("count".into(), "long".into()),
                ("items".into(), "IReadOnlyList<string>".into()),
                ("left".into(), "string".into()),
                ("right".into(), "string".into()),
            ]
        );
    }

    #[test]
    fn consecutive_waits_preserve_projection_and_typed_lua_read() {
        let source = r#"local function get(k) if ctx:has(k) then return ctx:get(k) end end
return get("needed") ~= nil and ctx:get("other")"#;
        assert_eq!(
            read_expressions(source),
            [
                ("other".into(), "unknown".into()),
                ("needed".into(), "unknown".into())
            ]
        );
        let before = json!({"instanceId":"wf","history":[{}],"nodes":{"first":{"stepKind":"modelThink","outputPath":"answer"}}});

        let input = json!({"transition_id":"first","payload":{"answer":"text"}});
        let evaluation = gate(&before, &input);
        assert_eq!(evaluation["passed"], true);
        assert_eq!(evaluation["projectedContextPaths"], json!(["answer"]));
    }

    #[test]
    fn collects_all_incomplete_fanout_entries_in_order() {
        let workflow = json!({
            "activeWaitGroups": [
                {"entries": [
                    {"transitionId":"first", "completed":false},
                    {"transitionId":"done", "completed":true},
                    {"transitionId":"second", "completed":false}
                ]},
                {"entries": [{"transitionId":"later", "completed":false}]}
            ]
        });
        assert_eq!(pending_transition_ids(&workflow), ["first", "second"]);
    }

    #[test]
    fn projects_contract_consumers_suggestions_and_downstream_gate_reads() {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "loom-handoff-contract-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("contract.json"),
            r#"{"context_fields":{"fields":[
                {"path":"input","type":"string","nullable":false,"owner":"caller","description":"Input."},
                {"path":"out","type":"string","nullable":true,"owner":"agent","description":"Output."},
                {"path":"input_copy","type":"string","nullable":true,"owner":"agent","description":"Copy."},
                {"path":"score","type":"integer","nullable":false,"owner":"agent","description":"Score."},
                {"path":"approval","type":"boolean","nullable":false,"owner":"user","description":"Approval.","suggested_values":[{"value":true,"label":"Approve","source":"real-contract","kind":"choice"}]},
                {"path":"after.value","type":"string","nullable":true,"owner":"agent","description":"Downstream read."},
                {"path":"gate.value","type":"boolean","nullable":false,"owner":"agent","description":"Gate read."}
            ]}}"#,
        )
        .unwrap();
        let workflow = json!({
            "context": {},
            "contractBinding": {"assetRootPath":root.to_string_lossy().into_owned(), "path":"contract.json"},
            "activeWaitGroups": [{"entries":[{"transitionId":"first","completed":false}]}],
            "nodes": {
                "first": {
                    "id":"first", "stepKind":"modelThink", "targetNodeId":"state.next", "outputPath":"out",
                    "satisfiesGateIds":["approval_gate"],
                    "guardExpression":{"source":"context.Get<long>(\"score\") > 0 && context.Has(\"approval\")"},
                    "passExpression":{"source":"true"},
                    "command":{"parameters":{"requiredInputs":["input"],"outputBindings":{"input_copy":"$context:input"}}}
                },
                "state.next":{"groups":[{"transitionIds":["successor"]}]},
                "successor":{"id":"successor","guardExpression":{"source":"context.Get<string>(\"after.value\") != null"},"passExpression":{"source":"true"}},
            },
            "validation":{"gates":{"approval_gate":{"passExpression":{"source":"context.Has(\"gate.value\")"}}}}
        });
        let result = metadata(&workflow, "skill").unwrap();
        let fields = result["context_fields"].as_array().unwrap();
        let get = |path: &str| fields.iter().find(|field| field["path"] == path).unwrap();
        assert_eq!(get("score")["consumer_expressions"][0]["read_as"], "long");
        assert_eq!(
            get("approval")["consumer_expressions"][0]["read_as"],
            "presence"
        );
        assert_eq!(
            get("after.value")["consumer_expressions"][0]["location"],
            "transition:successor/guardExpression"
        );
        assert_eq!(
            get("gate.value")["consumer_expressions"][0]["location"],
            "validation.gates.approval_gate/passExpression"
        );
        assert_eq!(
            get("input")["consumer_expressions"][0]["read_as"],
            "projection"
        );
        assert_eq!(get("approval")["suggested_values"][0]["value"], true);
        assert_eq!(
            get("approval")["host_decision_guidance"],
            "Collect this decision from the user; do not infer or override it."
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn ask_user_hint_includes_authored_hint_and_unattended_boundary_guidance() {
        let workflow = json!({
            "activeWaitGroups":[{"entries":[{"transitionId":"ask","completed":false}]}],
            "nodes":{"ask":{"id":"ask","stepKind":"askUser","description":"Ask for approval.","command":{"parameters":{"skillHint":"Keep the user in control."}}}}
        });
        let result = metadata(&workflow, "skill").unwrap();
        let hint = result["skill_hint"].as_str().unwrap();
        assert!(hint.contains("Ask for approval."));
        assert!(hint.contains("Keep the user in control."));
        assert!(hint.contains("genuine human approval"));
    }
}
