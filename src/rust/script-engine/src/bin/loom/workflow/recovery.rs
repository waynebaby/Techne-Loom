//! A failed SO instance may retry only its most recent owned failed transition.
//! Recovery restarts selection at the saved state, without applying result data.
use super::*;

fn candidate<'a>(w: &'a V, requested: Option<&str>) -> Result<&'a str> {
    let failed = list(w, "history")?
        .iter()
        .rev()
        .find(|event| event["nodeType"] == "transition" && event["status"] == "failed")
        .ok_or("no failed transition to recover")?;
    let tid = field(failed, "nodeId")?;
    if requested.is_some_and(|id| id != tid) {
        return Err(format!("resume requires the most recent failed transition '{tid}'").into());
    }
    let state = &w["nodes"][field(w, "currentNodeId")?];
    if state["$kind"] != "state" {
        return Err("failed workflow previous state is missing".into());
    }
    if !matches!(w["nodes"][tid]["$kind"].as_str(), Some("command" | "expr"))
        || !list(state, "groups")?.iter().any(|group| {
            group["transitionIds"]
                .as_array()
                .is_some_and(|ids| ids.iter().any(|id| id == tid))
        })
    {
        return Err(format!("cannot recover transition '{tid}' from previous state").into());
    }
    Ok(tid)
}

pub(in super::super) fn can_resume(w: &V) -> bool {
    match w["status"].as_str() {
        Some("waitingExternal") => w["activeWaitGroups"]
            .as_array()
            .is_some_and(|groups| !groups.is_empty()),
        Some("failed") if w["runtimeBinding"] == "rust-so" => candidate(w, None).is_ok(),
        _ => false,
    }
}

pub(super) fn restore(w: &mut V, result: &V) -> Result<()> {
    let tid = field(result, "transition_id")?;
    candidate(w, Some(tid))?;
    if !result["wait_id"].is_null()
        || !result["execution_error"].is_null()
        || !result["payload"].is_null()
            && !result["payload"].as_object().is_some_and(|m| m.is_empty())
    {
        return Err("recovery requires a transition_id without a wait result".into());
    }
    w["activeWaitGroups"] = json!([]);
    w["status"] = json!("running");
    w.as_object_mut().unwrap().remove("lastError");
    state_event(
        w,
        "started",
        &format!("Recovered from failed transition '{tid}' and resumed from previous state"),
    )
}
