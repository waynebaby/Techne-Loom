//! Execute public state transitions directly, including intermediate waiting
//! snapshots. CLI persistence and locking are covered in runtime_parity.rs.
use super::*;

fn predicate_source(value: bool) -> V {
    json!({"source":format!("return ({value}) == true")})
}
fn graph(strategy: &str) -> V {
    let mut group = json!({"id":"g","transitionIds":["a","b"],"strategy":strategy});
    if strategy != "firstPass" {
        group["errorHandlingTargetStateId"] = json!("error");
        if strategy != "whenAnyResponse" {
            group["noPassTargetStateId"] = json!("no");
        }
        if matches!(strategy, "whenExpression" | "whenAllPass") {
            group["joinTargetStateId"] = json!("end");
        }
        if strategy == "whenExpression" {
            group["passExpression"] = predicate_source(true);
        }
    }
    let mut w = json!({"instanceId":"instance","runtimeBinding":"rust-so","runtimeVersion":VERSION,
 "expressionBinding":{"language":"lua","languageVersion":"5.4","contractId":"loom.expression.lua","contractVersion":"1"},
 "status":"readyToStart","currentNodeId":"start","startNodeId":"start","endNodeId":"end",
 "history":[],"context":{},"activeWaitGroups":[],"version":0,"fanoutCancellationSignals":[],
 "nodes":{"start":{"id":"start","$kind":"state","groups":[group]}}});
    for id in ["end", "error", "no", "other"] {
        w["nodes"][id] = json!({"$kind":"state","id":id,"groups":[]});
    }
    for id in ["a", "b"] {
        w["nodes"][id] = json!({"$kind":"command","stepKind":"subagentCall","id":id,
    "command":{"kind":"tool","name":"external","parameters":{"resumeOutputKey":"answer"}},
    "outputPath":format!("result.{id}"),"targetNodeId":"end","maxRetries":0,
    "passExpression":predicate_source(true),"guardExpression":predicate_source(true)});
    }
    w
}
fn tick(w: &mut V, result: Option<V>) -> Result<()> {
    let c = validate(w, field(w, "runtimeBinding")?)?;
    advance(w, c, result, false, &mut |_| Ok(()))
}
fn issue(w: &V, id: &str, answer: &str) -> V {
    let wait = w["activeWaitGroups"][0]["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["transitionId"] == id)
        .unwrap();
    json!({"wait_id":wait["waitId"],"transition_id":id,"payload":{"answer":answer}})
}
fn send(w: &mut V, id: &str, answer: &str) {
    let r = issue(w, id, answer);
    tick(w, Some(r)).unwrap()
}
fn fail(w: &mut V, id: &str) {
    let mut r = issue(w, id, "");
    r["payload"] = V::Null;
    r["execution_error"] = json!("remote failed");
    tick(w, Some(r)).unwrap();
}
fn start(w: &mut V) {
    tick(w, None).unwrap();
    assert_eq!(w["status"], "waitingExternal");
}
fn group(w: &mut V) -> &mut V {
    &mut w["nodes"]["start"]["groups"][0]
}

#[test]
fn first_pass_orders_ready_transitions_by_priority() {
    let mut w = graph("firstPass");
    w["nodes"]["c"] = w["nodes"]["a"].clone();
    w["nodes"]["c"]["id"] = json!("c");
    group(&mut w)["transitionIds"] = json!(["a", "b", "c"]);
    for (id, p) in [("a", 200), ("b", 100), ("c", 150)] {
        w["nodes"][id]["priority"] = json!(p);
    }
    start(&mut w);
    let waits = &w["activeWaitGroups"][0]["entries"];
    assert_eq!(waits.as_array().unwrap().len(), 1);
    assert_eq!(waits[0]["transitionId"], "b");
}
#[test]
fn fanout_rejects_local_commands_contract_refs_and_invalid_routes() {
    for s in [
        "whenAnyResponse",
        "whenAnyPass",
        "whenAllPass",
        "whenExpression",
    ] {
        for binding in ["rust-ao", "rust-so"] {
            let mut w = graph(s);
            w["runtimeBinding"] = json!(binding);
            validate(&w, binding).unwrap();
            w["nodes"]["a"]["contractRefs"] = json!(["contract"]);
            assert!(validate(&w, binding).is_err());
            w["nodes"]["a"]["contractRefs"] = json!([]);
            w["nodes"]["a"]["stepKind"] = json!("stateUpdate");
            w["nodes"]["a"]["command"] =
                json!({"kind":"nativeCode","name":"state.update","parameters":{"updates":{"x":1}}});
            assert!(validate(&w, binding).is_err());
        }
    }
    for k in [
        "errorHandlingTargetStateId",
        "noPassTargetStateId",
        "timeoutTargetStateId",
        "timeoutTransition",
    ] {
        let mut w = graph("firstPass");
        group(&mut w)[k] = json!("error");
        assert!(tick(&mut w, None).is_err());
    }
}
#[test]
fn all_pass_overlap_detected_before_dispatch() {
    for paths in [
        ("result.x", "result.x"),
        ("result", "result.x"),
        ("result.x", "result"),
    ] {
        for binding in ["rust-ao", "rust-so"] {
            let mut w = graph("whenAllPass");
            w["runtimeBinding"] = json!(binding);
            w["nodes"]["a"]["outputPath"] = json!(paths.0);
            w["nodes"]["b"]["outputPath"] = json!(paths.1);
            let before = w.clone();
            assert!(
                tick(&mut w, None)
                    .unwrap_err()
                    .to_string()
                    .contains("overlapping outputs")
            );
            assert_eq!(w, before);
        }
    }
}
#[test]
fn shared_winner_projects_once_and_late_results_are_noops() {
    for binding in ["rust-ao", "rust-so"] {
        for (winner, loser) in [("a", "b"), ("b", "a")] {
            let mut w = graph("whenAnyResponse");
            w["runtimeBinding"] = json!(binding);
            for id in [winner, loser] {
                w["nodes"][id]["outputPath"] = json!("result.answer");
            }
            start(&mut w);
            let late = issue(&w, loser, "late");
            send(&mut w, winner, "won");
            assert_eq!(w["status"], "succeeded");
            assert_eq!(w["context"], json!({"result":{"answer":"won"}}));
            let sig = &w["fanoutCancellationSignals"][0];
            assert_eq!(sig["waitId"], late["wait_id"]);
            assert_eq!(
                sig["signalId"],
                format!("instance:{}", late["wait_id"].as_str().unwrap())
            );
            assert_eq!(sig["transitionId"], loser);
            assert_eq!(sig["cancelRequested"], true);
            assert_eq!(sig["lateResultsIgnored"], true);
            assert_eq!(sig["reason"], "fanout_completed");
            assert!(
                w["history"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|e| e["nodeId"] == loser && e["status"] == "skipped")
            );
            let before = w.clone();
            tick(&mut w, Some(late)).unwrap();
            assert_eq!(w, before);
            assert!(tick(&mut w, Some(json!({"transition_id":loser}))).is_err());
        }
    }
}
#[test]
fn one_eligible_branch_still_obeys_join_and_no_pass() {
    for (s, pass) in [
        ("whenAllPass", false),
        ("whenAllPass", true),
        ("whenExpression", false),
        ("whenExpression", true),
    ] {
        let mut w = graph(s);
        w["nodes"]["a"]["targetNodeId"] = json!("other");
        w["nodes"]["b"]["guardExpression"] = predicate_source(false);
        if s == "whenExpression" {
            group(&mut w)["passExpression"] =
                json!({"source":"return (ctx:get(\"result.a\") == \"accepted\") == true"})
        } else {
            w["nodes"]["a"]["passExpression"] = predicate_source(pass);
        }
        let c =
            ContextCatalog::from_json(r#"[{"path":"result.a","type":"string","nullable":false}]"#)
                .unwrap();
        advance(&mut w, c.clone(), None, false, &mut |_| Ok(())).unwrap();
        assert_eq!(
            w["activeWaitGroups"][0]["entries"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        let r = issue(&w, "a", if pass { "accepted" } else { "rejected" });
        advance(&mut w, c, Some(r), false, &mut |_| Ok(())).unwrap();
        assert_eq!(
            w["currentNodeId"],
            if pass { "end" } else { "no" },
            "{}",
            w["history"]
        );
        assert_eq!(w["activeWaitGroups"], json!([]));
    }
}
#[test]
fn any_pass_preserves_isolation_and_branches_join_only_when_exhausted() {
    for passes in [false, true] {
        let mut w = graph("whenAnyPass");
        w["nodes"]["a"]["passExpression"] = predicate_source(false);
        w["nodes"]["b"]["passExpression"] = predicate_source(passes);
        start(&mut w);
        send(&mut w, "a", "denied");
        assert_eq!(w["context"], json!({}));
        assert_eq!(w["status"], "waitingExternal");
        send(&mut w, "b", "last");
        if passes {
            assert_eq!(w["currentNodeId"], "end");
            assert_eq!(w["context"], json!({"result":{"b":"last"}}));
        } else {
            assert_eq!(w["currentNodeId"], "no");
            assert_eq!(w["context"], json!({"result":{"a":"denied","b":"last"}}));
        }
    }
}
#[test]
fn all_pass_joins_out_of_order_without_publishing_partial_outputs() {
    for (first, last) in [("a", "b"), ("b", "a")] {
        for pass in [false, true] {
            let mut w = graph("whenAllPass");
            w["nodes"][first]["passExpression"] = predicate_source(pass);
            w["context"] = json!({"result":{"baseline":"kept"}});
            start(&mut w);
            send(&mut w, first, first);
            assert_eq!(w["currentNodeId"], "start");
            assert_eq!(w["context"], json!({"result":{"baseline":"kept"}}));
            send(&mut w, last, last);
            assert_eq!(
                w["currentNodeId"],
                if pass { "end" } else { "no" },
                "{}",
                w["history"]
            );
            assert_eq!(
                w["context"],
                json!({"result":{"baseline":"kept","a":"a","b":"b"}})
            );
        }
    }
}
#[test]
fn early_expression_join_keeps_pending_branch_private() {
    let mut w = graph("whenExpression");
    w["context"] = json!({"result":{"baseline":"kept"}});
    w["nodes"]["c"] = w["nodes"]["a"].clone();
    w["nodes"]["c"]["id"] = json!("c");
    w["nodes"]["c"]["outputPath"] = json!("result.c");
    group(&mut w)["transitionIds"] = json!(["a", "b", "c"]);
    group(&mut w)["passExpression"] = json!({"source":"return (ctx:has(\"result.b\")) == true"});
    let c = ContextCatalog::from_json(r#"[{"path":"result.b","type":"string","nullable":false}]"#)
        .unwrap();
    advance(&mut w, c.clone(), None, false, &mut |_| Ok(())).unwrap();
    for id in ["a", "b"] {
        let r = issue(&w, id, id);
        advance(&mut w, c.clone(), Some(r), false, &mut |_| Ok(())).unwrap();
        if id == "a" {
            assert_eq!(w["context"], json!({"result":{"baseline":"kept"}}));
        }
    }
    assert_eq!(w["status"], "succeeded");
    assert_eq!(
        w["context"],
        json!({"result":{"baseline":"kept","a":"a","b":"b"}})
    );
    assert_eq!(w["fanoutCancellationSignals"][0]["transitionId"], "c");
}
#[test]
fn fanout_plan_honors_weave_back_and_failed_serial_plan_clears_wait() {
    for s in ["whenAnyResponse", "whenAnyPass", "firstPass"] {
        let mut w = graph(s);
        w["nodes"]["a"]["stepKind"] = json!("plan");
        w["nodes"]["a"]["targetNodeId"] = json!("other");
        w["nodes"]["a"]["plan"] = json!({"inputPaths":["goal"],"requiredEvidence":["answer"],"resultFile":"p.json","weaveBackTargetNodeId":"end"});
        if s == "firstPass" {
            w["nodes"]["a"]["passExpression"] = predicate_source(false);
        }
        start(&mut w);
        let mut r = issue(&w, "a", "planned");
        r["result_id"] = json!("p1");
        tick(&mut w, Some(r)).unwrap();
        assert_eq!(w["activeWaitGroups"], json!([]));
        if s == "firstPass" {
            assert_eq!(w["status"], "failed");
        } else {
            assert_eq!(w["status"], "succeeded");
            assert_eq!(w["currentNodeId"], "end");
            assert_eq!(w["context"]["plan.consumed_result_ids"], json!(["p1"]));
        }
    }
}

#[test]
fn retries_rotate_wait_ids_then_route_only_after_every_error() {
    for binding in ["rust-ao", "rust-so"] {
        let mut w = graph("whenAllPass");
        w["runtimeBinding"] = json!(binding);
        w["nodes"]["a"]["maxRetries"] = json!(1);
        start(&mut w);
        let old = issue(&w, "a", "late");
        fail(&mut w, "a");
        assert_ne!(issue(&w, "a", "retry")["wait_id"], old["wait_id"]);
        assert!(tick(&mut w, Some(old)).is_err());
        fail(&mut w, "a");
        assert_eq!(w["status"], "waitingExternal");
        fail(&mut w, "b");
        assert_eq!(w["currentNodeId"], "error");
        assert_eq!(w["nodes"]["a"]["currentRetryCount"], 2);
        assert_eq!(w["nodes"]["b"]["currentRetryCount"], 1);
        assert_eq!(w["context"], json!({}));
        assert_eq!(w["activeWaitGroups"], json!([]));
        assert!(
            w["history"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["nodeId"] == "g" && e["contextChanges"]["executionError"].is_string())
        );
    }
}
#[test]
fn state_reentry_replenishes_retry_budget() {
    let mut w = graph("whenAnyPass");
    w["nodes"]["a"]["maxRetries"] = json!(1);
    w["nodes"]["a"]["targetNodeId"] = json!("start");
    start(&mut w);
    for _ in 0..3 {
        fail(&mut w, "a");
        assert_eq!(w["nodes"]["a"]["currentRetryCount"], 1);
        let before = issue(&w, "a", "pass");
        tick(&mut w, Some(before.clone())).unwrap();
        assert_eq!(w["nodes"]["a"]["currentRetryCount"], 0);
        assert_ne!(issue(&w, "a", "new")["wait_id"], before["wait_id"]);
    }
}
#[test]
fn sibling_error_blocks_aggregate_but_not_a_passing_race() {
    for strategy in [
        "whenAnyPass",
        "whenAnyResponse",
        "whenExpression",
        "whenAllPass",
    ] {
        let mut w = graph(strategy);
        start(&mut w);
        fail(&mut w, "a");
        assert_eq!(w["status"], "waitingExternal");
        send(&mut w, "b", "ok");
        if strategy.starts_with("whenAny") {
            assert_eq!(w["currentNodeId"], "end");
            assert_eq!(w["context"], json!({"result":{"b":"ok"}}));
        } else {
            assert_eq!(w["currentNodeId"], "error");
            assert_eq!(w["context"], json!({}));
        }
    }
}
#[test]
fn expression_fault_waits_then_routes_group_error_without_outputs() {
    for binding in ["rust-ao", "rust-so"] {
        let mut w = graph("whenExpression");
        w["runtimeBinding"] = json!(binding);
        group(&mut w)["passExpression"] =
            json!({"source":"return (ctx:get(\"missing\") == \"ok\") == true"});
        let c =
            ContextCatalog::from_json(r#"[{"path":"missing","type":"string","nullable":false}]"#)
                .unwrap();
        advance(&mut w, c.clone(), None, false, &mut |_| Ok(())).unwrap();
        for id in ["a", "b"] {
            let r = issue(&w, id, id);
            advance(&mut w, c.clone(), Some(r), false, &mut |_| Ok(())).unwrap();
            if id == "a" {
                assert_eq!(w["status"], "waitingExternal");
            }
            assert_eq!(w["context"], json!({}));
        }
        assert_eq!(w["currentNodeId"], "error");
        assert!(
            w["history"]
                .as_array()
                .unwrap()
                .iter()
                .any(|e| e["nodeId"] == "g" && e["contextChanges"]["executionError"].is_string())
        );
    }
}
#[test]
fn expired_wait_uses_direct_or_fallback_target_and_rejects_late_writes() {
    for fallback in [false, true] {
        for with_resume in [false, true] {
            let mut w = graph("whenAnyResponse");
            group(&mut w)["groupTimeout"] = json!("00:00:00");
            if fallback {
                group(&mut w)["timeoutTransition"] = json!({"targetNodeId":"end"});
            } else {
                group(&mut w)["timeoutTargetStateId"] = json!("end");
            }
            start(&mut w);
            let r = issue(&w, "a", "late");
            tick(&mut w, with_resume.then_some(r.clone())).unwrap();
            assert_eq!(w["status"], "succeeded");
            assert_eq!(w["context"], json!({}));
            assert_eq!(w["activeWaitGroups"], json!([]));
            assert_eq!(
                w["history"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|e| e["message"] == "WaitTimeoutTransitionApplied")
                    .count(),
                1
            );
            let signals = w["fanoutCancellationSignals"].as_array().unwrap();
            assert_eq!(signals.len(), 2);
            assert!(
                signals
                    .iter()
                    .all(|s| s["lateResultsIgnored"] == true && s["reason"] == "fanout_timeout")
            );
            let before = w.clone();
            tick(&mut w, Some(r)).unwrap();
            assert_eq!(w, before);
        }
    }
}
#[test]
fn timeout_rejects_missing_target_invalid_durations_and_bad_fallback() {
    for time in [
        "-1:00:00",
        "00:60:00",
        "00:00:60",
        "00:0:01",
        "00:00:01:02",
        "+0:00:01",
    ] {
        let mut w = graph("whenAnyResponse");
        group(&mut w)["groupTimeout"] = json!(time);
        group(&mut w)["timeoutTargetStateId"] = json!("end");
        assert!(tick(&mut w, None).is_err(), "{time}");
    }
    let mut w = graph("whenAnyResponse");
    w["runtimeBinding"] = json!("rust-ao");
    group(&mut w)["timeoutTransition"] = json!({"targetNodeId":"missing"});
    let e = tick(&mut w, None).unwrap_err().to_string();
    assert!(e.contains("timeoutTargetStateId") && e.contains("missing"));
    group(&mut w)["timeoutTransition"] = json!({});
    assert!(tick(&mut w, None).is_err());
}
#[test]
fn sequential_fanouts_keep_distinct_sibling_outputs() {
    let mut w = graph("whenAllPass");
    let mut second = w["nodes"]["start"].clone();
    second["id"] = json!("other");
    second["groups"][0]["transitionIds"] = json!(["c", "d"]);
    w["nodes"]["other"] = second;
    for id in ["c", "d"] {
        let mut tr = w["nodes"]["a"].clone();
        tr["id"] = json!(id);
        tr["outputPath"] = json!(format!("result.{id}"));
        w["nodes"][id] = tr;
    }
    group(&mut w)["joinTargetStateId"] = json!("other");
    start(&mut w);
    for id in ["a", "b", "d", "c"] {
        send(&mut w, id, id);
    }
    assert_eq!(
        w["context"],
        json!({"result":{"a":"a","b":"b","c":"c","d":"d"}})
    );
    assert_eq!(w["status"], "succeeded");
}
#[test]
fn resume_rejects_ambiguous_nonwaiting_and_foreign_groups() {
    let mut w = graph("firstPass");
    start(&mut w);
    let r = issue(&w, "a", "accepted");
    for i in 0..4 {
        let mut bad = w.clone();
        match i {
            0 => {
                bad["activeWaitGroups"] =
                    json!([w["activeWaitGroups"][0], w["activeWaitGroups"][0]])
            }
            1 => bad["status"] = json!("running"),
            2 => bad["activeWaitGroups"][0]["instanceId"] = json!("foreign"),
            _ => bad["activeWaitGroups"][0]["concurrencyGroupId"] = json!("missing"),
        }
        let before = bad.clone();
        assert!(tick(&mut bad, Some(r.clone())).is_err());
        assert_eq!(bad, before);
    }
}
fn failed() -> V {
    let mut w = graph("firstPass");
    w["status"] = json!("failed");
    w["history"] = json!([{"nodeType":"transition","nodeId":"b","status":"failed"},{"nodeType":"transition","nodeId":"a","status":"failed"}]);
    w
}
#[test]
fn failed_resume_requires_latest_owned_transition_history() {
    for tag in [
        "none",
        "missing",
        "outside",
        "group",
        "stale",
        "non-transition",
        "not-failed",
        "forged-payload",
        "succeeded",
    ] {
        let mut w = failed();
        let mut r = json!({"transition_id":"a","payload":{}});
        match tag {
            "none" => w["history"] = json!([]),
            "missing" => w["currentNodeId"] = json!("bogus"),
            "outside" => w["currentNodeId"] = json!("other"),
            "group" => {
                w["history"][1]["nodeId"] = json!("g");
                r["transition_id"] = json!("g");
            }
            "stale" => r["transition_id"] = json!("b"),
            "non-transition" => {
                w["history"] = json!([{"nodeType":"state","nodeId":"a","status":"failed"}])
            }
            "not-failed" => {
                w["history"] = json!([{"nodeType":"transition","nodeId":"a","status":"succeeded"}])
            }
            "forged-payload" => r["payload"] = json!({"injected":true}),
            _ => w["status"] = json!("succeeded"),
        }
        assert_eq!(
            can_resume(&w),
            matches!(tag, "stale" | "forged-payload"),
            "{tag}"
        );
        let before = w.clone();
        assert!(
            advance(
                &mut w,
                ContextCatalog::default(),
                Some(r),
                false,
                &mut |_| Ok(())
            )
            .is_err(),
            "{tag}"
        );
        assert_eq!(w, before);
    }
}
#[test]
fn recovery_restores_previous_state_before_selection() {
    let mut w = failed();
    assert!(can_resume(&w));
    let r = json!({"transition_id":"a","payload":{}});
    preflight(&mut w, ContextCatalog::default(), r).unwrap();
    assert_eq!(w["status"], "running");
    assert_eq!(w["currentNodeId"], "start");
    assert_eq!(w["activeWaitGroups"], json!([]));
    assert_eq!(w["history"][1]["status"], "failed");
    assert!(
        w["history"][2]["message"]
            .as_str()
            .unwrap()
            .contains("Recovered from failed transition")
    );
    start(&mut w);
    send(&mut w, "a", "retried");
    assert_eq!(w["status"], "succeeded");
}

fn fields() -> (V, ContextCatalog) {
    let mut fields = vec![];
    for (path, ty, owner) in [
        ("plan", "object", "runtime"),
        ("plan.stamp", "string", "runtime"),
        ("plan.evidence_review", "string", "agent"),
        ("plan.route_gate_review", "string", "agent"),
        ("plan.answer", "string", "agent"),
        ("plan.review", "object", "agent"),
        ("plan.review.receipt", "string", "runtime"),
        ("plan.consumed_result_ids", "array", "runtime"),
        ("runtime_fact", "string", "runtime"),
        ("mirror", "string", "agent"),
        ("target", "string", "agent"),
        ("source", "boolean", "caller"),
        ("run_id", "string", "caller"),
        ("sibling", "string", "agent"),
        ("artifact", "string", "agent"),
        ("copy", "string", "agent"),
        ("review", "object", "agent"),
        ("review.value", "string", "agent"),
    ] {
        fields.push(json!({"path":path,"type":ty,"owner":owner,"nullable":true}));
    }
    fields.push(json!({"path":"runtime_map","type":"object","valueType":"string","nullable":false,"owner":"runtime"}));
    let c = ContextCatalog::from_json(&json!(fields).to_string()).unwrap();
    (json!({"context_fields":{"fields":fields}}), c)
}
fn projection(target: &str) -> V {
    json!({"$kind":"command","stepKind":"subagentCall","id":"t","outputPath":target,"command":{"parameters":{"resumeOutputKey":"summary"}}})
}
fn compile_outputs(t: &V, c: &ContextCatalog, doc: &V) -> Result<()> {
    validate_output_bindings(&json!({"nodes":{"t":t}}), c, Some(doc))
}
fn admit(t: &V, c: &ContextCatalog, payload: V) -> Result<()> {
    validate_external_outputs(c, t, payload.as_object().unwrap())
}
#[test]
fn output_paths_and_literals_require_declared_compatible_types() {
    let (doc, c) = fields();
    let dynamic = projection("unknown");
    assert!(
        compile_outputs(&dynamic, &c, &doc)
            .unwrap_err()
            .to_string()
            .contains("TARGET_UNDECLARED")
    );
    for (value, code) in [
        (json!("$context:source"), "TYPE_MISMATCH"),
        (json!(true), "TYPE_MISMATCH"),
        (json!("$unsupported"), "UNKNOWN_MARKER"),
        (json!("$context:mirror"), "SIBLING_SOURCE"),
    ] {
        let mut t = projection("artifact");
        t["command"]["parameters"]["outputBindings"] = json!({"target":value,"mirror":"string"});
        assert!(
            compile_outputs(&t, &c, &doc)
                .unwrap_err()
                .to_string()
                .contains(code)
        );
    }
}
#[test]
fn protected_paths_reject_direct_and_bound_writes_before_dispatch_or_resume() {
    let (doc, c) = fields();
    for (path, protected) in [
        ("plan", "plan"),
        ("plan.stamp", "plan.stamp"),
        ("plan.undeclared", "plan"),
        ("plan.review", "plan.review.receipt"),
        ("runtime_map.entry", "runtime_map.entry"),
    ] {
        for binding in [false, true] {
            let mut t = projection(path);
            if binding {
                t.as_object_mut().unwrap().remove("outputPath");
                t["command"]["parameters"]["outputBindings"] = json!({(path):"$result"});
            }
            let diagnostic = compile_outputs(&t, &c, &doc).unwrap_err().to_string();
            assert!(
                diagnostic.contains("RUNTIME_OWNED")
                    && diagnostic.contains(&format!("'{protected}'")),
                "{diagnostic}"
            );
            let location = if binding {
                format!("outputBindings/{path}")
            } else {
                "outputPath".to_string()
            };
            assert!(diagnostic.contains(&format!("transition:t/{location}")));
            let err = admit(&t, &c, json!({"summary":"untrusted"}))
                .unwrap_err()
                .to_string();
            assert!(err.contains(&format!("'{protected}'")), "{err}");
        }
    }
}
#[test]
fn runtime_ownership_distinguishes_local_wait_and_unchanged_context() {
    let (doc, c) = fields();
    let mut t = projection("runtime_fact");
    t["command"]["parameters"]["outputBindings"] = json!({"runtime_fact":"$result"});
    let err = compile_outputs(&t, &c, &doc).unwrap_err().to_string();
    assert_eq!(err.matches("RUNTIME_OWNED").count(), 1);
    assert!(admit(&t, &c, json!({"summary":"no"})).is_err());
    for kind in ["toolCall", "waitResume"] {
        t["stepKind"] = json!(kind);
        compile_outputs(&t, &c, &doc).unwrap();
    }
    admit(&t, &c, json!({"summary":"allowed"})).unwrap();
    let mut t = projection("target");
    t["command"]["parameters"]["outputBindings"] = json!({"runtime_fact":"$context:runtime_fact"});
    compile_outputs(&t, &c, &doc).unwrap();
    admit(&t, &c, json!({"summary":"ok"})).unwrap();
    for source in ["$context:target", "$result", "literal"] {
        t["command"]["parameters"]["outputBindings"]["runtime_fact"] = json!(source);
        assert!(compile_outputs(&t, &c, &doc).is_err());
        assert!(admit(&t, &c, json!({"summary":"no"})).is_err());
    }
}
#[test]
fn agent_leaves_do_not_grant_authority_over_runtime_siblings() {
    let (doc, c) = fields();
    for (output, binding) in [
        ("plan.evidence_review", "plan.route_gate_review"),
        ("plan.route_gate_review", "plan.evidence_review"),
    ] {
        let mut t = projection(output);
        t["command"]["parameters"]["outputBindings"] = json!({(binding):"$context:mirror"});
        compile_outputs(&t, &c, &doc).unwrap();
        let mut w = json!({"context":{"plan":{"stamp":"kept"},"mirror":"original"}});
        let payload = json!({"summary":"reviewed"});
        admit(&t, &c, payload.clone()).unwrap();
        project(&c, &mut w, &t, &payload).unwrap();
        assert_eq!(w["context"]["plan"]["stamp"], "kept");
        assert_eq!(lookup(&w["context"], binding).unwrap(), "original");
        assert_eq!(lookup(&w["context"], output).unwrap(), "reviewed");
        for bad in [
            json!({"plan":{"stamp":"forged"}}),
            json!({"plan.stamp":"forged"}),
            json!({"runtime_map":{"key":{"state":"forged"}}}),
        ] {
            assert!(admit(&t, &c, bad).is_err());
        }
    }
    let mut t = projection("plan.answer");
    t["stepKind"] = json!("waitResume");
    t["command"]["parameters"]["resumeOutputKey"] = json!("plan.answer");
    admit(&t, &c, json!({"plan":{"answer":"approved"}})).unwrap();
    for bad in [
        json!({"plan":{"answer":"approved","consumed_result_ids":["extra"]}}),
        json!({"plan":{"answer":"approved","stamp":"forged"}}),
        json!({"plan":{"answer":"approved","review":{"receipt":"forged"}}}),
    ] {
        assert!(admit(&t, &c, bad).is_err());
    }
}
#[test]
fn canonical_result_gate_uses_declared_transport_keys_without_synthetic_context() {
    let (_, c) = fields();
    for key in ["artifact", "result", "wire.answer"] {
        let mut w = graph("firstPass");
        w["nodes"]["a"]["outputPath"] = json!("artifact");
        w["nodes"]["a"]["command"]["parameters"] = json!({"resumeOutputKey":key,"outputBindings":{"copy":"$result"},"projectionMode":"canonical"});
        w["nodes"]["a"]["satisfiesGateIds"] = json!(["gate.artifact"]);
        w["validation"] = json!({"gates":{"gate.artifact":{"requiredOutputFamilies":["artifact"],"valueSemantics":{"artifact":"nonEmptyString"}}}});
        advance(&mut w, c.clone(), None, false, &mut |_| Ok(())).unwrap();
        let mut r = issue(&w, "a", "unused");
        r["payload"] = json!({"run_id":"run-1"});
        set_output(&mut r["payload"], key, json!("ready")).unwrap();
        advance(&mut w, c.clone(), Some(r), false, &mut |_| Ok(())).unwrap();
        assert_eq!(
            w["context"],
            json!({"run_id":"run-1","artifact":"ready","copy":"ready"})
        );
        assert_eq!(w["lastGateEvaluation"]["gateId"], "gate.artifact");
        assert_eq!(w["lastGateEvaluation"]["passed"], true);
    }
}
#[test]
fn explicit_null_and_flat_source_keys_use_one_post_output_snapshot() {
    let (_, c) = fields();
    let mut t = projection("review.value");
    t["command"]["parameters"] = json!({"resumeOutputKey":"bundle.answer","outputBindings":{"target":"$context:review.value","mirror":"$payload:sibling"}});
    let base = json!({"review":{"value":"old"}});
    for payload in [
        json!({"bundle.answer":null,"sibling":"from-payload"}),
        json!({"bundle":{"answer":null},"sibling":"from-payload"}),
    ] {
        let mut w = json!({"context":base});
        project(&c, &mut w, &t, &payload).unwrap();
        assert_eq!(
            w["context"],
            json!({"review":{"value":null},"target":null,"mirror":"from-payload"})
        );
    }
    let mut w = json!({"context":base});
    assert!(project(&c, &mut w, &t, &json!({"bundle":{},"sibling":"x"})).is_err());
    assert_eq!(w["context"], base);
    let mut t = projection("target");
    t["command"]["parameters"]["outputBindings"] = json!({"mirror":"$context:review.value"});
    let mut w = json!({"context":{"review.value":"flat"}});
    project(&c, &mut w, &t, &json!({"summary":"ok"})).unwrap();
    assert_eq!(w["context"]["mirror"], "flat");
    assert!(project(&c, &mut json!({"context":{}}), &t, &json!({"summary":"ok"})).is_err());
}
#[test]
fn operation_identity_comes_from_current_payload_not_historical_context() {
    let t = json!({"id":"mcp","command":{"parameters":{"requiredInputs":["operation_id","mcp_startup_evidence"],"mustMatchPayloadInputs":{"operation_id":"mcp_startup_evidence.operation_id"}}}});
    let old = json!({"operation_id":"prior","mcp_startup_evidence":{"operation_id":"prior"}});
    for invalid in ["", " ", "operation/id", "x\n", "λ", &"x".repeat(129)] {
        assert!(
            validate_inputs(
                &t,
                &old,
                &json!({"operation_id":invalid,"mcp_startup_evidence":{"operation_id":invalid}})
            )
            .is_err()
        );
    }
    for bad in [
        json!({"operation_id":"x","mcp_startup_evidence":{}}),
        json!({"mcp_startup_evidence":{"operation_id":"x"}}),
        json!({"operation_id":"x","mcp_startup_evidence":{"operation_id":"y"}}),
        json!({"operation_id":1,"mcp_startup_evidence":{"operation_id":1}}),
    ] {
        assert!(validate_inputs(&t, &old, &bad).is_err());
    }
    for valid in ["operation-1", "a._-", &"x".repeat(128)] {
        validate_inputs(
            &t,
            &old,
            &json!({"operation_id":valid,"mcp_startup_evidence":{"operation_id":valid}}),
        )
        .unwrap();
    }
    let guide = json!({"id":"capture_guide","command":{"parameters":{"requiredInputs":["operation_id","resolved_guide_surface"]}}});
    validate_inputs(&guide,&old,&json!({"operation_id":"guide-operation-2","resolved_guide_surface":{"version":"0.3.283-beta"}})).unwrap();
}
#[test]
fn plan_contract_checks_each_field_and_roundtrips_only_command_schema() {
    let mut w = graph("firstPass");
    w["runtimeBinding"] = json!("rust-ao");
    w["nodes"]["a"]["stepKind"] = json!("plan");
    w["nodes"]["a"]["plan"] = json!({"inputPaths":["topic"],"resultFile":"plan.json","requiredEvidence":["evidence"],"applyMode":"atomic","weaveBackTargetNodeId":"end"});
    let copy: V = serde_json::from_str(&w.to_string()).unwrap();
    assert_eq!(copy, w);
    validate(&copy, "rust-ao").unwrap();
    for (key, v) in [
        ("inputPaths", json!([])),
        ("inputPaths", json!([" "])),
        ("resultFile", json!(" ")),
        ("requiredEvidence", json!([])),
        ("applyMode", json!("manual")),
        ("weaveBackTargetNodeId", json!("missing")),
    ] {
        let mut bad = w.clone();
        bad["nodes"]["a"]["plan"][key] = v;
        assert!(plan::validate(&bad).is_err(), "{key}");
    }
    w["nodes"]["a"]
        .as_object_mut()
        .unwrap()
        .remove("targetNodeId");
    w["nodes"]["a"]["plan"]
        .as_object_mut()
        .unwrap()
        .remove("weaveBackTargetNodeId");
    assert!(
        plan::validate(&w)
            .unwrap_err()
            .to_string()
            .contains("targetNodeId")
    );
    let schema: V = serde_json::from_str(include_str!("../native/workflow.schema.json")).unwrap();
    for kind in ["command", "expr", "tbr"] {
        assert_eq!(
            schema["nodeFields"][kind]
                .as_array()
                .unwrap()
                .contains(&json!("plan")),
            kind == "command"
        );
    }
}

#[test]
fn rejection_rolls_back_aggregate_and_records_only_payload_keys() {
    let mut w = graph("firstPass");
    start(&mut w);
    let catalog = validate(&w, "rust-so").unwrap();
    w["nodes"]["a"]["satisfiesGateIds"] = json!(["gate.review"]);
    w["validation"] = json!({"gates":{"gate.review":{"requiredOutputFamilies":["missing_family"],"valueSemantics":{"missing_family":"nonEmptyObject"}}}});
    // A fresh graph is now rejected statically. Exercise the separate
    // runtime guard on an already-waiting snapshot with the same bad gate.
    assert!(
        validate(&w, "rust-so")
            .err()
            .unwrap()
            .to_string()
            .contains("missing_family")
    );
    w["activeWaitGroups"][0]["aggregatedContext"] = json!({"prior_result":"keep-me"});
    w["activeWaitGroups"][0]["entries"].as_array_mut().unwrap().insert(0,json!({
        "transitionId":"b","waitId":"prior","completed":true,"passed":true,"payload":{"prior_result":"keep-me"}
    }));
    let snapshot = w["activeWaitGroups"].clone();
    let submitted = issue(&w, "a", "top-secret");
    advance(&mut w, catalog, Some(submitted), false, &mut |_| Ok(())).unwrap();
    assert_eq!(w["activeWaitGroups"], snapshot);
    assert_eq!(w["status"], "waitingExternal");
    assert_eq!(w["context"], json!({}));
    assert_eq!(
        w["lastGateEvaluation"]["failedCheck"],
        "missing_output_family"
    );
    let event = w["history"].as_array().unwrap().last().unwrap();
    assert_eq!(
        event["contextChanges"]["received_payload_top_level_keys"],
        json!(["answer"])
    );
    assert!(!event.to_string().contains("top-secret"));
    w["validation"]["gates"]["gate.review"]["requiredOutputFamilies"] = json!([]);
    send(&mut w, "a", "fixed");
    assert_eq!(w["status"], "succeeded");
    assert_eq!(w["context"], json!({"result":{"a":"fixed"}}));
}
#[test]
fn permitted_container_and_flat_updates_reject_ambiguous_representations() {
    let c = ContextCatalog::from_json(
        r#"[{"path":"review.approved","type":"boolean","nullable":false}]"#,
    )
    .unwrap();
    for (context, ok) in [
        (json!({"review":{"approved":true}}), true),
        (json!({"review.approved":false}), true),
        (json!({"unlisted":"x"}), false),
        (json!({"review.approved":"yes"}), false),
        (
            json!({"review":{"approved":true},"review.approved":false}),
            false,
        ),
    ] {
        let w = json!({"context":context,"contractBinding":{}});
        assert_eq!(
            validate_delta(&w, &c, context.as_object().unwrap(), Path::new("w.json")).is_ok(),
            ok,
            "{context}"
        );
    }
    let mut existing = json!({"review.approved":true});
    set_output(&mut existing, "review.approved", json!(false)).unwrap();
    assert_eq!(existing, json!({"review.approved":false}));
}
#[test]
fn filters_only_undeclared_payload_fields_and_preserves_nested_transport() {
    let (_, c) = fields();
    let mut t = projection("target");
    t["command"]["parameters"]["resumeOutputKey"] = json!("wire.answer");
    for (mut payload, n) in [
        (json!({"wire":{"answer":null},"run_id":"x"}), 0),
        (json!({"wire.answer":"ready","unknown":1}), 1),
        (json!({"mirror":"ok","x":"first","y":"second"}), 2),
    ] {
        let warnings = admission::filter_payload(&c, &t, &mut payload);
        assert_eq!(warnings.len(), n);
        for bad in ["unknown", "x", "y"] {
            assert!(payload.get(bad).is_none());
        }
        assert!(!payload.as_object().unwrap().is_empty());
    }
}
#[test]
fn bounded_list_and_serialized_semantic_version_persist_through_state_update() {
    let mut w = graph("firstPass");
    w["context"] =
        json!({"version":"1.2.3","timestamp":"2026-08-24T05:34:05+00:00","values":["accepted"]});
    w["nodes"]["a"]["stepKind"] = json!("stateUpdate");
    w["nodes"]["a"]
        .as_object_mut()
        .unwrap()
        .remove("outputPath");
    w["nodes"]["a"]["command"] = json!({"kind":"nativeCode","name":"state.update","parameters":{"updates":{"test_result":"written"}}});
    w["nodes"]["a"]["passExpression"] =
        json!({"source":"return (#ctx:list('values') > 0) == true"});
    let c = ContextCatalog::from_json(
        r#"[{"path":"values","type":"array","itemType":"string","nullable":false}]"#,
    )
    .unwrap();
    advance(&mut w, c, None, false, &mut |_| Ok(())).unwrap();
    let w: V = serde_json::from_str(&w.to_string()).unwrap();
    assert_eq!(w["status"], "succeeded");
    assert_eq!(w["context"]["test_result"], "written");
    assert_eq!(w["context"]["version"], "1.2.3");
    assert_eq!(w["context"]["timestamp"], "2026-08-24T05:34:05+00:00");
}
#[test]
fn bound_catalog_parses_primitives_maps_suggestions_and_numeric_limits() {
    let decl = json!({"context_fields":{"schemaVersion":"loom.context-fields.v1","fields":[
     {"path":"review.approved","type":"boolean","nullable":false,"owner":"user","description":"Approval","allowed_values":[true,false],"suggested_values":[{"value":true}]},
     {"path":"review.labels","type":"array","itemType":"string","nullable":false,"owner":"agent","description":"Labels"},
     {"path":"review.count","type":"integer","nullable":false,"owner":"agent","description":"Count","minimum":0,"maximum":2},
     {"path":"review.results","type":"object","valueType":"boolean","nullable":true,"owner":"runtime","description":"Map"},
     {"path":"settings","type":"object","nullable":false,"owner":"caller","description":"Settings","allowed_values":[{"a":1,"b":2}]}
    ]}});
    let c = load_context_catalog(&decl, Path::new("contract.json")).unwrap();
    assert_eq!(c.owner("review.results.answer"), Some("runtime"));
    assert!(!c.field_spec("review.results.answer").unwrap().nullable);
    c.validate_data(&json!({"review":{"count":0,"labels":["valid"],"approved":true,"results":{"answer":false}},"settings":{"b":2,"a":1}})).unwrap();
    for wrong in [
        json!({"review.count":-1}),
        json!({"review.count":3}),
        json!({"settings":{"b":3,"a":1}}),
        json!({"review":{"results":{"answer":null}}}),
        json!({"review":{"results":{"answer":"yes"}}}),
    ] {
        assert!(c.validate_data(&wrong).is_err());
    }
}
#[test]
fn catalog_rejects_invalid_schemas_paths_types_and_suggestion_values() {
    let path = Path::new("contract.json");
    let row = json!({"path":"choice","type":"boolean","nullable":false,"owner":"user","description":"Choice"});
    let base = json!({"context_fields":{"schemaVersion":"loom.context-fields.v1","fields":[row]}});
    assert!(load_context_catalog(&json!({"name":"missing"}), path).is_err());
    let mut doc = base.clone();
    doc["context_fields"]["schemaVersion"] = json!("v9");
    assert!(load_context_catalog(&doc, path).is_err());
    doc = base.clone();
    doc["context_fields"]["fields"] = json!([row, row]);
    assert!(load_context_catalog(&doc, path).is_err());
    for patch in [
        json!({"path":"a[0]"}),
        json!({"path":"topic "}),
        json!({"type":"other"}),
        json!({"type":"array"}),
        json!({"suggested_values":[{"value":"true"}]}),
        json!({"suggested_values":[{"value":null}]}),
        json!({"allowed_values":[true],"suggested_values":[{"value":false}]}),
        json!({"type":"integer","minimum":3,"maximum":2}),
        json!({"valueType":"string"}),
        json!({"suggested_values":[{}]}),
    ] {
        let mut doc = base.clone();
        doc["context_fields"]["fields"][0]
            .as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        assert!(load_context_catalog(&doc, path).is_err(), "{patch}");
    }
}
#[test]
fn catalog_has_dedicated_limits_and_accepts_current_bootstrap_owner() {
    for count in [300, 512, 513] {
        let rows:Vec<_>=(0..count).map(|i|json!({"path":format!("field_{i}"),"type":"integer","nullable":false,"description":"Count"})).collect();
        let doc =
            json!({"context_fields":{"schemaVersion":"loom.context-fields.v1","fields":rows}});
        assert_eq!(
            load_context_catalog(&doc, Path::new("contract.json")).is_ok(),
            count <= 512
        );
    }
    for size in [40 * 1024, 256 * 1024] {
        let doc = json!({"context_fields":{"schemaVersion":"loom.context-fields.v1","fields":[{"path":"name","type":"string","nullable":false,"description":"x".repeat(size)}]}});
        assert_eq!(
            load_context_catalog(&doc, Path::new("contract.json")).is_ok(),
            size < 256 * 1024
        );
    }
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(
        "../../../.agents/skills/loom-skill-enhancement/assets/so-workflow/contract.lua.json",
    );
    let current: V = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert!(
        current["context_fields"]["fields"]
            .as_array()
            .unwrap()
            .len()
            > 256
    );
    let c = load_context_catalog(&current, &path).unwrap();
    assert_eq!(c.owner("target_skill_path"), Some("user"));
}

#[test]
fn serial_plan_replay_with_or_without_attempt_id_preserves_terminal_state() {
    let mut w = graph("firstPass");
    w["nodes"]["a"]["stepKind"] = json!("plan");
    w["nodes"]["a"]["plan"] = json!({"inputPaths":["topic"],"resultFile":"plan.json","requiredEvidence":["answer"],"applyMode":"atomic"});
    start(&mut w);
    let mut r = issue(&w, "a", "planned");
    r["result_id"] = json!("plan-1");
    let wait = r.as_object_mut().unwrap().remove("wait_id").unwrap();
    tick(&mut w, Some(r.clone())).unwrap();
    assert_eq!(w["status"], "succeeded");
    let before = w.clone();
    tick(&mut w, Some(r.clone())).unwrap();
    assert_eq!(w, before);
    r["wait_id"] = wait;
    tick(&mut w, Some(r.clone())).unwrap();
    assert_eq!(w, before);
    for id in ["new", " ", "other"] {
        r["result_id"] = json!(id);
        assert!(tick(&mut w, Some(r.clone())).is_err());
        assert_eq!(w, before);
    }
}
#[test]
fn canonical_object_projection_does_not_repeat_wrapper_or_leak_transport() {
    let c=ContextCatalog::from_json(r#"[{"path":"review_round","type":"object","nullable":false},{"path":"review_round.findings","type":"array","itemType":"string","nullable":false},{"path":"review_findings","type":"array","itemType":"string","nullable":false}]"#).unwrap();
    let mut w = graph("firstPass");
    w["nodes"]["a"]["outputPath"] = json!("review_round");
    w["nodes"]["a"]["command"]["parameters"] = json!({"resumeOutputKey":"result","requiredInputs":["result"],"outputBindings":{"review_findings":"$context:review_round.findings"}});
    advance(&mut w, c.clone(), None, false, &mut |_| Ok(())).unwrap();
    let mut r = issue(&w, "a", "");
    r["payload"] = json!({"result":{"findings":["finding-1"]}});
    advance(&mut w, c, Some(r), false, &mut |_| Ok(())).unwrap();
    assert_eq!(w["status"], "succeeded");
    assert_eq!(
        w["context"],
        json!({"review_round":{"findings":["finding-1"]},"review_findings":["finding-1"]})
    );
}
#[test]
fn mutable_nested_json_clones_do_not_alias_context_or_command_inputs() {
    let mut w = graph("firstPass");
    let m = json!([[{"state":"original"},"value"]]);
    w["context"]["matrix"] = m.clone();
    w["nodes"]["a"]["command"]["parameters"]["matrix"] = m;
    let mut copy = w.clone();
    copy["context"]["matrix"][0][0]["state"] = json!("changed");
    copy["nodes"]["a"]["command"]["parameters"]["matrix"][0][0]["state"] = json!("changed");
    assert_eq!(w["context"]["matrix"][0][0]["state"], "original");
    assert_eq!(
        w["nodes"]["a"]["command"]["parameters"]["matrix"][0][0]["state"],
        "original"
    );
}

#[test]
fn cloning_the_workflow_keeps_each_contract_binding_field_independent() {
    let mut w = graph("firstPass");
    w["contractBinding"] = json!({"assetRootInput":"skill.root","assetRootPath":"C:/skills/example","path":"contract.json","format":"json"});
    let mut copy = w.clone();
    for key in ["assetRootInput", "assetRootPath", "path", "format"] {
        assert_eq!(w["contractBinding"][key], copy["contractBinding"][key]);
        copy["contractBinding"][key] = json!("replacement");
        assert_ne!(w["contractBinding"][key], copy["contractBinding"][key]);
    }
}

#[test]
fn local_gate_uses_output_families_and_falls_back_to_command_gate_ids() {
    for source in ["top", "fallback"] {
        for case in ["published", "pass_false", "missing", "empty"] {
            let mut w = graph("firstPass");
            group(&mut w)["transitionIds"] = json!(["a"]);
            w["nodes"].as_object_mut().unwrap().remove("b");
            let catalog = validate(&w, "rust-so").unwrap();
            let t = &mut w["nodes"]["a"];
            t["stepKind"] = json!("toolCall");
            t["outputPath"] = json!("artifact");
            t["command"] = json!({"kind":"tool","name":"echo","parameters":{"message":"ready"}});
            if case == "missing" {
                t["command"] = json!({"kind":"tool","name":"noop","parameters":{}});
            }
            if case == "empty" {
                t["command"]["parameters"]["message"] = json!(" ");
            }
            let mut g = json!({"passExpression":predicate_source(case!="pass_false"),"requiredOutputFamilies":[],"valueSemantics":{"artifact":"nonEmptyString"}});
            if source == "top" {
                t["satisfiesGateIds"] = json!(["gate.output"]);
                g["requiredHumanReviewableOutputFamilies"] = json!(["artifact"]);
                g["requiredMachineReadableOutputFamilies"] = json!(["artifact"]);
            } else {
                t["satisfiesGateIds"] = json!([]);
                t["command"]["parameters"]["satisfiesGateIds"] = json!(["gate.output"]);
                g["requiredOutputFamilies"] = json!(["artifact"]);
            }

            w["validation"] = json!({"gates":{"gate.output":g}});
            if case == "missing" {
                assert!(
                    validate(&w, "rust-so")
                        .err()
                        .unwrap()
                        .to_string()
                        .contains("gate.output")
                );
                // Keep the missing-value execution regression independent of admission.
                advance(&mut w, catalog, None, false, &mut |_| Ok(())).unwrap();
            } else {
                tick(&mut w, None).unwrap();
            }
            assert_eq!(
                w["status"],
                if case == "published" {
                    "succeeded"
                } else {
                    "failed"
                },
                "{source} {case}"
            );
            assert_eq!(w["lastGateEvaluation"]["gateId"], "gate.output");
            assert!(w["context"].get("gate_outputs_present").is_none());
            let report = &w["lastGateEvaluation"];
            match case {
                "pass_false" => assert_eq!(report["failedCheck"], "pass_expression"),
                "missing" => assert_eq!(report["missingOutputFamilies"], json!(["artifact"])),
                "empty" => assert_eq!(report["emptyOutputFamilies"], json!(["artifact"])),
                _ => assert_eq!(report["passed"], true),
            }
        }
    }
}

#[test]
fn external_whole_payload_requires_content_and_is_stored_once() {
    let mut w = graph("firstPass");
    w["nodes"]["a"]["command"]["parameters"] = json!({});
    w["nodes"]["a"]["outputPath"] = json!("review.subagent");
    start(&mut w);
    let mut r = issue(&w, "a", "");
    r["payload"] = json!({});
    let old = w.clone();
    assert!(
        tick(&mut w, Some(r.clone()))
            .unwrap_err()
            .to_string()
            .contains("must provide a non-empty result")
    );
    assert_eq!(w, old);
    r["payload"] = json!({"summary":"done"});
    tick(&mut w, Some(r)).unwrap();
    assert_eq!(
        w["context"]["review"]["subagent"],
        json!({"summary":"done"})
    );
    assert_eq!(w["status"], "succeeded");
}

#[test]
fn named_result_and_all_secondary_bindings_share_post_output_snapshot() {
    let c = ContextCatalog::from_json(
        r#"[
 {"path":"resolved.runtime","type":"object","owner":"agent","nullable":false},
 {"path":"resolved.runtime.version","type":"string","owner":"agent","nullable":false},
 {"path":"resolved.runtime_copy","type":"object","owner":"agent","nullable":false},
 {"path":"resolved.runtime_copy.version","type":"string","owner":"agent","nullable":false},
 {"path":"resolved.version_copy","type":"string","owner":"agent","nullable":false},
 {"path":"resolved.preflight","type":"string","owner":"agent","nullable":false},
 {"path":"runtime_preflight_result","type":"string","owner":"caller","nullable":false}
 ]"#,
    )
    .unwrap();
    let mut w = graph("firstPass");
    let tr = &mut w["nodes"]["a"];
    tr["stepKind"] = json!("waitResume");
    tr["outputPath"] = json!("resolved.runtime");
    tr["command"]["parameters"] = json!({"resumeOutputKey":"resolved_runtime.payload","requiredInputs":["resolved_runtime","runtime_preflight_result"],"outputBindings":{
 "resolved.runtime_copy":"$result","resolved.preflight":"$context:runtime_preflight_result","resolved.version_copy":"$context:resolved.runtime.version"}});
    advance(&mut w, c.clone(), None, false, &mut |_| Ok(())).unwrap();
    let mut r = issue(&w, "a", "");
    r["payload"] =
        json!({"runtime_preflight_result":"ok","resolved_runtime":{"payload":{"version":"1.2.3"}}});
    advance(&mut w, c, Some(r), false, &mut |_| Ok(())).unwrap();
    assert_eq!(w["status"], "succeeded");
    assert_eq!(
        w["context"],
        json!({"runtime_preflight_result":"ok","resolved":{"runtime":{"version":"1.2.3"},"runtime_copy":{"version":"1.2.3"},"version_copy":"1.2.3","preflight":"ok"}})
    );
}

#[test]
fn draft_and_failed_ticks_cannot_publish_success_history() {
    for status in ["drafting", "readyToStart"] {
        let mut w = graph("firstPass");
        w["status"] = json!(status);
        let t = &mut w["nodes"]["a"];
        t["stepKind"] = json!("toolCall");
        t["command"] = json!({"kind":"tool","name":"noop","parameters":{}});
        t["passExpression"] = predicate_source(false);
        let before = w.clone();
        if status == "drafting" {
            assert!(tick(&mut w, None).is_err());
            assert_eq!(w, before);
        } else {
            tick(&mut w, None).unwrap();
            assert_eq!(w["status"], "failed");
            assert_eq!(w["history"][0]["status"], "failed");
        }
        assert!(
            !list(&w, "history")
                .unwrap()
                .iter()
                .any(|entry| entry["status"] == "succeeded")
        );
    }
}

#[test]
fn failed_resume_persistence_preserves_original_evidence_until_confirmed_retry() {
    let dir = std::env::temp_dir().join(format!("loom-save-rollback-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let file = dir.join("w.json");
    let events = dir.join("w.json.events.jsonl");
    let result = dir.join("r.json");
    let w = graph("firstPass");
    fs::write(&file, w.to_string()).unwrap();
    execute_command(
        &["skill", "run", "--workflow-file", file.to_str().unwrap()].map(String::from),
        Surface::Legacy,
    )
    .unwrap();
    let waiting = fs::read(&file).unwrap();
    let prior = fs::read(&events).unwrap();
    let r = issue(&serde_json::from_slice(&waiting).unwrap(), "a", "approved");
    fs::write(&result, r.to_string()).unwrap();
    let submit = || {
        execute_command(
            &[
                "skill",
                "resume",
                "--workflow-file",
                file.to_str().unwrap(),
                "--result-file",
                result.to_str().unwrap(),
            ]
            .map(String::from),
            Surface::Legacy,
        )
    };
    let temporary = dir.join(format!("w.json.loom-{}.tmp", std::process::id()));
    fs::write(&temporary, "unavailable").unwrap();
    let error = submit().unwrap_err();
    assert_eq!(
        error.downcast_ref::<std::io::Error>().unwrap().kind(),
        std::io::ErrorKind::AlreadyExists
    );
    assert_eq!(fs::read(&file).unwrap(), waiting);
    assert_eq!(fs::read(&events).unwrap(), prior);
    fs::remove_file(temporary).unwrap();
    submit().unwrap();
    let saved: V = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    let copied = saved.clone();
    assert_eq!(copied["status"], "succeeded");
    assert_eq!(
        copied["executionEvents"][1]["from_status"],
        "waitingExternal"
    );
    assert_eq!(copied["executionEvents"][1]["to_status"], "succeeded");
    assert_eq!(
        list(&copied, "history")
            .unwrap()
            .iter()
            .filter(|e| e["nodeId"] == "a" && e["status"] == "succeeded")
            .count(),
        1
    );
    assert_eq!(fs::read_to_string(events).unwrap().lines().count(), 2);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn typed_wait_correlation_is_captured_once_and_rejects_a_different_submission() {
    for binding in ["rust-so", "rust-ao"] {
        for (value, expected) in [
            (json!("request"), "request"),
            (json!(false), "False"),
            (json!(true), "True"),
            (json!(51), "51"),
            (V::Null, ""),
        ] {
            let mut w = graph("firstPass");
            w["runtimeBinding"] = json!(binding);
            w["nodes"]["start"]["correlationKeyPath"] = json!("request.id");
            w["context"] = json!({"request":{"id":value}});
            start(&mut w);
            assert_eq!(w["activeWaitGroups"][0]["correlationKey"], expected);
            let before = w.clone();
            let mut r = issue(&w, "a", "approved");
            for invalid in [V::Null, json!(0), json!("wrong")] {
                r["correlation_key"] = invalid;
                assert!(
                    tick(&mut w, Some(r.clone()))
                        .unwrap_err()
                        .to_string()
                        .contains("correlation_key")
                );
                assert_eq!(w, before);
            }
            r["correlation_key"] = json!(expected);
            tick(&mut w, Some(r)).unwrap();
            assert_eq!(w["status"], "succeeded");
        }
    }
}
#[test]
fn legacy_wait_without_correlation_key_keeps_its_previous_wire_shape() {
    let mut w = graph("firstPass");
    start(&mut w);
    assert!(w["activeWaitGroups"][0].get("correlationKey").is_none());
    w["nodes"]["start"]["correlationKeyPath"] = json!("request.id");
    send(&mut w, "a", "approved");
    assert_eq!(w["status"], "succeeded");
}

#[test]
fn manifest_projection_preserves_unrelated_route_evidence_and_requires_review() {
    let c = ContextCatalog::from_json(
        r#"[
        {"path":"completion_manifest_reference","type":"string","owner":"agent","nullable":false},
        {"path":"completion_manifest_md","type":"string","owner":"agent","nullable":false},
        {"path":"review_fix_loop_evidence","type":"string","owner":"agent","nullable":false}
    ]"#,
    )
    .unwrap();
    let t = json!({"stepKind":"waitResume","outputPath":"completion_manifest_reference",
        "command":{"parameters":{"resumeOutputKey":"path","outputBindings":{
            "completion_manifest_md":"$result","review_fix_loop_evidence":"$context:review_fix_loop_evidence"}}}});
    for existing in [
        json!("route.json"),
        json!({"path":"saved"}),
        json!(["previous", "current"]),
    ] {
        let mut w = json!({"context":{"route_output_gate_evidence":existing}});
        let before = w.clone();
        let p = json!({"path":"complete.md"});
        assert!(project(&c, &mut w, &t, &p).is_err());
        assert_eq!(w, before);
        w["context"]["review_fix_loop_evidence"] = json!("verified");
        project(&c, &mut w, &t, &p).unwrap();
        assert_eq!(
            w["context"],
            json!({"route_output_gate_evidence":existing,
            "completion_manifest_reference":"complete.md","completion_manifest_md":"complete.md",
            "review_fix_loop_evidence":"verified"})
        );
    }
}
