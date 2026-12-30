//! Consumer-facing CLI frames. Keep formatting outside the workflow engine.
use super::*;

fn now() -> String {
    let time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let base = ask::utc_text(time.as_secs());
    format!(
        "{}.{:07}+00:00",
        base.trim_end_matches('Z'),
        time.subsec_nanos() / 100
    )
}
fn frame(_module: &str, kind: &str, payload: V) -> V {
    json!({"type":kind,"timestampUtc":now(),"payload":payload})
}
fn response(frames: Vec<V>, exit: u8) -> V {
    json!({"frames":frames,"exit":exit})
}
// Build the two presentation layers in wire order. Never drop extension keys or
// reorder arbitrary user objects in the persisted operation ledger.
fn ordered(value: &V, names: &str) -> String {
    let Some(map) = value.as_object() else {
        return value.to_string();
    };
    let mut entries = map.iter().collect::<Vec<_>>();
    entries.sort_by_key(|(name, _)| {
        names
            .split_ascii_whitespace()
            .position(|n| n == *name)
            .unwrap_or(usize::MAX)
    });
    let fields = entries
        .iter()
        .map(|(k, v)| {
            if k.as_str() == "diagnostic" && names.ends_with("diagnostic") {
                format!(
                    r#""diagnostic":{}"#,
                    ordered(v, "code field expected actual")
                )
            } else {
                format!("{}:{v}", json!(k))
            }
        })
        .collect::<Vec<_>>()
        .join(",");
    format!("{{{fields}}}")
}

pub(super) fn standalone_ask(outcome: Result<V>) -> V {
    let (payload, kind, exit) = match outcome {
        Ok(value) => {
            let mut p = value["payload"].clone();
            p["action"] = value["action"].clone();
            (p, "result", 0)
        }
        Err(error) => (
            json!({"session_id":null,"workflow_file":"","workflow_instance_file":null,"event_log_file":"","status":"failed","message":error.to_string(),
            "result_file":"","must_show_to_user_files":[],"workflow_location_summary":"AO CLI failed before a workflow render context was available.",
            "audit_artifacts":null,"compile_feedback":null,"diagnostic":detail("COMMAND_FAILED",None,None,None)}),
            "error",
            2,
        ),
    };
    response(vec![frame("agent", kind, payload)], exit)
}
fn wire(module: &str, f: &V) -> String {
    let order = match (module, f["type"].as_str()) {
        ("agent", Some("result")) if f["payload"]["action"].is_string() => {
            "action askId url expiresAtUtc result"
        }
        ("agent", Some("error")) if f["payload"].get("session_id").is_some() => {
            "session_id workflow_file workflow_instance_file event_log_file status message result_file must_show_to_user_files workflow_location_summary audit_artifacts pending_waits compile_feedback diagnostic"
        }
        ("agent", _) => {
            "status workflow_file event_log_file instance_id current_node_id current_step_kind transition_id wait_id pending_waits result_file required_inputs summary error ask_user_endpoints fanout_cancellation_signals context_fields diagnostic"
        }
        (_, Some("error")) => {
            "workflow_file instance_id status message event_log_file must_show_to_user_files workflow_location_summary audit_artifacts can_resume fresh_instance_required gate_evaluation projection_contract current_node_id case_id run_id context_field_warnings compile_feedback fanout_cancellation_signals diagnostic"
        }
        _ => {
            "workflow_file instance_id status current_node_id next_node_id current_step_kind skill_hint memory_for_next_step required_inputs context event_log_file must_show_to_user_files workflow_location_summary audit_artifacts can_resume fresh_instance_required gate_evaluation projection_contract case_id run_id fanout_cancellation_signals context_fields context_field_warnings transition_id wait_id pending_waits result_file"
        }
    };
    let payload = ordered(&f["payload"], order);
    format!(
        r#"{{"type":{},"timestampUtc":{},"payload":{payload}}}"#,
        f["type"], f["timestampUtc"]
    )
    .replace('&', "\\u0026")
    .replace('<', "\\u003C")
    .replace('>', "\\u003E")
    .replace('\'', "\\u0027")
}
pub(super) fn model_view(output: &mut V) {
    fn compact(value: &mut V) {
        if value.get("audit_artifacts").is_some_and(V::is_object) {
            value["audit_artifacts"] = render::model_view_artifacts(&value["audit_artifacts"]);
        }
    }
    compact(output);
    if let Some(frames) = output.get_mut("frames").and_then(V::as_array_mut) {
        for frame in frames {
            if let Some(payload) = frame.get_mut("payload") {
                compact(payload);
            }
        }
    }
}

pub(super) fn print(module: &str, output: &V) -> ExitCode {
    if let Some(frames) = output["frames"].as_array() {
        let tag = if module == "agent" {
            "ao_property"
        } else {
            "so_property"
        };
        for f in frames {
            let text = wire(module, f);
            println!("<{tag}>\n{text}\n</{tag}>");
        }
        ExitCode::from(output["exit"].as_u64().unwrap_or(2) as u8)
    } else {
        if let Some(dir) = output["compile_audit_path"].as_str() {
            eprintln!("Validation artifacts: {dir}");
        }
        let keys = "version docs_root guide_path contract_docs_root contract_index_path builder_template_path implementation status mode base_workflow_file entry_point runtime_binding script_file input_file output_file model_validation compile_validation workflow_json_file workflow_json_bytes compile_audit_path audit_artifacts verification";
        println!("{}", ordered(output, keys));
        ExitCode::SUCCESS
    }
}
pub(super) fn attach_ask(out: &mut V, module: &str, session: V) {
    let payload = &mut out["frames"].as_array_mut().unwrap().last_mut().unwrap()["payload"];
    if module == "agent" {
        payload["ask_user_endpoints"] = json!([session]);
    } else {
        let v = json!({"workflow_file":payload["workflow_file"],"instance_id":payload["instance_id"],"endpoints":[session]});
        out["frames"]
            .as_array_mut()
            .unwrap()
            .push(frame(module, "ask_user", v));
    }
}

pub(super) fn compile(w: &V, module: &str, path: &Path, audit: Option<&Path>) -> Result<V> {
    let feedback = feedback::success(path, module, w)?;
    let artifacts = render::write(w, module, "compiled", path, audit)?;
    let a = &artifacts["audit_artifacts"];
    let file = field(a, "workflow_backup_file")?;
    let feedback_path =
        Path::new(field(a, "step_directory")?).join("workflow.compile-feedback.json");
    let mut output = fs::File::create_new(feedback_path)?;
    serde_json::to_writer_pretty(&mut output, &feedback)?;
    output.write_all(b"\n")?;
    output.sync_all()?;
    Ok(
        json!({"status":"succeeded","workflow_json_file":file,"workflow_json_bytes":fs::metadata(file)?.len(),"compile_audit_path":a["step_directory"]}),
    )
}

fn shared(w: &V, path: &Path, status: &str) -> V {
    let mut signals = w["fanoutCancellationSignals"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    for signal in &mut signals {
        if let Some(obj) = signal.as_object_mut()
            && let Some(flag) = obj.remove("cancelRequested")
        {
            obj.insert("cancellationRequested".into(), flag);
        }
    }
    let pending = pending_waits(w);
    let first = pending.first().cloned().unwrap_or(V::Null);
    json!({"status":status,"workflow_file":path,"event_log_file":format!("{}.events.jsonl",path.display()),
        "instance_id":w["instanceId"],"current_node_id":w["currentNodeId"],
        "transition_id":first["transition_id"],"wait_id":first["wait_id"],"pending_waits":pending,
        "fanout_cancellation_signals":signals})
}

pub(super) fn pending_waits(w: &V) -> Vec<V> {
    let Some(groups) = w.get("activeWaitGroups").and_then(V::as_array) else {
        return vec![];
    };
    let mut waits = Vec::new();
    for group in groups {
        if group["completed"] == true || group["timedOut"] == true {
            continue;
        }
        let group_transition = group["transitionId"].as_str();
        if let Some(entries) = group["entries"].as_array() {
            for entry in entries.iter().filter(|entry| entry["completed"] != true) {
                let transition = entry["transitionId"].as_str().or(group_transition);
                if let (Some(transition_id), Some(wait_id)) = (transition, entry["waitId"].as_str())
                {
                    waits.push(json!({"transition_id":transition_id,"wait_id":wait_id}));
                }
            }
        }
    }
    waits
}
fn merge(target: &mut V, value: V) {
    if let V::Object(fields) = value {
        target.as_object_mut().unwrap().extend(fields);
    }
}
fn agent_summary(w: &V) -> Result<V> {
    let nodes = w["nodes"].as_object().ok_or("invalid nodes")?;
    let mut transitions = vec![];
    for group in w["nodes"][field(w, "currentNodeId")?]["groups"]
        .as_array()
        .into_iter()
        .flatten()
    {
        for id in group["transitionIds"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(V::as_str)
        {
            let t = &w["nodes"][id];
            transitions.push(json!({"id":id,"name":t["name"],"stepKind":t["stepKind"],"targetNodeId":t["targetNodeId"]}));
        }
    }
    let keys = w["context"].as_object().ok_or("invalid context")?;
    let mut summary = json!({"nodeCount":nodes.len(),"transitionCount":nodes.values().filter(|t|t["$kind"]!="state").count(),
        "historyCount":w["history"].as_array().map_or(0,Vec::len),
        "activeWaitGroupCount":w["activeWaitGroups"].as_array().map_or(0,Vec::len),
        "currentTransitions":transitions,"contextKeys":keys.keys().take(32).collect::<Vec<_>>(),"contextKeysTruncated":keys.len()>32});
    for key in [
        "instanceId",
        "templateKind",
        "taskType",
        "workflowKind",
        "caseId",
        "runId",
        "status",
        "startNodeId",
        "currentNodeId",
        "endNodeId",
        "version",
        "lastActivityUtc",
        "ownerSkillSlug",
    ] {
        summary[key] = w[key].clone();
    }
    Ok(summary)
}
pub(super) fn active(w: &V, path: &Path, audit: Option<&Path>) -> Result<V> {
    let path = std::path::absolute(path)?;
    let node = field(w, "currentNodeId")?;
    let mut payload = shared(w, &path, "active");
    merge(
        &mut payload,
        json!({"next_node_id":node,"case_id":w["caseId"],"run_id":w["runId"],
        "can_resume":false,"fresh_instance_required":false,
        "workflow_location_summary":format!("SO workflow is active at '{node}', next node '{node}'. Mermaid render updated in this call.")}),
    );
    merge(
        &mut payload,
        render::write(w, "skill", "progress", &path, audit)?,
    );
    Ok(frame("skill", "progress", payload))
}
pub(super) fn output(
    w: &V,
    module: &str,
    cmd: &str,
    path: &Path,
    audit: Option<&Path>,
) -> Result<V> {
    let path = std::path::absolute(path)?;
    let row = techne_loom_script_engine::workflow_output::project(field(w, "status")?)
        .ok_or("invalid workflow status")?;
    let status = row.cli;
    let waiting = status == "blocked";
    let exit = match (cmd, module) {
        ("status", _) => 0,
        (_, "agent") => row.agent_exit,
        _ => row.skill_exit,
    };
    let mut base = shared(w, &path, status);
    let mut meta = handoff::metadata(w, module)?;
    if cmd == "resume"
        && let Some(entry) = w["history"]
            .as_array()
            .and_then(|events| events.iter().rev().find(|e| e["waitId"].is_string()))
        && entry["contextFieldWarnings"].is_array()
    {
        meta["context_field_warnings"] = entry["contextFieldWarnings"].clone();
    }
    // The AskUser guidance belongs to the boundary, including status reads.
    // Keep ordinary AO and SO status envelopes unchanged.
    if meta["skill_hint"].is_string()
        && (module == "agent" || (cmd == "status" && meta["current_step_kind"] == "AskUser"))
    {
        base["skill_hint"] = meta["skill_hint"].clone();
    }
    if module == "agent" {
        merge(
            &mut base,
            json!({"current_step_kind":handoff::pascal(&meta["current_step_kind"]),"transition_id":meta["pending_transition_id"],
            "result_file":meta["result_file"],"required_inputs":meta["required_inputs"],"summary":agent_summary(w)?,"error":null,"ask_user_endpoints":[]}),
        );
        if !meta["pending_transition_id"].is_null() {
            base["context_fields"] = meta["context_fields"].clone();
        }
        if cmd == "resume"
            && meta["context_field_warnings"]
                .as_array()
                .is_some_and(|items| !items.is_empty())
        {
            base["context_field_warnings"] = meta["context_field_warnings"].clone();
        }
        if status == "failed" {
            base["error"] = w["lastError"].clone();
            base["diagnostic"] = detail("COMMAND_FAILED", None, None, None);
        }
        return Ok(response(vec![frame(module, row.agent_frame, base)], exit));
    }
    let node = field(w, "currentNodeId")?;
    merge(
        &mut base,
        json!({"case_id":w["caseId"],"run_id":w["runId"],"can_resume":workflow::can_resume(w),"fresh_instance_required":status == "completed" || status == "failed" && !workflow::can_resume(w)}),
    );
    let summary = format!("SO workflow is {status} at '{node}'");
    if cmd == "status" {
        merge(
            &mut base,
            json!({"next_node_id":null,"must_show_to_user_files":[],
            "workflow_location_summary":format!("{summary}. Mermaid render unchanged in this call.")}),
        );
        return Ok(response(vec![frame(module, "status", base)], 0));
    }
    let with_render =
        |mut payload: V, kind: &str, action: &str, description: String| -> Result<V> {
            merge(
                &mut payload,
                render::write(w, module, action, &path, audit)?,
            );
            payload["workflow_location_summary"] = json!(format!(
                "{description}. Mermaid render updated in this call."
            ));
            Ok(frame(module, kind, payload))
        };
    let mut frames = vec![];
    if waiting {
        if !meta["result_file"].is_null() {
            base["result_file"] = meta["result_file"].clone();
        }
        for key in [
            "skill_hint",
            "memory_for_next_step",
            "required_inputs",
            "projection_contract",
            "context_fields",
        ] {
            base[key] = meta[key].clone();
        }
        base["current_step_kind"] = handoff::pascal(&meta["current_step_kind"]);
        base["context_field_warnings"] = if cmd == "resume" {
            meta["context_field_warnings"].clone()
        } else {
            V::Null
        };
        base["gate_evaluation"] = w["lastGateEvaluation"].clone();
        let kind = base["current_step_kind"]
            .as_str()
            .unwrap_or("Unknown")
            .to_string();
        frames.push(with_render(
            base,
            "boundary",
            &format!("blocked-{kind}"),
            format!("{summary} with step kind '{kind}'"),
        )?);
    } else if status == "failed" {
        merge(
            &mut base,
            json!({"diagnostic":detail("COMMAND_FAILED", None, None, None),
                   "message":w["lastError"].as_str().unwrap_or("Workflow execution failed."),"gate_evaluation":w["lastGateEvaluation"],
                   "projection_contract":null,"context_field_warnings":meta["context_field_warnings"],"compile_feedback":null}),
        );
        frames.push(with_render(base, "error", "failed", summary)?);
    } else {
        let mut progress = base.clone();
        progress["fresh_instance_required"] = json!(false);
        progress["next_node_id"] = json!(node);
        frames.push(with_render(
            progress,
            "progress",
            "progress",
            format!("{summary}, next node '{node}'"),
        )?);
        if status == "completed" {
            merge(
                &mut base,
                json!({"context":w["context"],"fresh_instance_required":true,"context_field_warnings":meta["context_field_warnings"]}),
            );
            frames.push(with_render(base, "result", "completed", summary)?);
        }
    }
    Ok(response(frames, exit))
}

#[derive(Debug)]
pub(super) struct Diagnostic {
    message: String,
    detail: V,
}
impl std::fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for Diagnostic {}
fn detail(code: &str, field: Option<&str>, expected: Option<&str>, actual: Option<&str>) -> V {
    let (default_expected, default_actual) = techne_loom_script_engine::diagnostic::defaults(code);
    json!({"code":code,"field":field,"expected":expected.or(default_expected),"actual":actual.or(default_actual)})
}
pub(super) fn problem(
    code: &str,
    field: &str,
    message: impl Into<String>,
) -> Box<dyn std::error::Error> {
    Box::new(Diagnostic {
        message: message.into(),
        detail: detail(code, Some(field), None, None),
    })
}
pub(super) fn require_file(key: &str, file: &str) -> Result<()> {
    if file.trim().is_empty() {
        return Err(problem(
            "FILE_PATH_REQUIRED",
            key,
            format!("File option '{key}' requires a path to an existing file."),
        ));
    }
    let path = std::path::absolute(file)?;
    if path.is_dir() {
        return Err(problem(
            "EXPECTED_FILE",
            key,
            format!(
                "File option '{key}' requires a file, but '{}' is a directory.",
                path.display()
            ),
        ));
    }
    if !path.is_file() {
        return Err(Box::new(Diagnostic {
            message: format!(
                "File option '{key}' requires an existing file, but '{}' was not found.",
                path.display()
            ),
            detail: detail("FILE_NOT_FOUND", Some(key), None, None),
        }));
    }
    fs::File::open(&path).map_err(|_| {
        problem(
            "FILE_UNREADABLE",
            key,
            format!(
                "File option '{key}' requires a readable file, but '{}' could not be opened.",
                path.display()
            ),
        )
    })?;
    Ok(())
}
pub(super) fn failure(args: &[String], error: &(dyn std::error::Error + 'static)) -> ExitCode {
    use techne_loom_script_engine::{ContextError, FieldKind};
    let (module, cmd) = (args[0].as_str(), args[1].as_str());
    let option = |key: &str| {
        args[2..]
            .chunks_exact(2)
            .find(|p| p[0] == key)
            .map(|p| p[1].as_str())
    };
    let file = option("--workflow-file").unwrap_or_default();
    let legacy = if module == "agent" && cmd == "resume" && file.is_empty() {
        option("--session-dir")
            .and_then(|dir| std::path::absolute(dir).ok())
            .zip(option("--session-id").filter(|id| session::valid_session_id(id)))
    } else {
        None
    };
    let path = legacy
        .as_ref()
        .map(|(dir, id)| dir.join(format!("session_{id}_workflow.json")))
        .unwrap_or_else(|| std::path::absolute(file).unwrap_or_else(|_| file.into()));
    let w = read(file).unwrap_or_default();
    let mut p = shared(&w, &path, "failed");
    // Rejections are not wait boundaries. Return the same error envelope as the managed host.
    if let Some(payload) = p.as_object_mut() {
        for key in ["transition_id", "wait_id", "pending_waits"] {
            payload.remove(key);
        }
    }
    let result = option("--result-file").and_then(|v| std::path::absolute(v).ok());
    let events = legacy
        .as_ref()
        .map(|(dir, id)| dir.join(format!("session_{id}_events.jsonl")))
        .unwrap_or_else(|| std::path::PathBuf::from(format!("{}.events.jsonl", path.display())));
    let files = std::iter::once(&path)
        .chain((module == "skill" || legacy.is_some()).then_some(&events))
        .chain(result.iter())
        .filter(|p| p.is_file())
        .filter_map(|p| render::file_url(p).ok())
        .collect::<Vec<_>>();
    let mut diagnostic = detail(
        if cmd == "compile" {
            "COMPILE_FAILED"
        } else {
            "COMMAND_FAILED"
        },
        None,
        None,
        None,
    );
    let message = if let Some(ContextError::TypeMismatch {
        path: field,
        expected,
        actual,
    }) = error.downcast_ref::<ContextError>()
    {
        let ty = format!("{expected:?}").to_ascii_lowercase();
        let actual = match actual {
            FieldKind::Integer | FieldKind::Decimal => "number".to_owned(),
            other => format!("{other:?}").to_ascii_lowercase(),
        };
        diagnostic = detail(
            "CONTEXT_TYPE_MISMATCH",
            Some(field),
            Some(&ty),
            Some(&actual),
        );
        let reason = if actual == "null" {
            "cannot contain null because nullable is false.".to_string()
        } else {
            format!("value does not match JSON type '{ty}'.")
        };
        format!(
            "Context field catalog '{}' is invalid: Field '{field}' context {reason}",
            path.display()
        )
    } else {
        if let Some(problem) = error.downcast_ref::<Diagnostic>() {
            diagnostic = problem.detail.clone();
        }
        error.to_string()
    };
    if module == "agent" {
        p = json!({"session_id":legacy.as_ref().map(|(_,id)|id),"workflow_file":path,"workflow_instance_file":null,"event_log_file":if legacy.is_some(){events.to_string_lossy().into_owned()}else{String::new()},"status":"failed","message":message,
            "result_file":result.as_ref().and_then(|p|p.to_str()).unwrap_or_default(),
            "workflow_location_summary":format!("AO CLI failed during '{cmd}' while working from workflow '{}'.",path.display())});
    } else {
        merge(
            &mut p,
            json!({"message":message,"case_id":w["caseId"],"run_id":w["runId"],
            "instance_id":w["instanceId"].as_str().unwrap_or_default(),
            "workflow_location_summary":format!("SO CLI failed during '{cmd}' while working from workflow '{}'.",path.display()),
            "can_resume":workflow::can_resume(&w),"fresh_instance_required":matches!(w["status"].as_str(),Some("succeeded"|"failed")) && !workflow::can_resume(&w),
            "gate_evaluation":null,"projection_contract":null,"context_field_warnings":null,"must_show_to_user_files":[]}),
        );
    }
    merge(
        &mut p,
        json!({"must_show_to_user_files":files,"audit_artifacts":null,"compile_feedback":null,"diagnostic":diagnostic}),
    );
    if cmd == "compile" && path.is_file() {
        let feedback = feedback::compile(&path, module, &message);
        if module == "skill" {
            p["message"] = json!(
                feedback["diagnostics"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|d| {
                        let f = |k: &str| d[k].as_str().unwrap_or_default();
                        format!(
                            "[{}] {} | Location: {} | Suggestion: {}",
                            f("rule_id"),
                            f("message"),
                            f("location"),
                            f("suggested_fix")
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            );
        }
        match render::failed_compile(
            &w,
            &path,
            &feedback,
            option("--audit-output").map(Path::new),
        ) {
            Ok(a) => merge(&mut p, a),
            Err(e) => eprintln!("Failed to write compile audit: {e}"),
        }
        p["compile_feedback"] = feedback;
    }
    print(module, &response(vec![frame(module, "error", p)], 2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_lists_every_pending_transition_wait_pair() {
        let workflow = json!({
            "instanceId":"fixture", "currentNodeId":"state.wait", "fanoutCancellationSignals":[],
            "activeWaitGroups":[
                {"transitionId":"transition.a","completed":false,"entries":[
                    {"transitionId":"transition.a","waitId":"wait-a1","completed":false},
                    {"transitionId":"transition.a","waitId":"wait-a2","completed":true}]},
                {"transitionId":"transition.b","completed":false,"entries":[
                    {"transitionId":"transition.b","waitId":"wait-b1","completed":false}]},
                {"transitionId":"transition.c","completed":true,"entries":[
                    {"transitionId":"transition.c","waitId":"wait-c1","completed":false}]}
            ]
        });
        let payload = shared(&workflow, Path::new("workflow.json"), "blocked");
        assert_eq!(payload["transition_id"], "transition.a");
        assert_eq!(payload["wait_id"], "wait-a1");
        assert_eq!(
            payload["pending_waits"],
            json!([
                {"transition_id":"transition.a","wait_id":"wait-a1"},
                {"transition_id":"transition.b","wait_id":"wait-b1"}
            ])
        );
    }

    #[test]
    fn skill_result_wire_preserves_epoch_timestamp_and_payload_action() {
        let mut result = frame("skill", "result", json!({"action":"status"}));
        result["timestampUtc"] = json!(ask::utc_text(0));
        let wire_result: V = serde_json::from_str(&wire("skill", &result)).unwrap();
        assert_eq!(
            wire_result,
            json!({"type":"result","timestampUtc":"1970-01-01T00:00:00Z","payload":{"action":"status"}})
        );
    }

    #[test]
    fn model_view_compacts_top_level_and_frame_audit_artifacts() {
        let mut output = json!({
            "audit_artifacts":{"workflow_id":"wf","action":"resume","sequence":4,"step_directory":"large"},
            "frames":[{"payload":{"audit_artifacts":{"workflow_id":"wf","action":"progress","sequence":5,"mermaid_file":"large"},"status":"active"}}]
        });
        model_view(&mut output);
        assert_eq!(
            output["audit_artifacts"],
            json!({"workflow_id":"wf","action":"resume","sequence":4})
        );
        assert_eq!(
            output["frames"][0]["payload"]["audit_artifacts"],
            json!({"workflow_id":"wf","action":"progress","sequence":5})
        );
        assert_eq!(output["frames"][0]["payload"]["status"], "active");
    }
}
