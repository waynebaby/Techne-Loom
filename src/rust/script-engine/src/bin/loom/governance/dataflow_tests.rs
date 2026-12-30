use super::tests::governed;
use super::*;
use serde_json::json;

fn report(w: &V) -> V {
    dataflow_report(w, "test")
}
fn row<'a>(report: &'a V, id: &str) -> &'a V {
    report["transitions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["transitionId"] == id)
        .unwrap()
}
fn reader() -> V {
    let mut w = governed();
    w["nodes"]["write"] = json!({"id":"write","$kind":"expr","stepKind":"conditionBranch",
        "targetNodeId":"end","terminalRoutes":["default"],"satisfiesGateIds":["complete"]});
    w["startNodeId"] = json!("before");
    w["nodes"]["before"] = json!({"groups":[{"transitionIds":["seed"]}]});
    w["nodes"]["seed"] = json!({"id":"seed","stepKind":"stateUpdate","targetNodeId":"s",
        "command":{"name":"state.update","parameters":{"updates":{"answer":"prior"}}},
        "publishesOutputFamilies":["answer"]});
    w
}

#[test]
fn prior_update_satisfies_read_only_gate_across_templates() {
    for template in ["so-governed-target-skill", "schema-demo", "generic", ""] {
        let mut w = reader();
        w["templateKind"] = json!(template);
        let r = report(&w);
        validate(&w).unwrap();
        assert_eq!(r["isResolved"], true);
        assert_eq!(row(&r, "write")["producedContextPaths"], json!([]));
        assert_eq!(row(&r, "seed")["producedContextPaths"], json!(["answer"]));
        assert_eq!(row(&r, "seed")["updatesKeys"], json!(["answer"]));
        assert_eq!(row(&r, "seed")["emitterKind"], "literalWriter");
    }
}

#[test]
fn gate_must_hold_at_each_consumer_not_just_one_publisher() {
    for key in [
        "requiredOutputFamilies",
        "requiredMachineReadableOutputFamilies",
        "requiredHumanReviewableOutputFamilies",
    ] {
        let mut w = governed();
        w["validation"]["gates"]["complete"] = json!({key:["answer"]});
        w["nodes"]["other"] = json!({"targetNodeId":"end","terminalRoutes":["default"],"satisfiesGateIds":["complete"],"stepKind":"conditionBranch"});
        w["nodes"]["s"]["groups"][0]["transitionIds"] = json!(["write", "other"]);
        let r = report(&w);
        assert!(validate(&w).is_err());
        assert_eq!(r["issues"][0]["transitionId"], "other");
        assert_eq!(r["issues"][0]["gateId"], "complete");
        assert_eq!(row(&r, "write")["unresolvedOutputFamilies"], json!([]));
        assert_eq!(
            row(&r, "other")["unresolvedOutputFamilies"],
            json!(["answer"])
        );
    }
}

#[test]
fn null_result_cannot_reuse_an_earlier_producer() {
    for (kind, params) in [
        ("stateUpdate", json!({"updates":{"answer":null}})),
        ("toolCall", json!({})),
        ("memoryWrite", json!({"updates":{"answer":null}})),
        ("toolCall", json!({"outputBindings":{"answer":"$result"}})),
    ] {
        let mut w = reader();
        let step = &mut w["nodes"]["write"];
        step["$kind"] = json!("command");
        step["stepKind"] = json!(kind);
        step["command"] = json!({"name":"noop","parameters":params});
        if params == json!({}) {
            step["outputPath"] = json!("answer");
        }
        assert!(validate(&w).is_err(), "{w}");
        assert_eq!(
            row(&report(&w), "write")["unresolvedOutputFamilies"],
            json!(["answer"])
        );
    }
}

#[test]
fn first_arrival_includes_exceptional_and_nested_timeout_edges() {
    for (route, target) in [
        ("noPassTargetStateId", json!("s")),
        ("errorHandlingTargetStateId", json!("s")),
        ("timeoutTargetStateId", json!("s")),
        ("timeoutTransition", json!({"targetNodeId":"s"})),
    ] {
        let mut w = reader();
        let g = &mut w["nodes"]["before"]["groups"][0];
        g["strategy"] = json!("whenAllPass");
        g["joinTargetStateId"] = json!("s");
        g[route] = target;
        assert!(validate(&w).is_err(), "{route}");
        assert_eq!(
            row(&report(&w), "write")["unresolvedOutputFamilies"],
            json!(["answer"])
        );
    }
}

#[test]
fn declarations_and_unreachable_producers_cannot_fill_gaps() {
    for key in ["publishesOutputFamilies", "publishesBlockedOutputFamilies"] {
        for nested in [false, true] {
            let mut w = reader();
            w["templateKind"] = json!("schema-demo");
            let step = &mut w["nodes"]["seed"];
            step["publishesOutputFamilies"] = json!([]);
            step["stepKind"] = json!("toolCall");
            step["command"] = json!({"kind":"tool","name":"noop","parameters":{}});
            let location = if nested {
                &mut step["command"]["parameters"]
            } else {
                step
            };
            location[key] = json!(["answer"]);
            let r = report(&w);
            assert!(validate(&w).is_err());
            assert_eq!(
                row(&r, "seed")["unresolvedOutputFamilies"],
                json!(["answer"])
            );
            assert_eq!(row(&r, "seed")["emitterKind"], "knownNull");
            assert_eq!(r["issues"].as_array().unwrap().len(), 2);
        }
    }
    let mut w = reader();
    w["startNodeId"] = json!("s");
    assert!(validate(&w).is_err());
    assert_eq!(row(&report(&w), "seed")["producedContextPaths"], json!([]));
}

#[test]
fn bindings_payload_and_gate_metadata_are_actual_writes() {
    let mut w = governed();
    let step = &mut w["nodes"]["write"];
    step["satisfiesGateIds"] = json!([]);
    step["publishesOutputFamilies"] = json!([]);
    let p = &mut step["command"]["parameters"];
    p["satisfiesGateIds"] = json!(["complete"]);
    p["publishesOutputFamilies"] = json!(["copy", "literal", "mirror"]);
    p["outputBindings"] = json!({"copy":"$result","literal":"ok","mirror":"$payload:value"});
    p["requiredInputs"] = json!(["transport"]);
    w["validation"]["gates"]["complete"] = json!({"requiredOutputFamilies":["answer","answer"],"requiredMachineReadableOutputFamilies":["copy"],"requiredHumanReviewableOutputFamilies":["literal"]});
    validate(&w).unwrap();
    let r = report(&w);
    assert_eq!(
        r["gateRequiredOutputFamilies"]["complete"],
        json!(["answer", "copy", "literal"])
    );
    let t = row(&r, "write");
    assert_eq!(t["satisfiedGateIds"], json!(["complete"]));
    assert_eq!(t["payloadPaths"], json!(["transport", "value"]));
    assert_eq!(
        t["producedContextPaths"],
        json!(["answer", "copy", "literal", "mirror"])
    );
    assert_eq!(
        t["publishedOutputFamilies"],
        json!(["copy", "literal", "mirror"])
    );
    assert_eq!(t["emitterKind"], "externalResult");
}

#[test]
fn nested_reads_intersect_paths_even_if_branches_write_different_levels() {
    for (parent, ok) in [
        (json!({"value":"ready"}), true),
        (json!({"value":false}), true),
        (json!({"other":1}), false),
        (json!({"value":null}), false),
        (json!("not an object"), false),
    ] {
        let mut w = reader();
        w["nodes"]["before"]["groups"][0]["transitionIds"] = json!(["seed", "other"]);
        w["nodes"]["seed"]["publishesOutputFamilies"] = json!([]);
        w["nodes"]["seed"]["command"]["parameters"]["updates"] = json!({"source":parent});
        w["nodes"]["other"] = json!({"targetNodeId":"s","stepKind":"stateUpdate",
            "command":{"parameters":{"updates":{"source.value":"other"}}}});
        w["nodes"]["write"]["command"] = json!({"name":"noop","parameters":{"outputBindings":{"answer":"$context:source.value"}}});
        w["nodes"]["write"]["stepKind"] = json!("toolCall");
        w["nodes"]["write"]["$kind"] = json!("command");
        assert_eq!(validate(&w).is_ok(), ok, "{w}");
        assert_eq!(report(&w)["isResolved"], ok);
    }
}

#[test]
fn invalid_gate_lists_never_produce_an_empty_success() {
    for bad in [json!("answer"), json!([""]), json!([4]), json!([null])] {
        let mut w = reader();
        w["validation"]["gates"]["complete"]["requiredOutputFamilies"] = bad;
        assert!(validate(&w).is_err());
        assert_eq!(report(&w)["isResolved"], false);
    }
}

#[test]
fn all_pass_requires_eligibility_not_just_membership() {
    for (writer, other, ok) in [
        ("return (true) == true", "optional", true),
        ("optional", "return (true) == true", false),
        ("optional", "other", false),
        ("same", "same", true),
    ] {
        let mut w = reader();
        w["nodes"]["before"]["groups"][0] = json!({"strategy":"whenAllPass","transitionIds":["seed","other"],"joinTargetStateId":"s"});
        for (id, guard, path) in [("seed", writer, "answer"), ("other", other, "separate")] {
            w["nodes"][id] = json!({"targetNodeId":"s","stepKind":"waitResume","outputPath":path,
              "guardExpression":{"source":guard},"command":{"parameters":{"resumeOutputKey":"result","projectionMode":"canonical"}}});
        }
        for order in [json!(["seed", "other"]), json!(["other", "seed"])] {
            w["nodes"]["before"]["groups"][0]["transitionIds"] = order;
            assert_eq!(validate(&w).is_ok(), ok, "{w}");
            assert_eq!(report(&w)["isResolved"], ok);
        }
    }
}

#[test]
fn predicates_cannot_masquerade_as_output_writers() {
    for (kind, params) in [
        ("stateUpdate", json!({"updates":{"answer":"claimed"}})),
        ("toolCall", json!({"message":"claimed"})),
        (
            "waitResume",
            json!({"resumeOutputKey":"v","projectionMode":"canonical"}),
        ),
        ("artifactEmit", json!({"path":"empty.txt"})),
    ] {
        let mut w = governed();
        let t = &mut w["nodes"]["write"];
        t["$kind"] = json!("expr");
        t["stepKind"] = json!(kind);
        t["command"] = json!({"name":"echo","parameters":params});
        assert!(validate(&w).is_err(), "{w}");
        assert_eq!(row(&report(&w), "write")["producedContextPaths"], json!([]));
    }
}

#[test]
fn local_writers_need_parameters_and_supported_tool_names() {
    for (kind, name, params, ok) in [
        ("artifactEmit", "artifact", json!({}), false),
        ("artifactEmit", "artifact", json!({"path":"  "}), false),
        (
            "artifactEmit",
            "artifact",
            json!({"path":"report.txt"}),
            true,
        ),
        ("memoryRead", "memory", V::Null, false),
        ("toolCall", "directory.list", json!({}), true),
    ] {
        let mut w = governed();
        let t = &mut w["nodes"]["write"];
        t["stepKind"] = json!(kind);
        t["command"] = json!({"name":name,"kind":"tool","parameters":params});
        assert_eq!(validate(&w).is_ok(), ok);
        assert_eq!(report(&w)["isResolved"], ok);
    }
}
