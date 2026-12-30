use super::*;
fn phase(id: &str) -> V {
    json!({"id":id,"mode":"phaseSliced","prefix":format!("{id}."),"entries":[format!("{id}.start")],"exits":[format!("{id}.done")],"imports":[],"exports":[],"dependencies":[],"gateIds":[],"terminalRoutes":[]})
}
fn fixture() -> (V, V) {
    let w = json!({"instanceId":"wf","context_fields":{"schemaVersion":"loom.context-fields.v1","fields":[
        {"path":"p00_input.approved","type":"boolean","nullable":false,"owner":"agent"},
        {"path":"p00_input.revision","type":"string","nullable":false,"owner":"agent"},
        {"path":"p00_input.options","type":"object","valueType":"string","nullable":true,"owner":"caller"},
        {"path":"review.result","type":"string","nullable":true,"owner":"agent"},
        {"path":"other.note","type":"string","nullable":false,"owner":"agent"},
        {"path":"other.value","type":"string","nullable":false,"owner":"agent"}
    ]}});
    let mut input = phase("p00_input");
    input["exports"] = json!(["p00_input.approved", "p00_input.options.answer"]);
    let mut review = phase("review");
    review["dependencies"] = json!(["p00_input"]);
    review["imports"] = input["exports"].clone();
    review["terminalRoutes"] = json!(["completed"]);
    let mut other = phase("other");
    other["exports"] = json!(["other.note", "other.value"]);
    let s = json!({"schemaVersion":"loom.workflow-skeleton.v1","workflowId":"wf","phases":[input,review,other],"routes":[{"fromPhaseId":"p00_input","fromExitId":"p00_input.done","toPhaseId":"review","toEntryId":"review.start"}],"backedges":[]});
    (w, s)
}
fn fragment(id: &str) -> V {
    let from = format!("{id}.start");
    let to = format!("{id}.done");
    let mut f = json!({"schemaVersion":"loom.workflow-phase-fragment.v1","workflowId":"wf","skeletonSchemaVersion":"loom.workflow-skeleton.v1","phaseId":id,
        "nodes":{(&from):{"$kind":"state","id":from,"groups":[{"id":"g","transitionIds":[to]}]},(&to):{"$kind":"command","id":to,"command":{"parameters":{}}}}});
    if id == "review" {
        f["nodes"][&to]["terminalRoutes"] = json!(["completed"]);
        f["nodes"][&from]["stateFailedExpression"] =
            json!({"source":"return (ctx:bool('p00_input.approved')) == true"});
    }
    f
}
fn has(d: &[V], code: &str) -> bool {
    d.iter().any(|v| v["code"] == code)
}
fn verify_clean(s: &V, w: &V) {
    let d = check(s, w);
    assert!(d.iter().all(|v| v["severity"] == "warning"), "{d:?}")
}
#[test]
fn typed_catalog_map_ports_and_legacy_migration() {
    let (w, mut s) = fixture();
    for count in 0..=2 {
        if count > 0 {
            s["phases"][count - 1]["mode"] = json!("legacy");
            s["phases"][count - 1]["prefix"] = json!("");
        }
        let (d, ports) = validate_skeleton(&s, &w);
        assert_eq!(d.len(), count);
        assert!(
            d.iter()
                .all(|v| v["code"] == "LOOM.PHASE.LEGACY_PHASE" && v["severity"] == "warning")
        );
        if count == 1 {
            assert_eq!(d[0]["phaseId"], "p00_input")
        }
        for (phase, direction) in [("p00_input", "export"), ("review", "import")] {
            for (field, kind, owner) in [
                ("p00_input.approved", "boolean", "agent"),
                ("p00_input.options.answer", "string", "caller"),
            ] {
                let expected = json!({"phaseId":phase,"direction":direction,"path":field,"type":kind,"owner":owner,"nullable":false});
                assert_eq!(ports.iter().filter(|p| **p == expected).count(), 1);
            }
        }
        let mut bad = s.clone();
        bad["phases"][0]["exports"] = json!(["absent"]);
        assert!(
            check(&bad, &w)
                .iter()
                .any(|d| d["phaseId"] == "p00_input" && d["code"] == "LOOM.PHASE.PORT_UNKNOWN")
        );
    }
}
#[test]
fn producer_ownership_dependency_and_overlap() {
    let (w, s) = fixture();
    for (i, key, values, code) in [
        (1, "dependencies", json!([]), "IMPORT_DEPENDENCY_MISSING"),
        (
            1,
            "imports",
            json!(["p00_input.revision"]),
            "FIELD_PRODUCER_MISSING",
        ),
        (
            1,
            "exports",
            json!(["p00_input.approved"]),
            "MULTIPLE_PRODUCERS",
        ),
        (
            2,
            "exports",
            json!(["p00_input.options"]),
            "PARENT_CHILD_PRODUCER_CONFLICT",
        ),
        (
            1,
            "imports",
            json!(["p00_input.options.answer.extra"]),
            "PORT_UNKNOWN",
        ),
        (0, "dependencies", json!(["review"]), "DEPENDENCY_INVALID"),
        (
            1,
            "imports",
            json!(["p00_input.approved", "p00_input.approved"]),
            "SKELETON_INVALID",
        ),
    ] {
        let mut t = s.clone();
        t["phases"][i][key] = values;
        assert!(has(&check(&t, &w), &format!("LOOM.PHASE.{code}")), "{code}");
    }
    for (index, key) in [(0, "exports"), (1, "imports")] {
        let mut t = s.clone();
        t["phases"][index][key][1] = json!("p00_input.options");
        verify_clean(&t, &w);
    }
    let mut caller = w.clone();
    caller["context_fields"]["fields"][4]["owner"] = json!("caller");
    assert!(has(&check(&s, &caller), "LOOM.PHASE.CALLER_INPUT_PREFIX"));
    for field in ["nullable", "type", "path"] {
        let mut broken = w.clone();
        broken["context_fields"]["fields"][0][field] = V::Null;
        assert!(has(&check(&s, &broken), "LOOM.PHASE.CATALOG_INVALID"));
    }
}
#[test]
fn ambiguous_routes_and_unknown_schemas_rejected() {
    let (w, s) = fixture();
    let mut bad = s.clone();
    bad["schemaVersion"] = json!("loom.workflow-skeleton.v9");
    assert!(check(&bad, &w).iter().any(|x| {
        x["code"] == "LOOM.PHASE.SCHEMA_INVALID"
            && x["message"]
                .as_str()
                .unwrap()
                .contains("loom.workflow-skeleton.v1")
    }));
    for kind in ["routes", "backedges"] {
        let mut t = s.clone();
        let mut route = t["routes"][0].clone();
        route["toPhaseId"] = json!("other");
        route["toEntryId"] = json!("other.start");
        t[kind].as_array_mut().unwrap().push(route);
        assert!(check(&t, &w).iter().any(|x| {
            x["code"] == "LOOM.PHASE.EXIT_MULTIPLE_TARGETS"
                && x["message"]
                    .as_str()
                    .unwrap()
                    .contains("more than one cross-phase target")
        }));
    }
}
fn request(r: &V, kind: &str, path: &str, node: &str) {
    assert_eq!(r["status"], "interfaceChangeRequested", "{r}");
    assert!(r["fragment"].is_null());
    let found = r["interfaceChangeRequests"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|v| v["kind"] == kind && v["contextPath"] == path && v["nodeId"] == node)
        .count();
    assert_eq!(found, 1, "{r}");
}
#[test]
fn static_expression_catalog_and_frozen_interface() {
    let (w, s) = fixture();
    let f = fragment("review");
    let r = result(&w, &s, &f, "review");
    assert_eq!(r["status"], "passed", "{r}");
    assert_eq!(r["fragment"], f);
    assert_eq!(r["staticOnly"], true);
    assert_eq!(r["interfaceChangeRequests"], json!([]));
    let mut unbound = s.clone();
    unbound["phases"][1]["imports"] = json!([]);
    request(
        &result(&w, &unbound, &f, "review"),
        "addImport",
        "p00_input.approved",
        "review.start",
    );
    let mut changed = f.clone();
    changed["nodes"]["review.start"]["stateFailedExpression"]["source"] =
        json!("return (ctx:bool('missing')) == true");
    request(
        &result(&w, &s, &changed, "review"),
        "addContextField",
        "missing",
        "review.start",
    );
    for source in [
        "return (ctx:get('p00_input.approved') == 'approved') == true",
        "return (ctx:get('p00_input.approved') == 7) == true",
        "return (ctx:integer('p00_input.approved') > 0) == true",
    ] {
        changed["nodes"]["review.start"]["stateFailedExpression"]["source"] = json!(source);
        let r = result(&w, &s, &changed, "review");
        assert_eq!(r["status"], "failed", "{source}: {r}");
        assert!(
            has(
                r["diagnostics"].as_array().unwrap(),
                "LOOM.EXPR.CONTEXT.FIELD_TYPE_MISMATCH"
            ),
            "{r}"
        );
        assert_eq!(r["interfaceChangeRequests"], json!([]));
    }
    let mut output = f;
    output["nodes"]["review.done"]["outputPath"] = json!("review.result");
    request(
        &result(&w, &s, &output, "review"),
        "addExport",
        "review.result",
        "review.done",
    );
}
fn command_read(f: &mut V, id: &str, kind: &str, path: &str) {
    let t = &mut f["nodes"][format!("{id}.done")];
    match kind {
        "plan" => t["plan"] = json!({"inputPaths":[path]}),
        "requiredInputs" => t["command"]["parameters"][kind] = json!([path]),
        _ => {
            t["command"]["parameters"][kind] =
                json!({(format!("{id}.value")):format!("$context:{path}")})
        }
    }
}
const READ_KINDS: [&str; 4] = ["plan", "requiredInputs", "updates", "outputBindings"];
#[test]
fn command_context_inputs_and_payload_scope() {
    let (w, s) = fixture();
    for kind in READ_KINDS {
        for (path, action) in [
            ("p00_input.revision", "addImport"),
            ("p00_input.missing", "addContextField"),
        ] {
            let mut f = fragment("other");
            command_read(&mut f, "other", kind, path);
            let r = result(&w, &s, &f, "other");
            request(&r, action, path, "other.done");
            assert_eq!(r["interfaceChangeRequests"].as_array().unwrap().len(), 1);
        }
    }
    for kind in ["updates", "outputBindings", "resumeOutputKey"] {
        let mut f = fragment("other");
        let params = &mut f["nodes"]["other.done"]["command"]["parameters"];
        params["requiredInputs"] = json!(["p00_input.revision"]);
        params[kind] = if kind == "resumeOutputKey" {
            json!("p00_input.revision")
        } else {
            json!({"other.value":"$payload:p00_input.revision"})
        };
        let r = result(&w, &s, &f, "other");
        assert_eq!(r["status"], "passed", "{r}");
        assert_eq!(r["diagnostics"], json!([]));
        assert_eq!(r["interfaceChangeRequests"], json!([]));
    }
}
#[test]
fn frozen_routes_and_fragment_ownership() {
    let (w, s) = fixture();
    let f = fragment("review");
    for (key, value, code) in [
        ("targetNodeId", json!("other.start"), "ROUTE_UNDECLARED"),
        ("terminalRoutes", json!([]), "TERMINAL_ROUTES_MISMATCH"),
        ("id", json!("bad"), "NODE_ID_MISMATCH"),
    ] {
        let mut t = f.clone();
        t["nodes"]["review.done"][key] = value;
        let r = result(&w, &s, &t, "review");
        assert_eq!(r["status"], "failed");
        assert!(has(
            r["diagnostics"].as_array().unwrap(),
            &format!("LOOM.PHASE.{code}")
        ));
    }
    let mut back = s;
    back["backedges"] = json!([{"fromPhaseId":"review","fromExitId":"review.done","toPhaseId":"p00_input","toEntryId":"p00_input.start"}]);
    let mut t = f;
    t["nodes"]["review.done"]["targetNodeId"] = json!("review.start");
    assert!(has(
        result(&w, &back, &t, "review")["diagnostics"]
            .as_array()
            .unwrap(),
        "LOOM.PHASE.ROUTE_TARGET_CONFLICT"
    ));
}

fn proofs(w: &V, s: &V) -> Vec<V> {
    ["p00_input", "review", "other"]
        .into_iter()
        .map(|id| {
            let r = result(w, s, &fragment(id), id);
            assert_eq!(r["status"], "passed", "{r}");
            r
        })
        .collect()
}
fn impacted(doc: &V, ids: V, reusable: V, code: &str) {
    assert_eq!(doc["revalidatePhaseIds"], ids, "{doc}");
    assert_eq!(doc["reusablePhaseIds"], reusable, "{doc}");
    assert_eq!(doc["fullRevalidationRequired"], reusable == json!([]));
    assert_eq!(doc["fullWorkflowCompileRequired"], true);
    if !code.is_empty() {
        assert!(
            has(
                doc["reasons"].as_array().unwrap(),
                &format!("LOOM.PHASE.IMPACT.{code}")
            ),
            "{doc}"
        );
    }
}
#[test]
fn impact_dependencies_catalog_and_structured_evidence() {
    let (w, s) = fixture();
    let prior = proofs(&w, &s);
    let analyze = |cw: &V, candidates: Vec<V>, edits| {
        impact::analyze((&w, &s, prior.clone()), (cw, &s, candidates), edits).unwrap()
    };
    let doc = analyze(&w, vec![], vec!["p00_input".into()]);
    impacted(
        &doc,
        json!(["p00_input", "review"]),
        json!(["other"]),
        "DEPENDENT_INVALIDATED",
    );
    let mut changed = w.clone();
    changed["context_fields"]["fields"][0]["description"] = json!("new requirement");
    impacted(
        &analyze(&changed, vec![], vec![]),
        json!(["p00_input", "review"]),
        json!(["other"]),
        "CONTEXT_FIELD_CHANGED",
    );
    let mut next = prior.clone();
    next[2]["fragment"]["nodes"]["other.start"]["name"] = json!("renamed");
    let doc = analyze(&w, next, vec![]);
    impacted(
        &doc,
        json!(["other"]),
        json!(["p00_input", "review"]),
        "FRAGMENT_CHANGED",
    );
    let parsed: V = serde_json::from_slice(&serde_json::to_vec(&doc).unwrap()).unwrap();
    assert_eq!(parsed, doc);
    assert_eq!(doc["schemaVersion"], "loom.workflow-impact.v1");
    assert_eq!(doc["workflowId"], "wf");
}
#[test]
fn impact_command_reads_include_all_projection_kinds() {
    let (w, s) = fixture();
    let mut changed = w.clone();
    changed["context_fields"]["fields"][4]["nullable"] = json!(true);
    for kind in READ_KINDS {
        let mut prior = proofs(&w, &s);
        let mut f = fragment("other");
        command_read(&mut f, "other", kind, "other.note");
        prior[2] = result(&w, &s, &f, "other");
        assert_eq!(prior[2]["status"], "passed");
        let doc = impact::analyze((&w, &s, prior), (&changed, &s, vec![]), vec![]).unwrap();
        impacted(
            &doc,
            json!(["other"]),
            json!(["p00_input", "review"]),
            "CONTEXT_FIELD_USED",
        );
        assert!(
            doc["reasons"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["code"] == "LOOM.PHASE.IMPACT.CONTEXT_FIELD_USED"
                    && r["phaseId"] == "other"
                    && r["contextPath"] == "other.note")
        );
    }
}
#[test]
fn impact_absent_invalid_or_unknown_evidence() {
    let (w, s) = fixture();
    let prior = proofs(&w, &s);
    let run = |old, new, edits| impact::analyze((&w, &s, old), (&w, &s, new), edits).unwrap();
    let all = json!(["other", "p00_input", "review"]);
    impacted(
        &run(prior.clone(), vec![], vec![]),
        all.clone(),
        json!([]),
        "CANDIDATE_EVIDENCE_MISSING",
    );
    impacted(
        &run(prior[..2].to_vec(), vec![], vec![]),
        json!(["other"]),
        json!(["p00_input", "review"]),
        "PRIOR_RESULT_MISSING",
    );
    for id in ["unknown", "", "   "] {
        impacted(
            &run(prior.clone(), vec![], vec![id.into()]),
            all.clone(),
            json!([]),
            "CHANGED_PHASE_UNKNOWN",
        );
        let mut broken = prior.clone();
        broken[0]["phaseId"] = json!(id);
        impacted(
            &run(broken, prior.clone(), vec![]),
            all.clone(),
            json!([]),
            if id == "unknown" {
                "RESULT_PHASE_UNKNOWN"
            } else {
                "RESULT_INVALID"
            },
        );
    }
    let mut other_w = w.clone();
    let mut other_s = s.clone();
    other_w["instanceId"] = json!("wf2");
    other_s["workflowId"] = json!("wf2");
    let renamed = impact::analyze((&w, &s, prior), (&other_w, &other_s, vec![]), vec![]).unwrap();
    assert_eq!(renamed["workflowId"], "wf2");
    impacted(&renamed, all, json!([]), "WORKFLOW_CHANGED");
}
#[test]
fn impact_partial_results_revalidate_both_snapshots() {
    let (w, s) = fixture();
    let prior = proofs(&w, &s);
    let mut bad = prior.clone();
    bad[1]["fragment"]["nodes"]["review.done"]["targetNodeId"] = json!("other.start");
    let doc = impact::analyze((&w, &s, bad), (&w, &s, vec![prior[2].clone()]), vec![]).unwrap();
    impacted(
        &doc,
        json!(["review"]),
        json!(["other", "p00_input"]),
        "RESULT_INCOMPATIBLE",
    );
    let mut changed = s.clone();
    changed["phases"][1]["imports"] = json!([]);
    let doc = impact::analyze(
        (&w, &s, prior.clone()),
        (&w, &changed, vec![prior[2].clone()]),
        vec![],
    )
    .unwrap();
    impacted(
        &doc,
        json!(["review"]),
        json!(["other", "p00_input"]),
        "PREVIOUS_RESULT_INCOMPATIBLE",
    );
    let mut smaller = s.clone();
    smaller["phases"].as_array_mut().unwrap().pop();
    let doc = impact::analyze(
        (&w, &s, prior.clone()),
        (&w, &smaller, prior),
        vec!["other".into()],
    )
    .unwrap();
    impacted(&doc, json!([]), json!(["p00_input", "review"]), "");
    assert_eq!(doc["removedPhaseIds"], json!(["other"]));
}
#[test]
fn terminal_order_alone_is_neither_change_nor_evidence() {
    let (w, mut s) = fixture();
    s["phases"][1]["terminalRoutes"] = json!(["completed", "stopped"]);
    let mut prior = proofs(&w, &fixture().1);
    prior[1]["fragment"]["nodes"]["review.done"]["terminalRoutes"] =
        json!(["completed", "stopped"]);
    let mut after = s.clone();
    after["phases"][1]["terminalRoutes"] = json!(["stopped", "completed"]);
    let doc =
        impact::analyze((&w, &s, prior.clone()), (&w, &after, prior.clone()), vec![]).unwrap();
    impacted(&doc, json!([]), json!(["other", "p00_input", "review"]), "");
    assert_eq!(doc["reasons"], json!([]));
    let doc = impact::analyze((&w, &s, prior), (&w, &after, vec![]), vec![]).unwrap();
    impacted(
        &doc,
        json!(["other", "p00_input", "review"]),
        json!([]),
        "CANDIDATE_EVIDENCE_MISSING",
    );
}

#[test]
fn malformed_lua_decision_is_not_a_passing_phase() {
    let (w, s) = fixture();
    for code in [
        "return ctx:bool('p00_input.approved')",
        "return (true) == 'true'",
        "return true",
        "return (true)",
    ] {
        let mut f = fragment("review");
        f["nodes"]["review.start"]["stateFailedExpression"]["source"] = json!(code);
        let r = result(&w, &s, &f, "review");
        assert_eq!(r["status"], "failed");
        assert!(has(
            r["diagnostics"].as_array().unwrap(),
            "LOOM.PHASE.EXPRESSION_INVALID"
        ));
    }
}
