//! Authoring only. Apply an explicit reviewer's exact predicate replacements.
//! Never evaluate foreign source or change the binding of a live instance.
use super::*;
use std::collections::BTreeSet;

fn migrate(graph: &mut V, binding: &str, review: &V) -> Result<V> {
    let translator = field(review, "translator")?;
    let reviewer = field(review, "reviewer")?;
    let replacements = review["expressions"]
        .as_object()
        .ok_or("missing reviewed expressions")?;
    let source_binding = if binding == "rust-so" {
        "dotnet-so"
    } else {
        "dotnet-ao"
    };
    let lang = &graph["expressionBinding"];
    if graph["runtimeBinding"] != source_binding
        || lang["language"] != "csharp"
        || lang["languageVersion"] != "12"
        || lang["contractId"] != "loom.expression.csharp"
        || lang["contractVersion"] != "1"
    {
        return Err("expected a .NET C# 12 workflow for this module".into());
    }
    let version = field(graph, "runtimeVersion")?.to_owned();
    if graph["status"] != "readyToStart"
        || graph["version"] != 0
        || graph["currentNodeId"] != graph["startNodeId"]
        || ["activeWaitGroups", "history", "fanoutCancellationSignals"]
            .iter()
            .any(|k| {
                graph
                    .get(k)
                    .is_some_and(|v| v.as_array().is_none_or(|a| !a.is_empty()))
            })
        || [
            "lastError",
            "lastGateEvaluation",
            "pendingWait",
            "pendingWaits",
        ]
        .iter()
        .any(|k| !graph[k].is_null())
    {
        return Err(
            "migration requires an unstarted source workflow without execution state".into(),
        );
    }
    let mut used = BTreeSet::new();
    let mut evidence = vec![];
    let mut replace_predicate = |predicate: &mut V, location: String| -> Result<()> {
        let original = field(predicate, "source")?.to_string();
        let lua = replacements
            .get(&original)
            .and_then(V::as_str)
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| format!("missing reviewed Lua translation for {location}"))?;
        compile_source(lua.as_bytes()).map_err(|e| format!("{location}: {e}"))?;
        evidence.push(
            json!({"location":location,"original":original,"translated":lua,"compile":"succeeded"}),
        );
        used.insert(original);
        predicate["source"] = json!(lua);
        Ok(())
    };
    for (id, node) in graph["nodes"].as_object_mut().ok_or("missing nodes")? {
        if node["$kind"] == "state" {
            continue;
        }
        for key in ["guardExpression", "passExpression"] {
            replace_predicate(&mut node[key], format!("nodes[{id}].{key}"))?;
        }
    }
    if let Some(gates) = graph.pointer_mut("/validation/gates") {
        for (id, gate) in gates.as_object_mut().ok_or("invalid validation gates")? {
            if let Some(predicate) = gate.get_mut("passExpression").filter(|p| !p.is_null()) {
                replace_predicate(predicate, format!("validation.gates[{id}].passExpression"))?;
            }
        }
    }
    if replacements.len() != used.len() {
        return Err("review contains unused expressions; review this exact workflow".into());
    }
    graph["runtimeBinding"] = json!(binding);
    graph["runtimeVersion"] = json!(VERSION);
    graph["expressionBinding"] = json!({"language":"lua","languageVersion":"5.4","contractId":"loom.expression.lua",
        "contractVersion":"1","requiredExpressionCapabilities":[],"compileFeedbackContract":"detailedCompileFeedbackV1"});
    workflow::validate(graph, binding)?;
    Ok(
        json!({"source_binding":source_binding,"source_version":version,"runtime_binding":binding,"runtime_version":VERSION,
        "translator":translator,"reviewer":reviewer,"expressions":evidence,"status":"succeeded"}),
    )
}

pub(super) fn apply(o: &Options, binding: &str) -> Result<V> {
    let original = fs::read(o.get("--input-file")?)?;
    let mut graph: V = serde_json::from_slice(&original)?;
    let review = read(o.get("--bindings-file")?)?;
    let path = std::path::absolute(o.get("--output-file")?)?;
    outside(&path)?;
    let hash = ask::sha256(&original);
    if review.get("source_sha256").is_some_and(|v| v != &hash) {
        return Err("review source_sha256 does not match the original workflow".into());
    }
    let mut receipt = migrate(&mut graph, binding, &review)?;
    workflow::validate_file(&graph, &path)?;
    receipt["source_sha256"] = json!(hash);
    receipt["output_file"] = json!(path);
    save(&path, &graph, true)?;
    Ok(receipt)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn source_graph() -> V {
        let mut w = author::example("dotnet-ao");
        w["expressionBinding"] = json!({"language":"csharp","languageVersion":"12","contractId":"loom.expression.csharp","contractVersion":"1"});
        for key in ["guardExpression", "passExpression"] {
            w["nodes"]["transition.check"][key]["source"] = json!("true");
        }
        w
    }
    #[test]
    fn requires_an_exact_review_including_gate_predicates() {
        let mut w = source_graph();
        w["validation"] = json!({"gates":{"g":{"passExpression":{"source":"false"}}}});
        let mut r =
            json!({"translator":"fixture","reviewer":"test","expressions":{"true":"return true"}});
        assert!(migrate(&mut w.clone(), "rust-ao", &r).is_err());
        r["expressions"]["false"] = json!("syntax !");
        assert!(migrate(&mut w.clone(), "rust-ao", &r).is_err());
        r["expressions"]["false"] = json!("return false");
        let receipt = migrate(&mut w, "rust-ao", &r).unwrap();
        assert_eq!(receipt["expressions"].as_array().unwrap().len(), 3);
        assert_eq!(
            w["validation"]["gates"]["g"]["passExpression"]["source"],
            "return false"
        );
        assert_eq!(w["runtimeBinding"], "rust-ao");
    }
    #[test]
    fn refuses_live_wrong_module_or_stale_reviews() {
        let mut w = source_graph();
        let r =
            json!({"translator":"fixture","reviewer":"test","expressions":{"true":"return true"}});
        assert!(migrate(&mut w.clone(), "rust-so", &r).is_err());
        let mut stale = r.clone();
        stale["expressions"]["false"] = json!("return false");
        assert!(migrate(&mut w.clone(), "rust-ao", &stale).is_err());
        w["history"] = json!([{"id":1}]);
        assert!(migrate(&mut w, "rust-ao", &r).is_err());
    }
}
