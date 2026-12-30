//! Draft-only import and verifier results. Authored Lua has no access to runtime evidence.
use super::*;

pub(super) fn read_draft(path: &str) -> Result<V> {
    let text = fs::read_to_string(path)?;
    let w = fragment::strict::parse(text.trim_start_matches('\u{feff}'))?;
    editable(&w)?;
    let schema: V = serde_json::from_str(include_str!("native/workflow.schema.json"))?;
    for (id, n) in w["nodes"]
        .as_object()
        .ok_or("expected an object at /nodes")?
    {
        let pointer = format!("/nodes/{}", id.replace('~', "~0").replace('/', "~1"));
        let kind = field(n, "$kind")?;
        let fields = schema["nodeFields"][kind]
            .as_array()
            .ok_or_else(|| format!("unknown kind at {pointer}/$kind"))?;
        for key in n.as_object().unwrap().keys() {
            if !fields.iter().any(|k| k == key) && key != "contractRefs" {
                return Err(format!(
                    "unknown draft field at {pointer}/{}",
                    key.replace('~', "~0").replace('/', "~1")
                )
                .into());
            }
        }
        if let Some(groups) = n.get("groups") {
            let allowed = schema["transitionGroupFields"].as_array().unwrap();
            for (index, group) in groups
                .as_array()
                .ok_or_else(|| format!("expected an array at {pointer}/groups"))?
                .iter()
                .enumerate()
            {
                for key in group.as_object().ok_or("expected group")?.keys() {
                    if !allowed.iter().any(|k| k == key) {
                        return Err(format!(
                            "unknown group field at {pointer}/groups/{index}/{}",
                            key.replace('~', "~0").replace('/', "~1")
                        )
                        .into());
                    }
                }
            }
        }
    }
    Ok(w)
}

pub(super) fn editable(w: &V) -> Result<()> {
    if !matches!(field(w, "status")?, "drafting" | "readyToStart")
        || w["currentNodeId"] != w["startNodeId"]
        || [
            "history",
            "activeWaitGroups",
            "fanoutCancellationSignals",
            "executionEvents",
        ]
        .iter()
        .any(|k| {
            w.get(k)
                .is_some_and(|v| v.as_array().is_none_or(|a| !a.is_empty()))
        })
        || ["operationLedger", "lastGateEvaluation", "runtimeProvenance"]
            .iter()
            .any(|k| !w[k].is_null())
        || w["nodes"]
            .as_object()
            .is_some_and(|nodes| nodes.values().any(|n| !n["entranceTime"].is_null()))
    {
        return Err("authoring cannot supply execution state or edit an active workflow".into());
    }
    Ok(())
}

fn counts(cases: &[V]) -> (usize, usize, usize) {
    let skipped = cases.iter().filter(|t| t["skipped"] == true).count();
    let passed = cases
        .iter()
        .filter(|t| t["skipped"] != true && t["passed"] == true)
        .count();
    (passed, cases.len() - passed - skipped, skipped)
}

pub(super) fn report(actual: &V, reference: &V, submitted: &V) -> Result<V> {
    if submitted
        .get("runtimeEvidenceObserved")
        .is_some_and(|v| v != false)
        || submitted
            .get("runtime_evidence_observed")
            .is_some_and(|v| v != false)
    {
        return Err("Lua verifier cannot claim runtime evidence".into());
    }
    let mut cases = submitted["testCases"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let (passes, _, _) = counts(&cases);
    let mut failures = submitted["failures"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let mut check =
        |id: &str, passed: bool| cases.push(json!({"id":id,"passed":passed,"skipped":false}));
    check(
        "verifier.result",
        passes > 0
            && submitted["passed"] == true
            && submitted
                .get("failures")
                .is_none_or(|v| v.as_array().is_some_and(Vec::is_empty)),
    );
    check(
        "serializer.round_trip",
        serde_json::from_slice::<V>(&serde_json::to_vec(actual)?)? == *actual,
    );
    check("model.matches", actual == reference);
    check("runtime.provenance", editable(actual).is_ok());
    for key in [
        "instanceId",
        "startNodeId",
        "currentNodeId",
        "endNodeId",
        "status",
        "runtimeBinding",
        "runtimeVersion",
        "expressionBinding",
        "context",
        "nodes",
    ] {
        check(
            &format!("root.required.{key}"),
            !actual[key].is_null() && actual[key] == reference[key],
        );
    }
    for (id, expected) in reference["nodes"].as_object().ok_or("missing nodes")? {
        let node = &actual["nodes"][id];
        check(
            &format!("nodes.{id}.kind"),
            node["$kind"] == expected["$kind"],
        );
        if let Some(t) = expected["targetNodeId"].as_str() {
            check(
                &format!("graph.target.{id}"),
                node["targetNodeId"] == t && actual["nodes"][t]["$kind"] == "state",
            );
        }
        for key in [
            "guardExpression",
            "passExpression",
            "groups",
            "outputPath",
            "command",
            "publishesOutputFamilies",
        ] {
            if expected.get(key).is_some() {
                check(&format!("nodes.{id}.{key}"), node[key] == expected[key]);
            }
        }
    }
    for key in ["runtime.blocked_route", "runtime.terminal_route"] {
        cases.push(json!({"id":key,"skipped":true,"passed":false}));
    }
    let (passed, failed, skipped) = counts(&cases);
    for case in cases
        .iter()
        .filter(|v| v["passed"] != true && v["skipped"] != true)
    {
        let id = case["id"]
            .as_str()
            .or(case["name"].as_str())
            .unwrap_or("verifier");
        let message = case["message"].as_str().unwrap_or("check failed");
        failures.push(json!(format!("{id}: {message}")));
    }
    Ok(
        json!({"passed":failed==0,"modelMatched":actual==reference,"testCases":cases,"failures":failures,
      "totalChecks":cases.len(),"passedChecks":passed,"failedChecks":failed,"skippedChecks":skipped,"runtimeEvidenceObserved":false}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::governance::tests::governed;
    fn submission() -> V {
        json!({"passed":true,"testCases":[{"id":"one","passed":true}]})
    }
    #[test]
    fn verifier_separates_skipped_runtime_checks_and_recomputes_totals() {
        let w = governed();
        let summary = report(&w, &w, &submission()).unwrap();
        assert_eq!(summary["passed"], true);
        assert!(summary["totalChecks"].as_u64().unwrap() >= 20);
        assert_eq!(summary["failedChecks"], 0);
        assert_eq!(summary["runtimeEvidenceObserved"], false);
        assert_eq!(summary["skippedChecks"], 2);
        assert_eq!(
            counts(&[
                json!({"passed":true}),
                json!({"passed":false}),
                json!({"skipped":true})
            ]),
            (1, 1, 1)
        );
    }
    #[test]
    fn authored_verification_cannot_attest_execution_or_hide_failed_cases() {
        let w = governed();
        for value in [json!(true), json!(1), json!("true")] {
            let mut submit = submission();
            submit["runtimeEvidenceObserved"] = value;
            assert!(report(&w, &w, &submit).is_err());
        }
        for cases in [
            json!([]),
            json!([{"skipped":true}]),
            json!([{"passed":true},{"passed":false}]),
        ] {
            assert_eq!(
                report(&w, &w, &json!({"passed":true,"testCases":cases})).unwrap()["passed"],
                false
            );
        }
    }
    #[test]
    fn verifier_reports_changed_graph_output_and_identity_even_when_script_passes() {
        let reference = governed();
        for (pointer, field) in [
            ("/instanceId", "root.required.instanceId"),
            ("/nodes/write/$kind", "nodes.write.kind"),
            ("/nodes/write/targetNodeId", "graph.target.write"),
            ("/nodes/write/passExpression", "nodes.write.passExpression"),
            ("/nodes/write/command/parameters", "nodes.write.command"),
            (
                "/nodes/write/publishesOutputFamilies",
                "nodes.write.publishesOutputFamilies",
            ),
            ("/nodes/s/groups", "nodes.s.groups"),
        ] {
            let mut actual = reference.clone();
            *actual.pointer_mut(pointer).unwrap() = V::Null;
            let summary = report(&actual, &reference, &submission()).unwrap();
            assert_eq!(summary["passed"], false);
            assert!(
                summary["testCases"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|check| check["id"] == field && check["passed"] == false)
            );
        }
    }
    #[test]
    fn draft_runtime_state_gate_and_synthetic_history_are_rejected() {
        for key in [
            "lastGateEvaluation",
            "operationLedger",
            "runtimeProvenance",
            "history",
            "executionEvents",
            "activeWaitGroups",
            "fanoutCancellationSignals",
            "status",
        ] {
            let mut w = governed();
            w[key] = if key == "status" {
                json!("succeeded")
            } else {
                json!([{"passed":true}])
            };
            assert!(editable(&w).is_err());
            let result = report(&w, &w, &submission()).unwrap();
            assert_eq!(result["runtimeEvidenceObserved"], false);
            assert_eq!(result["passed"], false);
        }
        let mut w = governed();
        w["nodes"]["s"]["entranceTime"] = json!("2025-01-01T00:00:00Z");
        assert!(editable(&w).is_err());
    }
}
