//! Compile admission and the audit must use the same first-arrival proof.
use super::*;
use serde_json::json;

pub(super) struct Flow<'a> {
    pub(super) live: BTreeMap<&'a str, Evidence<'a>>,
    pub(super) gates: BTreeMap<&'a str, Facts<'a>>,
    issues: Vec<V>,
}

pub(super) fn published(node: &V) -> impl Iterator<Item = &str> {
    bound(node, "publishesOutputFamilies").chain(bound(node, "publishesBlockedOutputFamilies"))
}

impl Flow<'_> {
    pub(super) fn check(&self) -> Result<()> {
        if let Some(first) = self.issues.first() {
            return Err(format!(
                "Dataflow validation failed: {}",
                first["reason"].as_str().unwrap_or_default()
            )
            .into());
        }
        Ok(())
    }
}

fn issue(id: Option<&str>, gate: Option<&str>, family: &str, kind: &str, reason: String) -> V {
    json!({"transitionId":id,"gateId":gate,"outputFamily":family,"emitterKind":kind,"reason":reason})
}

fn check_lists(v: &V, fields: &[&str]) -> Result<()> {
    for &key in fields {
        if !v[key].is_null()
            && !v[key].as_array().is_some_and(|items| {
                items
                    .iter()
                    .all(|item| item.as_str().is_some_and(|s| !s.trim().is_empty()))
            })
        {
            return Err(format!(
                "Dataflow validation failed: {key} must be an array of nonblank strings"
            )
            .into());
        }
    }
    Ok(())
}

pub(super) fn analyze(w: &V) -> Result<Flow<'_>> {
    let live = reachable(w)?;
    let gates = gate_families(w);
    let definitions = &w["validation"]["gates"];
    if !definitions.is_null() && !definitions.is_object() {
        return Err("Dataflow validation failed: validation.gates must be an object".into());
    }
    for gate in gates.keys() {
        if !definitions[gate].is_object() {
            return Err(format!("Dataflow validation failed: invalid gate {gate}").into());
        }
        check_lists(
            &definitions[gate],
            &[
                "requiredOutputFamilies",
                "requiredMachineReadableOutputFamilies",
                "requiredHumanReviewableOutputFamilies",
            ],
        )?;
    }
    let mut issues = Vec::new();
    let mut checked = Facts::new();
    for (&id, evidence) in &live {
        let node = &w["nodes"][id];
        for v in [node, &node["command"]["parameters"]] {
            check_lists(
                v,
                &[
                    "publishesOutputFamilies",
                    "publishesBlockedOutputFamilies",
                    "satisfiesGateIds",
                ],
            )?;
        }
        let kind = emitter(node);
        // A publication is a write on this very transition. A gate reads
        // the post-transition snapshot, including guaranteed predecessors.
        for family in published(node).collect::<Facts>() {
            if !evidence.produced.contains(family) {
                issues.push(issue(Some(id),None,family,kind,format!("{id}: {family} has no reachable concrete producer on this transition ({kind})")));
            }
        }
        for gate in bound(node, "satisfiesGateIds").collect::<Facts>() {
            checked.insert(gate);
            let Some(required) = gates.get(gate) else {
                issues.push(issue(
                    Some(id),
                    Some(gate),
                    "",
                    kind,
                    format!("unknown gate {gate} on {id}"),
                ));
                continue;
            };
            for &family in required.difference(&evidence.available) {
                issues.push(issue(Some(id),Some(gate),family,kind,
                    format!("gate {gate} on {id}: {family} has no guaranteed concrete producer on every incoming path")));
            }
        }
    }
    for (&gate, required) in &gates {
        if !checked.contains(gate) {
            for family in required {
                issues.push(issue(
                    None,
                    Some(gate),
                    family,
                    "unknown",
                    format!("gate {gate} has no reachable concrete producer for {family}"),
                ));
            }
        }
    }
    Ok(Flow {
        live,
        gates,
        issues,
    })
}

pub(crate) fn dataflow_report(w: &V, instance: &str) -> V {
    let Flow {
        live,
        gates,
        issues,
    } = analyze(w).unwrap_or_else(|err| Flow {
        live: BTreeMap::new(),
        gates: gate_families(w),
        issues: vec![issue(None, None, "", "unknown", err.to_string())],
    });
    let mut rows = Vec::new();
    for (id, node) in w["nodes"].as_object().into_iter().flatten() {
        if node["$kind"] == "state"
            || !(node.get("targetNodeId").is_some() || node["$kind"] == "command")
        {
            continue;
        }
        let p = &node["command"]["parameters"];
        let inputs: Facts = strings(p, "requiredInputs")
            .chain(strings(node, "inputPaths"))
            .collect();
        let payload: Facts = inputs
            .iter()
            .copied()
            .chain(p["resumeOutputKey"].as_str())
            .collect();
        let routes: Facts = bound(node, "terminalRoutes")
            .chain(bound(node, "blockedRoutes"))
            .chain(strings(node, "routeNames"))
            .collect();
        let update_keys: Facts = updates(node)
            .into_iter()
            .flatten()
            .map(|(key, _)| key.as_str())
            .collect();
        let unresolved: Facts = issues
            .iter()
            .filter(|i| i["transitionId"] == *id)
            .filter_map(|i| i["outputFamily"].as_str())
            .filter(|s| !s.is_empty())
            .collect();
        let produced = live.get(id.as_str()).map(|e| &e.produced);
        let mut families = published(node).collect::<Facts>();
        if families.is_empty() {
            families.extend(strings(node, "outputFamilies"));
        }
        let mut satisfied = bound(node, "satisfiesGateIds").collect::<Facts>();
        if satisfied.is_empty() {
            satisfied.extend(strings(node, "satisfiedGateIds"));
        }
        rows.push(json!({
            "transitionId":id, "stepKind":node["stepKind"],"inputPaths":inputs,"payloadPaths":payload,
            "resumeOutputKey":p["resumeOutputKey"],"outputPath":node["outputPath"],"projectionMode":p["projectionMode"],
            "outputBindings":p["outputBindings"].as_object().cloned().unwrap_or_default(),
            "producedContextPaths":produced.cloned().unwrap_or_default(),
            "publishedOutputFamilies":families, "satisfiedGateIds":satisfied, "routeNames":routes,
            "unresolvedOutputFamilies":unresolved,"emitterKind":emitter(node),"updatesKeys":update_keys,
            "toolName":node["command"]["name"]
        }));
    }
    json!({"instanceId":instance,"transitions":rows,"gateRequiredOutputFamilies":gates,"isResolved":issues.is_empty(),"issues":issues})
}
