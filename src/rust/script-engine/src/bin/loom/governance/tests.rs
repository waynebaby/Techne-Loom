use super::*;
use crate::{VERSION, workflow};
use serde_json::json;

pub(crate) fn governed() -> V {
    json!({
        "taskType":"translate","workflowKind":"target_skill_business",
        "templateKind":"so-governed-target-skill","ownerSkillSlug":"sample-skill",
        "caseId":"case-1","runId":"run-1","context":{},"instanceId":"test",
        "runtimeVersion":VERSION,"runtimeBinding":"rust-so","status":"readyToStart",
        "expressionBinding":{"language":"lua","languageVersion":"5.4","contractId":"loom.expression.lua","contractVersion":"1"},
        "startNodeId":"s","currentNodeId":"s","endNodeId":"end",
        "nodes":{
          "s":{"$kind":"state","id":"s","workflowPhase":"Intake","groups":[{"id":"g","transitionIds":["write"]}]},
          "write":{"$kind":"command","id":"write","stepKind":"waitResume","command":{"kind":"tool","name":"host",
              "parameters":{"resumeOutputKey":"value","projectionMode":"canonical","requiredInputs":["value"]}},
              "guardExpression":{"source":"return (true) == true"},"passExpression":{"source":"return (true) == true"},
              "targetNodeId":"end","outputPath":"answer","terminalRoutes":["default"],"satisfiesGateIds":["complete"],
              "publishesOutputFamilies":["answer"]},
          "end":{"$kind":"state","id":"end","workflowPhase":"Delivery","groups":[]}
        },
        "validation":{"gates":{"complete":{"requiredOutputFamilies":["answer"]}},"routes":{"default":{"requiredTerminalGateIds":["complete"]}}}
    })
}

#[test]
fn identity_roundtrips_and_preserves_owned_cases() {
    let value = governed();
    let mut copy: V = serde_json::from_slice(&serde_json::to_vec(&value).unwrap()).unwrap();
    assert_eq!(value, copy);
    workflow::validate(&copy, "rust-so").unwrap();
    for key in [
        "caseId",
        "runId",
        "workflowKind",
        "taskType",
        "ownerSkillSlug",
    ] {
        assert_eq!(copy[key], value[key]);
    }
    copy["taskType"] = json!("skill_enhancement");
    assert!(validate(&copy).is_err());
    for kind in ["so_self_bootstrap", "target_skill_enhancement"] {
        copy["workflowKind"] = json!(kind);
        validate(&copy).unwrap();
        for task in ["translate", "model_generation", "requirement_generation"] {
            let mut wrong = copy.clone();
            wrong["taskType"] = json!(task);
            let err = validate(&wrong).unwrap_err().to_string();
            assert!(err.contains("taskType/workflowKind") && err.contains(task));
        }
    }
    for key in ["caseId", "runId", "workflowKind", "taskType"] {
        for bad in [json!(" "), json!(false), V::Null] {
            let mut wrong = value.clone();
            wrong[key] = bad;
            assert!(validate(&wrong).is_err());
        }
    }
}
#[test]
fn business_route_forbids_enhancement_outputs_and_roles() {
    for key in ["publishesOutputFamilies", "publishesBlockedOutputFamilies"] {
        for family in ENHANCEMENT_OUTPUTS {
            let mut v = governed();
            v["nodes"]["write"][key] = json!([family]);
            assert!(validate(&v).unwrap_err().to_string().contains(family));
        }
    }
    let mut w = governed();
    w["nodes"]["write"]["command"]["parameters"]["subagentRelativePath"] =
        json!("assets/agents/loom-skill-enhancement-review.agent.md");
    assert!(
        validate(&w)
            .unwrap_err()
            .to_string()
            .contains("enhancement subagents")
    );
}
#[test]
fn owner_directory_and_filename_are_both_checked() {
    let w = governed();
    for hidden in [".agents", ".claude"] {
        let root = Path::new(hidden).join("skills/sample-skill/assets/so-workflow");
        let path = root.join("sample-skill--start.json");
        workflow::validate_file(&w, &path).unwrap();
        for owner in ["other", "", "sample-Skill"] {
            assert!(workflow::validate_file(&json!({"ownerSkillSlug":owner}), &path).is_err());
        }
        for name in [
            "sample-skill-start.json",
            "sample-skill--.json",
            "sample-skill--test.txt",
            "other--test.json",
        ] {
            assert!(workflow::validate_file(&w, &root.join(name)).is_err());
        }
    }
    workflow::validate_file(
        &json!({"templateKind":"schema-demo"}),
        Path::new("workflow.demo.json"),
    )
    .unwrap();
}

#[test]
fn canonical_structural_fields_and_phases_are_validated_on_load() {
    for key in ["maxRetry", "succeedExpression"] {
        let mut w = governed();
        w["nodes"]["write"][key] = json!(1);
        assert!(validate(&w).unwrap_err().to_string().contains(key));
    }
    for retry in [json!(-1), json!("1"), json!(0.5), V::Null] {
        let mut w = governed();
        w["nodes"]["write"]["maxRetries"] = retry;
        assert!(validate(&w).is_err());
    }
    for value in [json!(""), json!(" "), V::Null] {
        let mut w = governed();
        w["nodes"]["end"]["workflowPhase"] = value;
        assert!(validate(&w).is_err());
    }
}

#[test]
fn terminal_routes_require_reachable_gate_publishers() {
    validate(&governed()).unwrap();
    for pointer in [
        "/validation",
        "/validation/gates",
        "/validation/routes",
        "/nodes/write/satisfiesGateIds",
        "/nodes/write/terminalRoutes",
        "/validation/routes/default/requiredTerminalGateIds",
        "/nodes/s/groups/0/transitionIds",
    ] {
        let mut w = governed();
        *w.pointer_mut(pointer).unwrap() = V::Null;
        assert!(validate(&w).is_err(), "{pointer}");
    }
    let mut w = governed();
    w["nodes"]["write"]["publishesBlockedOutputFamilies"] = json!(["answer"]);
    assert!(validate(&w).is_err());
    w["nodes"]["write"]["blockedRoutes"] = json!(["default"]);
    w["validation"]["routes"]["default"]["requiredBlockedGateIds"] = json!(["blocked"]);
    w["validation"]["gates"]["blocked"] = json!({"requiredOutputFamilies":["answer"]});
    assert!(validate(&w).is_err());
    w["nodes"]["write"]["satisfiesGateIds"] = json!(["complete", "blocked"]);
    validate(&w).unwrap();
    w["nodes"]["write"]["publishesBlockedOutputFamilies"] = json!([]);
    assert!(validate(&w).unwrap_err().to_string().contains("answer"));
}

#[test]
fn asks_cannot_own_runtime_fields_or_blocked_routes() {
    let mut w = governed();
    w["nodes"]["write"]["stepKind"] = json!("askUser");
    w["nodes"]["write"]["command"]["parameters"]["ownedInputMode"] = json!("user");
    w["validation"]["declaredUserOwnedFields"] = json!(["value"]);
    validate(&w).unwrap();
    for (key, value) in [
        ("reservedRuntimeOwnedFields", json!(["value"])),
        ("declaredUserOwnedFields", json!([])),
        ("declaredUserOwnedFields", json!(["another"])),
    ] {
        let mut wrong = w.clone();
        wrong["validation"][key] = value;
        assert!(validate(&wrong).is_err());
    }
    w["nodes"]["write"]["blockedRoutes"] = json!(["default"]);
    assert!(validate(&w).is_err());
}

#[test]
fn projection_mode_and_result_key_must_agree() {
    for mode in ["nested", "", "other"] {
        let mut w = governed();
        w["nodes"]["write"]["command"]["parameters"]["projectionMode"] = json!(mode);
        assert!(validate(&w).is_err());
    }
    let mut w = governed();
    w["nodes"]["write"]["command"]["parameters"]["resumeOutputKey"] = V::Null;
    assert!(validate(&w).is_err());
    w["nodes"]["write"]["command"]["parameters"]["projectionMode"] = json!("legacyNested");
    validate(&w).unwrap();
}

#[test]
fn real_emitters_require_a_concrete_result() {
    for (name, parameters, produces) in [
        ("noop", json!({"updates":{"answer":"unrelated"}}), false),
        ("unknown", json!({}), false),
        ("echo", json!({}), false),
        ("echo", json!({"message":null}), false),
        ("echo", json!({"message":false}), true),
        ("ls", json!({}), true),
        ("write-file", json!({"path":" "}), false),
        ("write-file", json!({"path":"answer.txt"}), true),
    ] {
        let mut w = governed();
        let step = &mut w["nodes"]["write"];
        step["stepKind"] = json!("toolCall");
        step["command"] = json!({"kind":"tool","name":name,"parameters":parameters});
        step["command"]["parameters"]["outputBindings"] = json!({"copy":"$result"});
        step["publishesOutputFamilies"] = json!(["answer", "copy"]);
        assert_eq!(validate(&w).is_ok(), produces, "{w}");
        w["templateKind"] = json!("generic");
        assert_eq!(validate(&w).is_ok(), produces, "{w}");
    }
}

#[test]
fn gate_requires_concrete_value_even_if_transition_claims_nothing() {
    let mut w = governed();
    let node = &mut w["nodes"]["write"];
    node["publishesOutputFamilies"] = json!([]);
    node["stepKind"] = json!("toolCall");
    node["command"] = json!({"name":"noop","kind":"tool"});
    assert!(
        validate(&w)
            .unwrap_err()
            .to_string()
            .contains("gate complete")
    );
    for set in [
        "requiredOutputFamilies",
        "requiredHumanReviewableOutputFamilies",
        "requiredMachineReadableOutputFamilies",
    ] {
        let mut w = governed();
        w["validation"]["gates"]["complete"][set] = json!(["absent"]);
        assert!(validate(&w).unwrap_err().to_string().contains("absent"));
    }
}

#[test]
fn state_and_memory_writers_prove_only_covered_updates() {
    for kind in ["stateUpdate", "memoryWrite"] {
        for (updates, valid) in [
            (json!({}), false),
            (json!({"answer":null}), false),
            (json!({"other":1}), false),
            (json!({"answer":false}), true),
        ] {
            let mut w = governed();
            let n = &mut w["nodes"]["write"];
            n["stepKind"] = json!(kind);
            n["command"]["parameters"] =
                json!({"updates":updates,"outputBindings":{"copy":"$result"}});
            n["publishesOutputFamilies"] = json!(["copy", "answer"]);
            assert_eq!(validate(&w).is_ok(), valid);
        }
    }
}

#[test]
fn external_bindings_use_current_output_and_declared_payload() {
    for (source, ok) in [
        ("$context:answer.summary", true),
        ("$payload:value.child", true),
        ("$payload:undeclared", false),
        ("$context:copy", false),
        ("$result", true),
    ] {
        let mut w = governed();
        w["nodes"]["write"]["command"]["parameters"]["outputBindings"] = json!({"copy":source});
        w["nodes"]["write"]["publishesOutputFamilies"] = json!(["copy"]);
        assert_eq!(validate(&w).is_ok(), ok, "{source}");
    }
}

#[test]
fn initial_context_matches_flat_and_nested_lookup_without_coercion() {
    let mut ctx =
        json!({"probe":{"value":"ok","nothing":null,"flag":false,"items":[1],"empty":{}}});
    for (key, ok) in [
        ("probe.value", true),
        ("probe.missing", false),
        ("probe.nothing", false),
        ("probe.flag", true),
        ("probe.items", true),
        ("probe.items.0", false),
        ("probe.value.child", false),
        ("probe.empty.missing", false),
    ] {
        assert_eq!(non_null(&ctx, key), ok);
    }
    ctx["probe.value"] = V::Null;
    assert!(!non_null(&ctx, "probe.value"));
    ctx["probe.value"] = json!("flat");
    assert!(non_null(&ctx, "probe.value"));
}

#[test]
fn guaranteed_producers_intersect_branches_and_ignore_unreachable_sources() {
    let mut w = governed();
    let nodes = &mut w["nodes"];
    nodes["write"]["command"]["parameters"]["outputBindings"] =
        json!({"copy":"$context:earlier.value"});
    nodes["write"]["publishesOutputFamilies"] = json!(["copy"]);
    nodes["prepare"] = json!({"targetNodeId":"s","outputPath":"earlier","stepKind":"waitResume","command":{"parameters":{"projectionMode":"canonical","resumeOutputKey":"value"}}});
    nodes["bypass"] = json!({"targetNodeId":"s","stepKind":"toolCall","command":{"name":"noop"}});
    nodes["pre"] = json!({"groups":[{"transitionIds":["prepare"]}]});
    nodes["unreachable"] = json!({"groups":[{"transitionIds":["bypass"]}]});
    w["startNodeId"] = json!("pre");
    validate(&w).unwrap();
    w["nodes"]["pre"]["groups"][0]["transitionIds"] = json!(["prepare", "bypass"]);
    assert!(validate(&w).is_err());
    w["context"] = json!({"earlier":{"other":1}});
    assert!(validate(&w).is_err());
    w["context"]["earlier"]["value"] = json!(false);
    validate(&w).unwrap();
}

#[test]
fn a_cycle_cannot_prove_its_own_first_iteration() {
    let mut w = governed();
    w["nodes"]["s"]["groups"][0]["transitionIds"] = json!(["write", "back"]);
    w["nodes"]["back"] = json!({"targetNodeId":"s","stepKind":"waitResume","command":{"parameters":{"projectionMode":"canonical","resumeOutputKey":"value"}},"outputPath":"evidence"});
    w["nodes"]["write"]["command"]["parameters"]["outputBindings"] =
        json!({"copy":"$context:evidence"});
    w["nodes"]["write"]["publishesOutputFamilies"] = json!(["copy"]);
    assert!(validate(&w).is_err());
    w["nodes"]["prepare"] = json!({"targetNodeId":"s","outputPath":"evidence","stepKind":"waitResume","command":{"parameters":{"projectionMode":"canonical","resumeOutputKey":"value"}}});
    w["nodes"]["pre"] = json!({"groups":[{"transitionIds":["prepare"]}]});
    w["startNodeId"] = json!("pre");
    validate(&w).unwrap();
}

#[test]
fn guard_and_pass_require_explicit_lua_decisions() {
    for key in ["guardExpression", "passExpression"] {
        for source in [
            "return true",
            "return 0",
            "return 'true'",
            "return (true) == 'true'",
        ] {
            let mut w = governed();
            w["nodes"]["write"][key]["source"] = json!(source);
            assert!(workflow::validate(&w, "rust-so").is_err());
        }
    }
}

#[test]
fn implicit_wrappers_cycles_unknown_markers_and_self_nested_results_do_not_compile() {
    let mut w = governed();
    w["nodes"]["write"]["command"]["parameters"] = json!({"requiredInputs":["answer"]});
    let error = validate(&w).unwrap_err().to_string();
    assert!(error.contains("implicit wrapper projection") && error.contains("resumeOutputKey"));
    for suffix in ["copy", "child.deep", "result.child"] {
        let mut w = governed();
        w["nodes"]["write"]["command"]["parameters"]["outputBindings"] =
            json!({format!("answer.{suffix}"):"$result"});
        let error = validate(&w).unwrap_err().to_string();
        assert!(error.contains("self-referential") && error.contains(suffix));
    }
    for bindings in [
        json!({"summary":"$context:report","report":"$context:summary"}),
        json!({"summary":"$unknown"}),
        json!({"summary":"$context:summary"}),
    ] {
        let mut w = governed();
        w["nodes"]["write"]["command"]["parameters"]["outputBindings"] = bindings;
        w["nodes"]["write"]["publishesOutputFamilies"] = json!(["summary"]);
        assert!(validate(&w).unwrap_err().to_string().contains("summary"));
    }
}

#[test]
fn blocked_gate_is_dedicated_and_must_be_satisfied_by_its_publisher() {
    let mut w = governed();
    w["nodes"]["write"]["blockedRoutes"] = json!(["default"]);
    w["nodes"]["write"]["publishesBlockedOutputFamilies"] = json!(["answer"]);
    w["validation"]["routes"]["default"]["requiredBlockedGateIds"] = json!(["complete"]);
    assert!(
        validate(&w)
            .unwrap_err()
            .to_string()
            .contains("dedicated blocked gate")
    );
    w["validation"]["gates"]["blocked"] = json!({"requiredOutputFamilies":["answer"]});
    w["validation"]["routes"]["default"]["requiredBlockedGateIds"] = json!(["blocked"]);
    assert!(validate(&w).is_err());
    w["nodes"]["write"]["satisfiesGateIds"] = json!(["complete", "blocked"]);
    validate(&w).unwrap();
    w["nodes"]["write"]["publishesBlockedOutputFamilies"] = json!([]);
    assert!(validate(&w).is_err());
}

#[test]
fn only_all_pass_can_prove_independent_outputs_at_a_group_join() {
    let mut w = governed();
    w["nodes"]["write"]["command"]["parameters"]["outputBindings"] =
        json!({"copy":"$context:before"});
    w["nodes"]["write"]["publishesOutputFamilies"] = json!(["copy"]);
    w["startNodeId"] = json!("pre");
    w["nodes"]["pre"] = json!({"groups":[{"strategy":"whenAllPass","transitionIds":["a","b"],"joinTargetStateId":"s"}]});
    for (id, path) in [("a", "before"), ("b", "other")] {
        w["nodes"][id] = json!({"stepKind":"waitResume","outputPath":path,"targetNodeId":"s","command":{"parameters":{"resumeOutputKey":"result","projectionMode":"canonical"}}});
    }
    validate(&w).unwrap();
    w["nodes"]["pre"]["groups"][0]["strategy"] = json!("whenExpression");
    assert!(validate(&w).is_err());
    w["nodes"]["pre"]["groups"][0]["transitionIds"] = json!(["a"]);
    validate(&w).unwrap();
    w["nodes"]["pre"]["groups"][0]["errorHandlingTargetStateId"] = json!("s");
    assert!(validate(&w).is_err());
}

#[test]
fn ungoverned_graphs_keep_legacy_noop_behavior_without_proving_a_result() {
    let mut w = governed();
    let node = &mut w["nodes"]["write"];
    node["stepKind"] = json!("toolCall");
    node["command"] =
        json!({"kind":"tool","name":"noop","parameters":{"outputBindings":{"answer":"$result"}}});
    assert!(validate(&w).is_err());
    w.as_object_mut().unwrap().remove("templateKind");
    assert!(validate(&w).is_err());
    // Legacy no-ops remain valid when they promise no gate or published output.
    w["validation"] = V::Null;
    w["nodes"]["write"]["satisfiesGateIds"] = json!([]);
    w["nodes"]["write"]["publishesOutputFamilies"] = json!([]);
    validate(&w).unwrap();
    assert!(writes(&w["nodes"]["write"], &Facts::new()).is_empty());
}

#[test]
fn repeated_guarded_local_steps_do_not_require_external_resume_projection() {
    for host in ["memoryRead", "stateUpdate", "toolCall"] {
        let mut w = governed();
        let params = &mut w["nodes"]["write"]["command"]["parameters"];
        params["hostStepKind"] = json!(host);
        params.as_object_mut().unwrap().remove("projectionMode");
        validate(&w).unwrap();
    }
}
