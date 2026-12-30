//! Sessionless Plan external-result admission and bookkeeping.
use super::*;

const CONSUMED_RESULT_IDS: &str = "plan.consumed_result_ids";

/// Match the managed PlanStepContractValidator for AO workflows.
pub(super) fn validate(workflow: &V) -> Result<()> {
    let nodes = workflow
        .get("nodes")
        .and_then(V::as_object)
        .ok_or("missing nodes")?;

    for (id, transition) in nodes {
        let step_is_plan = transition
            .get("stepKind")
            .is_some_and(|kind| kind == "plan");
        let is_command = transition
            .get("$kind")
            .is_some_and(|kind| kind == "command");
        let declared_plan = transition.get("plan").filter(|value| !value.is_null());

        if step_is_plan && !is_command {
            return Err(format!(
                "Plan transition '{id}' must be a command transition so its structured result can be applied."
            )
            .into());
        }
        if !is_command {
            continue;
        }
        if !step_is_plan {
            if declared_plan.is_some() {
                return Err(format!(
                    "Transition '{id}' declares a plan contract but its stepKind is '{}'.",
                    transition["stepKind"].as_str().unwrap_or("")
                )
                .into());
            }
            continue;
        }
        let Some(plan) = declared_plan else {
            return Err(format!("Plan transition '{id}' must declare a plan contract.").into());
        };
        if !plan.is_object() {
            return Err(format!("Plan transition '{id}' must declare a plan contract.").into());
        }

        let valid_paths = |key: &str| {
            plan.get(key).and_then(V::as_array).is_some_and(|paths| {
                !paths.is_empty()
                    && paths
                        .iter()
                        .all(|path| path.as_str().is_some_and(|value| !value.trim().is_empty()))
            })
        };
        let mut errors = Vec::new();
        if !valid_paths("inputPaths") {
            errors.push(format!(
                "Plan transition '{id}' must declare non-empty input paths. (plan/inputPaths)"
            ));
        }
        if plan["resultFile"]
            .as_str()
            .is_none_or(|s| s.trim().is_empty())
        {
            errors.push(format!(
                "Plan transition '{id}' must declare a resultFile. (plan/resultFile)"
            ));
        }
        if !valid_paths("requiredEvidence") {
            errors.push(format!("Plan transition '{id}' must declare non-empty required evidence paths. (plan/requiredEvidence)"));
        }
        let apply_mode = plan
            .get("applyMode")
            .map_or("atomic", |value| value.as_str().unwrap_or(""));
        if apply_mode != "atomic" {
            errors.push(format!(
                "Plan transition '{id}' uses unsupported applyMode '{apply_mode}'. (plan/applyMode)"
            ));
        }
        if !errors.is_empty() {
            return Err(errors.join(" ").into());
        }

        let target_node = transition["targetNodeId"]
            .as_str()
            .is_some_and(|value| !value.trim().is_empty());
        let weave_target = plan["weaveBackTargetNodeId"]
            .as_str()
            .filter(|value| !value.trim().is_empty());
        if !target_node && weave_target.is_none() {
            return Err(format!(
                "Plan transition '{id}' must declare a targetNodeId or weaveBackTargetNodeId."
            )
            .into());
        }
        if let Some(target) = weave_target
            && !nodes.contains_key(target)
        {
            return Err(format!(
                "Plan transition '{id}' references missing weave-back target node '{target}'."
            )
            .into());
        }
    }
    Ok(())
}

pub(super) fn is_plan(transition: &V) -> bool {
    transition["stepKind"] == "plan"
}

pub(super) fn result_id(result: &V) -> Option<&str> {
    result["result_id"]
        .as_str()
        .filter(|value| !value.trim().is_empty())
}

/// Call after validating execution_error/wait_id shape and before checking
/// status or pending waits. A replay of a consumed Plan result is idempotent.
pub(super) fn is_consumed_replay(workflow: &V, result: &V) -> bool {
    let Some(id) = result_id(result) else {
        return false;
    };
    if result.get("execution_error").is_some() {
        return false;
    }
    let Some(transition_id) = result["transition_id"].as_str() else {
        return false;
    };
    if !workflow["nodes"][transition_id]
        .get("stepKind")
        .is_some_and(|kind| kind == "plan")
    {
        return false;
    }
    workflow["context"][CONSUMED_RESULT_IDS]
        .as_array()
        .is_some_and(|values| values.iter().any(|value| value.as_str() == Some(id)))
}

/// Require the managed `result_id` only for a non-error result at a Plan wait.
pub(super) fn validate_result_id(transition: &V, result: &V) -> Result<Option<String>> {
    if !is_plan(transition) || result.get("execution_error").is_some() {
        return Ok(None);
    }
    result_id(result)
        .map(|value| Some(value.to_owned()))
        .ok_or_else(|| {
            format!(
                "Plan transition '{}' requires a non-empty result_id.",
                transition["id"].as_str().unwrap_or("")
            )
            .into()
        })
}

/// Record successful result IDs in the exact runtime-owned dotted context key
/// used by WorkflowExecutionCore. The caller chooses the correct point in the
/// serial/fan-out path to preserve managed success semantics.
pub(super) fn record_consumed(workflow: &mut V, transition: &V, result_id: &str) -> Result<()> {
    if !is_plan(transition) {
        return Ok(());
    }
    if result_id.trim().is_empty() {
        return Err("A non-empty Plan result id is required.".into());
    }
    if !workflow["context"].is_object() {
        workflow["context"] = json!({});
    }
    let context = workflow["context"]
        .as_object_mut()
        .ok_or("workflow context must be an object")?;
    let values = context
        .entry(CONSUMED_RESULT_IDS.to_owned())
        .or_insert_with(|| json!([]));
    if !values.is_array() {
        *values = json!([]);
    }
    let values = values
        .as_array_mut()
        .ok_or("invalid consumed Plan result IDs")?;
    if !values.iter().any(|value| value.as_str() == Some(result_id)) {
        values.push(json!(result_id));
    }
    Ok(())
}

/// Resolve the serial completion target used by WorkflowExecutionCore.
pub(super) fn weave_back_target(transition: &V) -> Option<&str> {
    transition["plan"]["weaveBackTargetNodeId"]
        .as_str()
        .filter(|value| !value.trim().is_empty())
}

/// Managed boundary output prefers Plan.InputPaths and Plan.ResultFile over
/// generic command parameters. Keep these helpers read-only for frame wiring.
pub(super) fn boundary_inputs(transition: &V) -> Vec<String> {
    if is_plan(transition)
        && let Some(inputs) = transition["plan"]["inputPaths"].as_array()
    {
        return inputs
            .iter()
            .filter_map(V::as_str)
            .map(str::to_owned)
            .collect();
    }
    transition["command"]["parameters"]["requiredInputs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(V::as_str)
        .map(str::to_owned)
        .collect()
}

pub(super) fn boundary_result_file(transition: &V) -> Option<&str> {
    is_plan(transition)
        .then(|| transition["plan"]["resultFile"].as_str())
        .flatten()
        .filter(|value| !value.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plan_requires_nonempty_result_id_but_error_result_does_not() {
        let transition = json!({"id":"transition.plan","stepKind":"plan"});
        assert!(
            validate_result_id(&transition, &json!({"payload":{}}))
                .unwrap_err()
                .to_string()
                .contains("result_id")
        );
        assert_eq!(
            validate_result_id(&transition, &json!({"result_id":" id-1 ","payload":{}})).unwrap(),
            Some(" id-1 ".to_owned())
        );
        assert_eq!(
            validate_result_id(
                &transition,
                &json!({"execution_error":"failed","wait_id":"wait-1"})
            )
            .unwrap(),
            None
        );
    }

    #[test]
    fn consumed_plan_ids_are_idempotent_and_unique() {
        let transition = json!({"id":"transition.plan","stepKind":"plan"});
        let mut workflow = json!({"nodes":{"transition.plan":transition},"context":{}});
        record_consumed(&mut workflow, &transition, "result-1").unwrap();
        record_consumed(&mut workflow, &transition, "result-1").unwrap();
        let result = json!({"transition_id":"transition.plan","result_id":"result-1","payload":{}});
        assert!(is_consumed_replay(&workflow, &result));
        assert_eq!(
            workflow["context"][CONSUMED_RESULT_IDS],
            json!(["result-1"])
        );
    }

    #[test]
    fn result_deduplication_is_plan_scoped_and_does_not_hide_errors() {
        let workflow = json!({"nodes":{"p":{"stepKind":"plan"},"t":{"stepKind":"waitResume"}},"context":{"plan.consumed_result_ids":["same"]}});
        assert!(!is_consumed_replay(
            &workflow,
            &json!({"transition_id":"t","result_id":"same","payload":{}})
        ));
        assert!(!is_consumed_replay(
            &workflow,
            &json!({"transition_id":"p","result_id":"same","execution_error":"retry","wait_id":"w"})
        ));
    }

    #[test]
    fn plan_boundary_supplies_declared_inputs_file_and_weave_target() {
        let transition = json!({"stepKind":"plan","plan":{"inputPaths":["objective","constraints"],"resultFile":"plan.result.json","weaveBackTargetNodeId":"state.review"},"command":{"parameters":{"requiredInputs":["fallback"]}}});
        assert_eq!(boundary_inputs(&transition), ["objective", "constraints"]);
        assert_eq!(boundary_result_file(&transition), Some("plan.result.json"));
        assert_eq!(weave_back_target(&transition), Some("state.review"));
    }

    #[test]
    fn plan_contract_validation_preserves_legacy_nonplan_and_default_apply_mode() {
        let workflow = json!({
            "nodes": {
                "state.done": {"$kind":"state","id":"state.done"},
                "transition.legacy": {"$kind":"command","id":"transition.legacy","stepKind":"toolCall"},
                "transition.plan": {
                    "$kind":"command","id":"transition.plan","stepKind":"plan",
                    "targetNodeId":"state.done",
                    "plan":{"inputPaths":["objective"],"resultFile":"plan.result.json","requiredEvidence":["plan.evidence"]}
                }
            }
        });
        assert!(validate(&workflow).is_ok());
    }

    #[test]
    fn plan_contract_validation_rejects_missing_plan_and_invalid_contract_fields() {
        let missing = json!({"nodes":{"p":{"$kind":"command","id":"p","stepKind":"plan"}}});
        assert!(
            validate(&missing)
                .unwrap_err()
                .to_string()
                .contains("must declare a plan contract")
        );

        let invalid = json!({"nodes":{"p":{"$kind":"command","id":"p","stepKind":"plan","plan":{"inputPaths":[" "],"resultFile":"","requiredEvidence":[],"applyMode":"manual"}}}});
        assert!(
            validate(&invalid)
                .unwrap_err()
                .to_string()
                .contains("non-empty input paths")
        );
    }

    #[test]
    fn plan_contract_validation_rejects_wrong_step_kind_and_missing_weave_target() {
        let wrong_kind =
            json!({"nodes":{"p":{"$kind":"command","id":"p","stepKind":"toolCall","plan":{}}}});
        assert!(
            validate(&wrong_kind)
                .unwrap_err()
                .to_string()
                .contains("declares a plan contract")
        );

        let missing_target = json!({"nodes":{"p":{"$kind":"command","id":"p","stepKind":"plan","plan":{"inputPaths":["objective"],"resultFile":"plan.json","requiredEvidence":["evidence"],"weaveBackTargetNodeId":"state.missing"}}}});
        assert!(
            validate(&missing_target)
                .unwrap_err()
                .to_string()
                .contains("references missing weave-back target node")
        );
    }
    #[test]
    fn nonplan_boundary_falls_back_to_command_inputs() {
        let transition =
            json!({"stepKind":"modelThink","command":{"parameters":{"requiredInputs":["prompt"]}}});
        assert_eq!(boundary_inputs(&transition), ["prompt"]);
        assert_eq!(boundary_result_file(&transition), None);
        assert_eq!(weave_back_target(&transition), None);
    }
}
