use super::*;
use std::collections::HashSet;
fn list<'a>(v: &'a V, key: &str) -> Result<&'a [V]> {
    match v.get(key) {
        None => Ok(&[]),
        Some(V::Array(a)) => Ok(a),
        _ => Err(format!("expected array {key}").into()),
    }
}
fn source(v: &V) -> Result<&str> {
    field(v, "source")
}
fn clock_ms() -> Result<u64> {
    Ok(std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis()
        .try_into()?)
}

fn timeout_ms(group: &V) -> Result<Option<u64>> {
    if group.get("groupTimeout").is_none() {
        return Ok(None);
    }
    field(group, "timeoutTargetStateId")?;
    let value = field(group, "groupTimeout")?;
    let mut parts = value.split(':');
    let mut total = 0u64;
    for limit in [24, 60, 60] {
        let text = parts.next().ok_or("invalid groupTimeout")?;
        let n = text.parse::<u64>()?;
        if text.len() != 2 || n >= limit {
            return Err("invalid groupTimeout".into());
        }
        total = total * 60 + n;
    }
    if total == 0 || parts.next().is_some() {
        return Err("invalid groupTimeout".into());
    }
    Ok(Some(total * 1000))
}

fn strategy(g: &V) -> Result<&str> {
    if g.get("strategy").is_none() {
        Ok("firstPass")
    } else {
        field(g, "strategy")
    }
}
pub fn validate(w: &V, binding: &str) -> Result<ContextCatalog> {
    field(w, "instanceId")?;
    if w["runtimeBinding"] != binding || w["runtimeVersion"] != VERSION {
        return Err("incompatible workflow runtime".into());
    }
    let b = &w["expressionBinding"];
    if b["language"] != "lua"
        || b["languageVersion"] != "5.4"
        || b["contractId"] != "loom.expression.lua"
        || b["contractVersion"] != "1"
    {
        return Err("LOOM.EXPR.ROUTER.UNSUPPORTED_LANGUAGE".into());
    }
    let nodes = w["nodes"].as_object().ok_or("missing nodes")?;
    let state = |id: &str| -> Result<()> {
        if nodes.get(id).is_none_or(|n| n["$kind"] != "state") {
            return Err(format!("unknown state {id}").into());
        }
        Ok(())
    };
    for key in ["startNodeId", "currentNodeId", "endNodeId"] {
        state(field(w, key)?)?;
    }
    if !matches!(
        field(w, "status")?,
        "readyToStart"
            | "drafting"
            | "running"
            | "waitingExternal"
            | "succeeded"
            | "failed"
            | "blocked"
    ) || !w["context"].is_object()
    {
        return Err("invalid workflow status or context".into());
    }
    list(w, "history")?;
    let waits = list(w, "activeWaitGroups")?;
    if waits.len() > 1 || (w["status"] == "waitingExternal") == waits.is_empty() {
        return Err("inconsistent pending waits".into());
    }
    let mut owned = HashSet::new();
    for (id, n) in nodes {
        if field(n, "id")? != id {
            return Err("node id mismatch".into());
        }
        match field(n, "$kind")? {
            "state" => {
                let mut ids = HashSet::new();
                for g in list(n, "groups")? {
                    if !ids.insert(field(g, "id")?) {
                        return Err("duplicate group".into());
                    }
                    timeout_ms(g)?;
                    let s = strategy(g)?;
                    if !matches!(
                        s,
                        "firstPass"
                            | "whenAnyPass"
                            | "whenAnyResponse"
                            | "whenAllPass"
                            | "whenExpression"
                    ) {
                        return Err("unsupported strategy".into());
                    }
                    if matches!(s, "whenAllPass" | "whenExpression") {
                        state(field(g, "joinTargetStateId")?)?;
                    } else if g.get("joinTargetStateId").is_some() {
                        return Err("non-aggregation strategy rejects joinTargetStateId".into());
                    }
                    if s == "whenExpression" {
                        compile_source(source(&g["passExpression"])?.as_bytes())?;
                    } else if g.get("passExpression").is_some() {
                        return Err("only whenExpression accepts group passExpression".into());
                    }
                    if matches!(s, "firstPass" | "whenAnyResponse")
                        && g.get("noPassTargetStateId").is_some()
                    {
                        return Err("strategy rejects noPassTargetStateId".into());
                    }
                    if s == "firstPass"
                        && [
                            "errorHandlingTargetStateId",
                            "timeoutTargetStateId",
                            "groupTimeout",
                        ]
                        .iter()
                        .any(|key| g.get(key).is_some())
                    {
                        return Err("firstPass rejects fan-out routes".into());
                    }
                    for key in [
                        "noPassTargetStateId",
                        "errorHandlingTargetStateId",
                        "timeoutTargetStateId",
                    ] {
                        if g.get(key).is_some() {
                            state(field(g, key)?)?;
                        }
                    }
                    let mut outputs: Vec<&str> = vec![];
                    for t in list(g, "transitionIds")? {
                        let tid = t.as_str().ok_or("invalid transition id")?;
                        let tr = nodes.get(tid).ok_or("missing transition")?;
                        if !owned.insert(tid) || tr["$kind"] == "state" {
                            return Err("invalid transition ownership".into());
                        }
                        if s != "firstPass" {
                            if tr["stepKind"] == "askUser"
                                || tr["$kind"] != "command"
                                || tr["command"]["kind"] != "tool"
                                || !list(tr, "contractRefs")?.is_empty()
                            {
                                return Err(
                                    "fan-out requires external commands without contractRefs"
                                        .into(),
                                );
                            }
                            let path = field(tr, "outputPath")?;
                            if outputs.iter().any(|p| {
                                *p == path
                                    || p.starts_with(&format!("{path}."))
                                    || path.starts_with(&format!("{p}."))
                            }) {
                                return Err("overlapping outputs".into());
                            }
                            outputs.push(path);
                        }
                    }
                }
            }
            "command" | "expr" => {
                if n["stepKind"] == "askUser" {
                    ask::validate_contract(&mut n["userInput"].clone())?;
                }
                if n["$kind"] == "command"
                    && (n["command"]["kind"] != "tool"
                        || !matches!(
                            field(n, "stepKind")?,
                            "askUser" | "waitResume" | "subagentCall" | "modelThink" | "mcpCall"
                        ))
                {
                    return Err("unsupported command step".into());
                }
                state(field(n, "targetNodeId")?)?;
                for key in ["guardExpression", "passExpression"] {
                    compile_source(source(&n[key])?.as_bytes())?;
                }
            }
            _ => return Err("unsupported node kind".into()),
        }
    }
    if nodes
        .iter()
        .any(|(id, n)| n["$kind"] != "state" && !owned.contains(id.as_str()))
    {
        return Err("orphan transition".into());
    }
    let catalog = if let Some(contract) = w.get("contractBinding") {
        let root = Path::new(field(contract, "assetRootPath")?).canonicalize()?;
        let path = root.join(field(contract, "path")?).canonicalize()?;
        if !path.starts_with(root) {
            return Err("contract outside root".into());
        }
        let doc: V = serde_json::from_reader(fs::File::open(path)?)?;
        ContextCatalog::from_json(&doc["context_fields"]["fields"].to_string())?
    } else {
        ContextCatalog::default()
    };
    catalog.validate_data(&w["context"])?;
    Ok(catalog)
}
fn predicate(e: &V, c: &ContextCatalog, w: &V) -> Result<bool> {
    Ok(eval_bool_with_context(
        source(e)?,
        c.clone(),
        &w["context"].to_string(),
        EvalLimits::default(),
    )?)
}
fn record(w: &mut V, event: V) -> Result<()> {
    let next = w
        .get("version")
        .map_or(Some(0), V::as_u64)
        .and_then(|n| n.checked_add(1))
        .ok_or("invalid version")?;
    w["version"] = json!(next);
    if w.get("history").is_none() {
        w["history"] = json!([])
    }
    w["history"]
        .as_array_mut()
        .ok_or("invalid history")?
        .push(event);
    Ok(())
}
fn project(w: &mut V, tr: &V, payload: &V) -> Result<()> {
    if let Some(path) = tr.get("outputPath") {
        let mut obj = &mut w["context"];
        for part in path.as_str().ok_or("invalid output path")?.split('.') {
            if part.is_empty() {
                return Err("empty output segment".into());
            }
            obj = obj
                .as_object_mut()
                .ok_or("output path collision")?
                .entry(part)
                .or_insert(json!({}));
        }
        let parameters = &tr["command"]["parameters"];
        let mut value = payload;
        if parameters.get("resumeOutputKey").is_some() {
            for key in field(parameters, "resumeOutputKey")?.split('.') {
                value = value
                    .get(key)
                    .filter(|v| !key.is_empty() && !v.is_null())
                    .ok_or("missing resumeOutputKey in result")?;
            }
        }
        *obj = value.clone();
    }
    Ok(())
}
fn resume(w: &mut V, c: &ContextCatalog, r: V) -> Result<()> {
    let tid = field(&r, "transition_id")?;
    let wait = field(&r, "wait_id")?;
    if list(w, "fanoutCancellationSignals")?
        .iter()
        .any(|x| x["waitId"] == wait && x["transitionId"] == tid)
    {
        return Ok(());
    }
    let mut pending = w["activeWaitGroups"][0].clone();
    let index = list(&pending, "entries")?
        .iter()
        .position(|e| e["transitionId"] == tid && e["waitId"] == wait && e["completed"] == false)
        .ok_or("unknown or stale wait_id")?;
    let tr = w["nodes"][tid].clone();
    let g = list(&w["nodes"][field(w, "currentNodeId")?], "groups")?
        .iter()
        .find(|g| g["id"] == pending["concurrencyGroupId"])
        .ok_or("unknown pending group")?
        .clone();
    let s = strategy(&g)?;
    let original = w["context"].clone();
    let e = &mut pending["entries"][index];
    if r.get("execution_error").is_some() {
        if s == "firstPass"
            || (!r["payload"].is_null() && !r["payload"].as_object().is_some_and(|p| p.is_empty()))
        {
            return Err("invalid execution_error".into());
        }
        let error = field(&r, "execution_error")?;
        let retries = e["retry"].as_u64().ok_or("invalid retry")?;
        if retries < tr["maxRetries"].as_u64().unwrap_or(10) {
            e["retry"] = json!(retries + 1);
            e["waitId"] = json!(format!("{wait}-retry"));
            w["activeWaitGroups"][0] = pending;
            return record(w, json!({"transitionId":tid,"error":error,"waitId":wait}));
        }
        e["error"] = json!(error);
        e["passed"] = json!(false);
    } else {
        let payload = r["payload"].as_object().ok_or("missing payload")?;
        if payload.is_empty() && tr["outputPath"].is_string() {
            return Err("resume payload must provide a non-empty result for outputPath".into());
        }
        if s == "firstPass" {
            let bindings = &tr["command"]["parameters"]["outputBindings"];
            for (key, value) in payload {
                // Only explicitly mapped, catalogued SO result fields may supplement outputPath.
                let mapped = w["runtimeBinding"] == "rust-so"
                    && c.declares(key)
                    && !key.contains('.')
                    && bindings
                        .get(key)
                        .and_then(V::as_str)
                        .and_then(|s| s.strip_prefix("$payload:"))
                        == Some(key.as_str());
                if c.is_caller_input(key) || mapped {
                    w["context"][key] = value.clone();
                }
            }
        } else {
            // Keep branch results private until the join selects its outputs.
            e["payload"] = r["payload"].clone();
        }
        project(w, &tr, &r["payload"])?;
        c.validate_data(&w["context"])?;
        e["passed"] = json!(predicate(&tr["passExpression"], c, w)?);
    }
    e["completed"] = json!(true);
    record(
        w,
        json!({"transitionId":tid,"waitId":wait,"passed":e["passed"]}),
    )?;
    let entries = list(&pending, "entries")?;
    if s == "firstPass" && entries[index]["passed"] == false && w["runtimeBinding"] == "rust-so" {
        w["context"] = original;
        return Ok(());
    }
    if s != "firstPass" {
        w["context"] = original.clone();
        for entry in entries.iter().filter(|v| v.get("payload").is_some()) {
            let branch = w["nodes"][field(entry, "transitionId")?].clone();
            project(w, &branch, &entry["payload"])?;
        }
    }
    let all = entries.iter().all(|v| v["completed"] == true);
    let error = entries.iter().any(|v| v.get("error").is_some());
    let passed = match s {
        "whenExpression" => predicate(&g["passExpression"], c, w)?,
        "whenAllPass" => entries.iter().all(|v| v["passed"] == true),
        _ => entries.iter().any(|v| v["passed"] == true),
    };
    if !all && !passed && (s != "whenAnyResponse" || entries[index].get("error").is_some()) {
        w["context"] = original;
        w["activeWaitGroups"][0] = pending;
        return Ok(());
    }
    for loser in entries.iter().filter(|v| v["completed"] == false) {
        if w.get("fanoutCancellationSignals").is_none() {
            w["fanoutCancellationSignals"] = json!([])
        }
        w["fanoutCancellationSignals"].as_array_mut().ok_or("invalid cancellation list")?.push(json!({"waitId":loser["waitId"],"transitionId":loser["transitionId"],"cancelRequested":g["cancelLosers"]!=false,"lateResultsIgnored":true,"reason":"fanout_completed"}));
    }
    w["activeWaitGroups"] = json!([]);
    if s != "firstPass" && error && !passed {
        w["context"] = original;
    } else if s == "whenAnyPass" && passed {
        w["context"] = original;
        project(w, &tr, &r["payload"])?;
    }
    let target = if (passed && matches!(s, "firstPass" | "whenAnyPass"))
        || (s == "whenAnyResponse" && entries[index].get("error").is_none())
    {
        &tr["targetNodeId"]
    } else if passed {
        &g["joinTargetStateId"]
    } else if error {
        &g["errorHandlingTargetStateId"]
    } else {
        &g["noPassTargetStateId"]
    };
    if target.is_string() {
        w["currentNodeId"] = target.clone();
        w["status"] = json!("running")
    } else {
        w["status"] = json!("failed")
    }
    Ok(())
}
pub fn advance(w: &mut V, c: ContextCatalog, result: Option<V>) -> Result<()> {
    if w["status"] == "waitingExternal" {
        let pending = &w["activeWaitGroups"][0];
        let group = list(&w["nodes"][field(w, "currentNodeId")?], "groups")?
            .iter()
            .find(|g| g["id"] == pending["concurrencyGroupId"])
            .ok_or("unknown pending group")?;
        let entries = list(pending, "entries")?;
        let ids = list(group, "transitionIds")?;
        let mut seen = HashSet::new();
        if entries.is_empty()
            || entries.iter().any(|e| {
                !ids.contains(&e["transitionId"])
                    || !seen.insert(&e["transitionId"])
                    || e["waitId"].as_str().is_none_or(str::is_empty)
            })
        {
            return Err("invalid wait entries".into());
        }
        if let Some(r) = &result {
            let tid = field(r, "transition_id")?;
            let wait = field(r, "wait_id")?;
            if list(w, "fanoutCancellationSignals")?
                .iter()
                .any(|e| e["transitionId"] == tid && e["waitId"] == wait)
            {
                return Ok(());
            }
            if !entries
                .iter()
                .any(|e| e["transitionId"] == tid && e["waitId"] == wait && e["completed"] == false)
            {
                return Err("unknown or stale wait_id".into());
            }
        }
        if let Some(duration) = timeout_ms(group)? {
            let started = pending["startedUnixMs"]
                .as_u64()
                .ok_or("invalid wait start")?;
            if clock_ms()?.saturating_sub(started) >= duration {
                let target = group["timeoutTargetStateId"].clone();
                let signals=entries.iter().filter(|e|e["completed"]==false).map(|e|json!({"waitId":e["waitId"],"transitionId":e["transitionId"],"cancelRequested":group["cancelLosers"]!=false,"lateResultsIgnored":true,"reason":"fanout_timeout"})).collect::<Vec<_>>();
                if w.get("fanoutCancellationSignals").is_none() {
                    w["fanoutCancellationSignals"] = json!([])
                }
                w["fanoutCancellationSignals"]
                    .as_array_mut()
                    .ok_or("invalid cancellation list")?
                    .extend(signals);
                w["currentNodeId"] = target;
                w["activeWaitGroups"] = json!([]);
                w["status"] = json!("running");
                record(w, json!({"timedOut":true}))?;
                return advance(w, c, None);
            }
        }
        if result.is_none() {
            return Ok(());
        }
    }
    if let Some(r) = result {
        resume(w, &c, r)?;
        if w["status"] != "running" {
            return Ok(());
        }
    } else if !matches!(field(w, "status")?, "running" | "readyToStart") {
        return Err("workflow not runnable".into());
    }
    for _ in 0..64 {
        if w["currentNodeId"] == w["endNodeId"] {
            w["status"] = json!("succeeded");
            return Ok(());
        }
        let state = &w["nodes"][field(w, "currentNodeId")?];
        let mut selected = None;
        for group in list(state, "groups")? {
            let mut eligible = vec![];
            for t in list(group, "transitionIds")? {
                let tr = &w["nodes"][t.as_str().ok_or("invalid transition")?];
                if predicate(&tr["guardExpression"], &c, w)? {
                    eligible.push(tr);
                    if strategy(group)? == "firstPass" {
                        break;
                    }
                }
            }
            if !eligible.is_empty() {
                selected = Some((group, eligible));
                break;
            }
        }
        let Some((g, ts)) = selected else {
            w["status"] = json!("blocked");
            return record(
                w,
                json!({"status":"blocked","reason":"no eligible transition","state":w["currentNodeId"]}),
            );
        };
        let t = ts[0];
        if t["$kind"] == "expr" {
            let passed = predicate(&t["passExpression"], &c, w)?;
            let id = t["id"].clone();
            let target = t["targetNodeId"].clone();
            record(w, json!({"transitionId":id,"passed":passed}))?;
            if !passed {
                w["status"] = json!("failed");
                return Ok(());
            }
            w["currentNodeId"] = target;
            w["status"] = json!("running");
            if w["runtimeBinding"] == "rust-ao" && w["currentNodeId"] != w["endNodeId"] {
                return Ok(());
            }
        } else {
            let instance = field(w, "instanceId")?;
            let generation = w["version"].as_u64().unwrap_or(0);
            let entries=ts.iter().enumerate().map(|(i,tr)|json!({"waitId":format!("{instance}-{generation}-{i}"),"transitionId":tr["id"],"completed":false,"retry":0})).collect::<Vec<_>>();
            let pending = json!({"startedUnixMs":clock_ms()?,"instanceId":w["instanceId"],"concurrencyGroupId":g["id"],"originStrategy":strategy(g)?,"entries":entries});
            w["activeWaitGroups"] = json!([pending]);
            w["status"] = json!("waitingExternal");
            return record(
                w,
                json!({"status":"waitingExternal","state":w["currentNodeId"]}),
            );
        }
    }
    Err("workflow tick budget exceeded".into())
}
