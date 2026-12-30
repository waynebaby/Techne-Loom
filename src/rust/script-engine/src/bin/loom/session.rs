use super::*;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static SESSION_SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub(super) struct SessionLock {
    marker: PathBuf,
    // The guard remains held while Drop removes the legacy PID marker.
    _guard: fs::File,
}

impl SessionLock {
    pub(super) fn acquire(workflow_file: &Path) -> Result<Self> {
        // A slow audit must not cause a second resume to expire before it
        // re-reads the committed workflow. Keep a stable inode across atomic
        // snapshot replacements and let the OS release it on process exit.
        let mut guard_name = workflow_file.as_os_str().to_owned();
        guard_name.push(".lock.guard");
        let guard = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(guard_name)?;
        guard.lock()?;
        // Older hosts understand only the transient PID marker. Bound the
        // compatibility wait separately, after acquiring the native lock.
        let mut name = workflow_file.as_os_str().to_owned();
        name.push(".lock");
        let path = PathBuf::from(name);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(mut file) => {
                    let lock = Self {
                        marker: path,
                        _guard: guard,
                    };
                    file.write_all(std::process::id().to_string().as_bytes())?;
                    file.sync_all()?;
                    return Ok(lock);
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                    #[cfg(target_os = "linux")]
                    if let Some(pid) = fs::read_to_string(&path)
                        .ok()
                        .and_then(|s| s.parse::<u32>().ok())
                        && !Path::new("/proc").join(pid.to_string()).exists()
                    {
                        if let Err(e) = fs::remove_file(&path)
                            && e.kind() != std::io::ErrorKind::NotFound
                        {
                            return Err(e.into());
                        }
                        continue;
                    }
                    if std::time::Instant::now() >= deadline {
                        return Err("AO session is locked by another process".into());
                    }
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                Err(error) => return Err(error.into()),
            }
        }
    }
}

impl Drop for SessionLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.marker);
    }
}

fn session_options(
    args: &[String],
    required: &[&str],
    optional: &[&str],
) -> Result<BTreeMap<String, String>> {
    let mut values = BTreeMap::new();
    let mut index = 0;
    while index < args.len() {
        let key = args[index].as_str();
        if index + 1 >= args.len() || args[index + 1].starts_with("--") || values.contains_key(key)
        {
            return Err(format!("invalid or repeated session option '{key}'.").into());
        }
        if !required.contains(&key) && !optional.contains(&key) {
            return Err(format!("unexpected session option '{key}'.").into());
        }
        values.insert(key.to_owned(), args[index + 1].clone());
        index += 2;
    }
    for key in required {
        if !values.contains_key(*key) {
            return Err(format!("required session option '{key}' is missing.").into());
        }
    }
    Ok(values)
}

fn get<'a>(options: &'a BTreeMap<String, String>, key: &str) -> Option<&'a str> {
    options.get(key).map(String::as_str)
}

fn now_ms() -> Result<u64> {
    Ok(std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis()
        .try_into()?)
}

pub(super) fn valid_session_id(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn read_json(path: &str) -> Result<V> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

fn ensure_outside_skill(path: &Path) -> Result<()> {
    let components: Vec<_> = path
        .components()
        .map(|part| part.as_os_str().to_string_lossy())
        .collect();
    if native::outside(path).is_err()
        || components
            .windows(2)
            .any(|pair| pair[0] == ".agents" && pair[1] == "skills")
    {
        return Err("Choose --session-dir and runtime paths outside any skill-owned directory using normalized paths.".into());
    }
    Ok(())
}

fn write_json(path: &Path, value: &V) -> Result<()> {
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".loom-{}.tmp", std::process::id()));
    let temp = Path::new(&name);
    let mut file = fs::File::create_new(temp)?;
    let result = (|| -> Result<()> {
        serde_json::to_writer_pretty(&mut file, value)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        drop(file);
        ask::replace_file(temp, path)?;
        Ok(())
    })();
    let _ = fs::remove_file(temp);
    result
}

fn append_event(path: &Path, event: &V) -> Result<()> {
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    serde_json::to_writer(&mut file, event)?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    Ok(())
}

fn context_file(path: Option<&str>) -> Result<V> {
    let Some(path) = path else {
        return Ok(json!({}));
    };
    let value = read_json(path)?;
    if !value.is_object() {
        return Err("context file must contain a JSON object".into());
    }
    Ok(value)
}

pub(super) fn ensure_legacy_owner(workflow: &V) -> Result<()> {
    if workflow["ownerSkillSlug"]
        .as_str()
        .is_some_and(|value| !value.trim().is_empty())
        || workflow["runtimeBinding"] == "rust-so"
        || workflow["templateKind"] == "so-governed-target-skill"
        || matches!(
            workflow["workflowKind"].as_str(),
            Some("so_self_bootstrap" | "target_skill_enhancement" | "target_skill_business")
        )
    {
        return Err("Skill-owned workflows are not supported by legacy session commands; use --workflow-file.".into());
    }
    Ok(())
}

fn compatible_initial_instance(path: &str) -> Result<V> {
    let workflow = read_json(path)?;
    ensure_legacy_owner(&workflow)?;
    let status = workflow["status"].as_str().unwrap_or("");
    if !matches!(status, "drafting" | "readyToStart")
        || workflow::validate(&workflow, "rust-ao").is_err()
    {
        return Err("initial instance must be a compatible, unstarted rust-ao workflow.".into());
    }
    Ok(workflow)
}

fn make_runtime_workflow(
    session_id: &str,
    context: V,
    boundary: &BoundaryPlan,
    status: &str,
    version: u64,
) -> V {
    let current = boundary.current;
    let state = json!({"id":current,"$kind":"state","groups":[{"id":"group.legacy","strategy":"firstPass","transitionIds":[boundary.transition]}]});
    let complete = json!({"id":"state.completed","$kind":"state","groups":[]});
    let transition = json!({"id":boundary.transition,"$kind":"command","stepKind":"waitResume","targetNodeId":current,
        "command":{"kind":"tool","parameters":{"requiredInputs":[]}},"guardExpression":{"source":"return (true) == true"},"passExpression":{"source":"return (true) == true"},"contractRefs":[]});
    json!({"instanceId":session_id,"runtimeBinding":"rust-ao","runtimeVersion":VERSION,"status":status,"version":version,
        "startNodeId":current,"currentNodeId":current,"endNodeId":"state.completed","lastActivityUtc":ask::utc_text(ask::now_seconds()),
        "nodes":{current:state,"state.completed":complete,(boundary.transition):transition},"context":context,"activeWaitGroups":[],"history":[],
        "expressionBinding":{"language":"lua","languageVersion":"5.4","contractId":"loom.expression.lua","contractVersion":"1"}})
}

fn update_runtime(
    runtime: &mut V,
    context: &V,
    boundary: &BoundaryPlan,
    status: &str,
) -> Result<()> {
    let nodes = runtime["nodes"]
        .as_object_mut()
        .ok_or("runtime nodes must be an object")?;
    if nodes.get(boundary.current).is_none() {
        nodes.insert(
            boundary.current.to_owned(),
            json!({"id":boundary.current,"$kind":"state","groups":[]}),
        );
    }
    let state = nodes
        .get_mut(boundary.current)
        .ok_or("planned boundary state missing")?;
    if state["$kind"] != "state" {
        return Err("planned boundary node is not a state".into());
    }
    if !state["groups"].is_array() {
        state["groups"] = json!([]);
    }
    let groups = state["groups"]
        .as_array_mut()
        .ok_or("boundary groups must be an array")?;
    if groups.is_empty() {
        groups.push(json!({"id":"group.legacy","strategy":"firstPass","transitionIds":[]}));
    }
    let group = groups.first_mut().ok_or("boundary group missing")?;
    if !group["transitionIds"].is_array() {
        group["transitionIds"] = json!([])
    }
    let ids = group["transitionIds"]
        .as_array_mut()
        .ok_or("boundary transitionIds must be array")?;
    if !ids
        .iter()
        .any(|id| id.as_str() == Some(boundary.transition))
    {
        ids.push(json!(boundary.transition));
    }
    if nodes.get(boundary.transition).is_none() {
        nodes.insert(boundary.transition.to_owned(),json!({"id":boundary.transition,"$kind":"command","stepKind":"waitResume","targetNodeId":boundary.current,"command":{"kind":"tool","parameters":{"requiredInputs":[]}},"guardExpression":{"source":"return (true) == true"},"passExpression":{"source":"return (true) == true"},"contractRefs":[]}));
    }
    let runtime_context = runtime["context"]
        .as_object_mut()
        .ok_or("runtime workflow context must be an object")?;
    for (key, value) in context
        .as_object()
        .ok_or("session context must be an object")?
    {
        runtime_context.insert(key.clone(), value.clone());
    }
    runtime["currentNodeId"] = json!(boundary.current);
    runtime["status"] = json!(if status == "completed" {
        "succeeded"
    } else {
        "blocked"
    });
    runtime["version"] = json!(runtime["version"].as_u64().unwrap_or(0).saturating_add(1));
    runtime["lastActivityUtc"] = json!(ask::utc_text(ask::now_seconds()));
    Ok(())
}

fn merge_external_runtime(current: &V, mut external: V, session_id: &str) -> Result<V> {
    ensure_legacy_owner(&external)?;
    if external["runtimeBinding"] != "rust-ao" || external["runtimeVersion"] != VERSION {
        return Err("external runtime workflow binding or version mismatch".into());
    }
    if !external["nodes"].is_object() || !external["context"].is_object() {
        return Err("external runtime workflow is missing nodes or context".into());
    }

    external["instanceId"] = json!(session_id);
    external["version"] = json!(
        current["version"]
            .as_u64()
            .unwrap_or(0)
            .max(external["version"].as_u64().unwrap_or(0))
    );
    external["status"] = current["status"].clone();
    external["lastActivityUtc"] = current["lastActivityUtc"].clone();
    Ok(external)
}

pub(super) fn current_runtime_for_resume(
    session_id: &str,
    runtime_path: &Path,
    pointer_path: &Path,
) -> Result<V> {
    let current = read_json(runtime_path.to_str().ok_or("invalid runtime path")?)?;
    ensure_legacy_owner(&current)?;
    if current["instanceId"] != session_id
        || current["runtimeBinding"] != "rust-ao"
        || current["runtimeVersion"] != VERSION
    {
        return Err("runtime workflow identity mismatch".into());
    }
    if !pointer_path.is_file() {
        return Ok(current);
    }

    let pointer = read_json(pointer_path.to_str().ok_or("invalid pointer path")?)?;
    let target = pointer
        .get("workflow_instance_file")
        .or_else(|| pointer.get("workflowFile"))
        .and_then(V::as_str)
        .ok_or("runtime workflow pointer is missing workflow_instance_file")?;
    let external_path = match Path::new(target).canonicalize() {
        Ok(path) => path,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(current),
        Err(e) => return Err(e.into()),
    };
    ensure_outside_skill(&external_path)?;
    if external_path == runtime_path {
        return Ok(current);
    }

    let external = read_json(
        external_path
            .to_str()
            .ok_or("invalid external workflow path")?,
    )?;
    ensure_legacy_owner(&external)?;
    workflow::validate(&external, "rust-ao")?;
    merge_external_runtime(&current, external, session_id)
}

fn payload(
    session_id: &str,
    snapshot_path: &Path,
    runtime_path: &Path,
    event_path: &Path,
    snapshot: &V,
    audit: &V,
) -> V {
    let artifacts = &audit["audit_artifacts"];
    let delivery = &artifacts["mermaid_delivery"];
    let mut files = [
        delivery["workspace_mermaid_file"]
            .as_str()
            .or_else(|| artifacts["mermaid_file"].as_str()),
        delivery["workspace_html_file"]
            .as_str()
            .or_else(|| artifacts["html_file"].as_str()),
        delivery["workspace_analysis_file"]
            .as_str()
            .or_else(|| artifacts["analysis_file"].as_str()),
        delivery["workspace_dataflow_file"]
            .as_str()
            .or_else(|| artifacts["dataflow_file"].as_str()),
        artifacts["summary_file"].as_str(),
    ]
    .into_iter()
    .flatten()
    .filter_map(|s| {
        if s.starts_with("file:") {
            Some(s.to_owned())
        } else {
            render::file_url(Path::new(s)).ok()
        }
    })
    .collect::<Vec<_>>();
    // Mirror URLs are displayed first. Preserve the runtime files for audit verification.
    for key in [
        "mermaid_file",
        "html_file",
        "analysis_file",
        "dataflow_file",
        "workflow_backup_file",
    ] {
        if let Some(raw) = artifacts[key].as_str() {
            let url = if raw.starts_with("file:") {
                raw.to_owned()
            } else if let Ok(uri) = render::file_url(Path::new(raw)) {
                uri
            } else {
                continue;
            };
            if !files.contains(&url) {
                files.push(url);
            }
        }
    }
    json!({"status":snapshot["status"],"session_id":session_id,"workflow_file":snapshot_path,"workflow_instance_file":runtime_path,
        "event_log_file":event_path,"current_node_id":snapshot["current_node_id"],"boundary_reason":snapshot["last_boundary_reason"],
        "pending_requirements":snapshot["pending_requirements"],"next_frontier":snapshot["next_frontier"],"human_or_agent_hint":snapshot["human_or_agent_hint"],
        "replan_history":snapshot["context"]["replan_history"],"weave_out_request":snapshot["weave_out_request"],"must_show_to_user_files":files,
"workflow_location_summary":format!("AO workflow is {} at '{}'.",snapshot["status"].as_str().unwrap_or_default(),snapshot["current_node_id"].as_str().unwrap_or_default()),"audit_artifacts":artifacts})
}

fn audit_artifacts(
    runtime: &V,
    runtime_path: &Path,
    snapshot: &V,
    audit_root: Option<&str>,
    workspace_root: Option<&str>,
    action: &str,
) -> Result<V> {
    let list = |key: &str, sep: &str| {
        snapshot[key]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(V::as_str)
            .collect::<Vec<_>>()
            .join(sep)
    };
    let summary_text = format!(
        "mode: {}\nboundary: {}\npending: {}\nfrontier: {}",
        if snapshot["authored_instance"] == true {
            "authored-instance"
        } else {
            "minimal-sidecar-only"
        },
        snapshot["last_boundary_reason"]
            .as_str()
            .unwrap_or("completed"),
        list("pending_requirements", ", "),
        list("next_frontier", " | ")
    );
    let rendered = render::write_session(
        runtime,
        "agent",
        action,
        runtime_path,
        audit_root.map(Path::new),
        &summary_text,
    )?;
    let mut artifacts = rendered["audit_artifacts"].clone();
    let step = PathBuf::from(
        artifacts["step_directory"]
            .as_str()
            .ok_or("audit step directory missing")?,
    );
    let summary = step.join("summary.json");
    artifacts["summary_file"] = json!(summary);
    if let Some(workspace) = workspace_root {
        let mut output = json!({"audit_artifacts":artifacts});
        native::mirror(&mut output, Path::new(workspace))?;
        artifacts = output["audit_artifacts"].take();
    }
    let summary_doc = json!({"status":snapshot["status"],"current_node_id":snapshot["current_node_id"],"boundary_reason":snapshot["last_boundary_reason"],"transition_id":snapshot["last_transition_id"],"pending_requirements":snapshot["pending_requirements"],"next_frontier":snapshot["next_frontier"],"human_or_agent_hint":snapshot["human_or_agent_hint"],"workflow_file":snapshot["workflow_file"],"workflow_instance_file":runtime_path,"event_log_file":snapshot["event_log_file"],"audit_step_sequence":snapshot["audit_step_sequence"],"updated_at":snapshot["updated_at"],"replan_history":snapshot["context"]["replan_history"],"audit_artifacts":artifacts});
    write_json(&summary, &summary_doc)?;
    Ok(json!({"audit_artifacts":artifacts}))
}

fn record_boundary(
    event_path: &Path,
    mut event: V,
    snapshot: &V,
    runtime_path: &Path,
    audit: &V,
) -> Result<()> {
    let artifacts = &audit["audit_artifacts"];
    event["event_type"] = json!(if snapshot["status"] == "completed" {
        "status_change"
    } else {
        "boundary"
    });
    event["boundary_reason"] = snapshot["last_boundary_reason"].clone();
    event["step_sequence"] = snapshot["audit_step_sequence"].clone();
    event["step_directory"] = artifacts["step_directory"].clone();
    event["summary_file"] = artifacts["summary_file"].clone();
    event["pending_requirements"] = snapshot["pending_requirements"].clone();
    event["next_frontier"] = snapshot["next_frontier"].clone();
    event["workflow_instance_file"] = json!(runtime_path);
    append_event(event_path, &event)
}

fn run(args: &[String]) -> Result<V> {
    let options = session_options(
        args,
        &["--objective-file", "--session-dir"],
        &[
            "--context-file",
            "--instance-file",
            "--audit-output",
            "--workspace-root",
        ],
    )?;
    let objective_path = get(&options, "--objective-file").ok_or("missing objective file")?;
    let objective = fs::read_to_string(objective_path)?;
    let context = context_file(get(&options, "--context-file"))?;
    let initial = get(&options, "--instance-file")
        .map(compatible_initial_instance)
        .transpose()?;
    if !context.is_object() {
        return Err("context must be a JSON object".into());
    }
    let directory_input =
        Path::new(get(&options, "--session-dir").ok_or("missing session directory")?);
    ensure_outside_skill(directory_input)?;
    fs::create_dir_all(directory_input)?;
    let directory = directory_input.canonicalize()?;
    let session_id = format!(
        "{}_{}_{}",
        now_ms()?,
        std::process::id(),
        SESSION_SEQUENCE.fetch_add(1, Ordering::Relaxed)
    );
    let snapshot_path = directory.join(format!("session_{session_id}_workflow.json"));
    let event_path = directory.join(format!("session_{session_id}_events.jsonl"));
    let runtime_path = directory.join(format!("session_{session_id}_runtime.workflow.json"));
    let pointer_path = directory.join(format!(
        "session_{session_id}_runtime.workflow.pointer.json"
    ));
    let boundary = plan(&context);
    let authored = get(&options, "--instance-file")
        .map(fs::canonicalize)
        .transpose()?;
    let source = authored.as_deref().unwrap_or(&runtime_path);
    let runtime = if let Some(mut workflow) = initial {
        workflow["instanceId"] = json!(session_id);
        workflow["status"] = json!("blocked");
        workflow["lastActivityUtc"] = json!(ask::utc_text(ask::now_seconds()));
        let runtime_context = workflow["context"]
            .as_object_mut()
            .ok_or("initial workflow context must be an object")?;
        for (key, value) in context.as_object().ok_or("context must be an object")? {
            runtime_context.insert(key.clone(), value.clone());
        }
        workflow["version"] = json!(workflow["version"].as_u64().unwrap_or(0).max(1));
        update_runtime(&mut workflow, &context, &boundary, "blocked")?;
        workflow
    } else {
        make_runtime_workflow(&session_id, context.clone(), &boundary, "blocked", 1)
    };
    workflow::validate(&runtime, "rust-ao")?;
    let snapshot = json!({"objective":objective,"context":context,"status":"blocked","current_node_id":boundary.current,"last_transition_id":boundary.transition,
        "last_boundary_reason":boundary.reason,"updated_at":ask::utc_text(ask::now_seconds()),"pending_requirements":boundary.pending,
        "next_frontier":boundary.frontier,"human_or_agent_hint":boundary.hint,"weave_out_request":boundary.weave,"audit_step_sequence":1,
"workflow_file":snapshot_path,"event_log_file":event_path,"authored_instance":authored.is_some()});
    write_json(&snapshot_path, &snapshot)?;
    write_json(&runtime_path, &runtime)?;
    let audit = audit_artifacts(
        &runtime,
        source,
        &snapshot,
        get(&options, "--audit-output"),
        get(&options, "--workspace-root"),
        &format!("blocked-{}", boundary.reason),
    )?;
    if let Some(path) = &authored {
        write_json(
            &pointer_path,
            &json!({"workflow_instance_file":path,"updated_at":ask::utc_text(ask::now_seconds())}),
        )?;
    }
    record_boundary(
        &event_path,
        json!({"event":"session_started","sessionId":session_id,"status":"blocked","currentNodeId":boundary.current,"transitionId":boundary.transition,"reason":boundary.reason,"auditArtifacts":audit["audit_artifacts"]}),
        &snapshot,
        source,
        &audit,
    )?;
    Ok(payload(
        &session_id,
        &snapshot_path,
        source,
        &event_path,
        &snapshot,
        &audit,
    ))
}

fn meaningful(value: &V) -> bool {
    match value {
        V::Null => false,
        V::Bool(value) => *value,
        V::String(value) => !value.trim().is_empty(),
        V::Array(values) => values.iter().any(meaningful),
        V::Object(values) => values.values().any(meaningful),
        _ => true,
    }
}

fn confirmed_scope(value: &V) -> bool {
    match value {
        V::Null => false,
        V::Bool(value) => *value,
        // The legacy AO scope prompt also accepts free-form answers. Match Boolean.TryParse
        // here without changing the strict Lua boolean accessor.
        V::String(value) => !value
            .trim_matches(|c: char| c.is_whitespace() || c == '\0')
            .eq_ignore_ascii_case("false"),
        _ => true,
    }
}

fn plain_evidence_entry(path: &Path) -> bool {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return false;
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return false;
        }
    }
    !metadata.file_type().is_symlink()
}

// Inspect the original path before canonicalization can hide a link back into the root.
fn evidence_file(root: &Path, path: &Path) -> Option<PathBuf> {
    use std::path::Component;
    let mut cursor = root.to_owned();
    for part in path.components() {
        match part {
            Component::Normal(name) => {
                cursor.push(name);
                if !plain_evidence_entry(&cursor) {
                    return None;
                }
            }
            Component::CurDir => {}
            Component::ParentDir if cursor != root => {
                cursor.pop();
            }
            _ => return None,
        }
    }
    let resolved = cursor.canonicalize().ok()?;
    (resolved.starts_with(root) && resolved.is_file()).then_some(resolved)
}

// StreamReader treats CR, LF and CRLF as line endings with no trailing phantom line.
fn evidence_lines(text: &str) -> u64 {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines = 0;
    let mut previous = None;
    for byte in text.bytes() {
        if byte == b'\r' || (byte == b'\n' && previous != Some(b'\r')) {
            lines += 1;
        }
        previous = Some(byte);
    }
    lines + u64::from(!matches!(previous, None | Some(b'\n' | b'\r')))
}

fn valid_evidence_references(value: &V, context: &V) -> bool {
    let Some(items) = value.as_array().filter(|items| !items.is_empty()) else {
        return false;
    };
    let root: PathBuf = ["evidence_root", "workspace_root", "runtime_output_root"]
        .into_iter()
        .filter_map(|key| context[key].as_str())
        .find(|value| !value.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| env::current_dir().unwrap_or_default())
        .components()
        .collect();
    if !plain_evidence_entry(&root) {
        return false;
    }
    let Ok(root) = root.canonicalize() else {
        return false;
    };
    if !root.is_dir() {
        return false;
    }
    for item in items {
        let Some(path) = item["path"].as_str().filter(|path| !path.trim().is_empty()) else {
            return false;
        };
        let start = item["start_line"].as_u64().unwrap_or(0);
        let end = item["end_line"].as_u64().unwrap_or(0);
        if start == 0
            || end < start
            || item["role"]
                .as_str()
                .is_none_or(|role| role.trim().is_empty())
        {
            return false;
        }
        let Some(full) = evidence_file(&root, Path::new(path)) else {
            return false;
        };
        let Ok(text) = fs::read_to_string(full) else {
            return false;
        };
        if evidence_lines(&text) < end {
            return false;
        }
    }
    true
}

#[derive(Clone)]
struct BoundaryPlan {
    reason: &'static str,
    current: &'static str,
    transition: &'static str,
    pending: Vec<&'static str>,
    frontier: Vec<&'static str>,
    hint: &'static str,
    weave: V,
}

fn plan(context: &V) -> BoundaryPlan {
    let strategy = context["replan_strategy"].as_str().unwrap_or("");
    let history = context["replan_history"]
        .as_array()
        .is_some_and(|items| !items.is_empty());
    let valid_strategy = matches!(
        strategy,
        "continue_from_current"
            | "rollback_to_unconfirmed"
            | "redesign_from_current"
            | "full_redesign"
            | "reversible_workaround"
    );
    let valid_replan = valid_strategy
        && history
        && meaningful(&context["replan_anchor"])
        && meaningful(&context["candidate_terminal_path"])
        && valid_evidence_references(&context["replan_evidence_references"], context)
        && (strategy != "reversible_workaround" || meaningful(&context["rollback_plan"]));
    let forced = context["force_boundary_reason"].as_str().unwrap_or("");
    let reason = match forced {
        "clarification" | "clarification_required" => "clarification_required",
        "delegation" | "delegation_required" => "delegation_required",
        "tool_probe" | "tool_probe_required" => "tool_probe_required",
        "weave_out" | "weave_out_required" => "weave_out_required",
        "replan" | "replan_required" => "replan_required",
        _ if !forced.trim().is_empty() => "clarification_required",
        _ => "",
    };
    if valid_replan {
        let (current, transition, hint) = match strategy {
            "continue_from_current" => (
                "state.replan_current",
                "transition.design_from_current",
                "Continue from the current blocked state.",
            ),
            "rollback_to_unconfirmed" => (
                "state.replan_unconfirmed",
                "transition.design_from_unconfirmed",
                "Design forward from the selected unconfirmed node.",
            ),
            "redesign_from_current" => (
                "state.replan_redesign",
                "transition.design_redesign",
                "Replace the failing continuation while preserving completed history.",
            ),
            "full_redesign" => (
                "state.replan_full",
                "transition.design_full",
                "Replace the route design while retaining blocker history.",
            ),
            _ => (
                "state.replan_workaround",
                "transition.design_workaround",
                "Apply the smallest reversible workaround and retain its rollback plan.",
            ),
        };
        return BoundaryPlan {
            reason: "replan_required",
            current,
            transition,
            pending: if strategy == "reversible_workaround" {
                vec!["replan_evidence_references", "rollback_plan"]
            } else {
                vec!["replan_evidence_references"]
            },
            frontier: vec!["validate_replan_path", "resume_official_route"],
            hint,
            weave: V::Null,
        };
    }
    if (history && forced.trim().is_empty()) || reason == "replan_required" {
        return BoundaryPlan {
            reason: "replan_required",
            current: "state.replan_strategy",
            transition: "transition.plan_recovery_strategy",
            pending: vec![
                "replan_strategy",
                "replan_anchor",
                "candidate_terminal_path",
            ],
            frontier: vec![
                "continue_from_current",
                "rollback_to_unconfirmed",
                "redesign_from_current",
                "full_redesign",
                "reversible_workaround",
            ],
            hint: "Retained blocker history is ready. AO planner must select one recovery strategy and return a viable terminal path.",
            weave: V::Null,
        };
    }
    let reason = if !reason.is_empty() {
        reason
    } else if context.get("confirmed_scope").is_some_and(confirmed_scope) {
        "tool_probe_required"
    } else {
        "clarification_required"
    };
    match reason {
        "delegation_required" => BoundaryPlan {
            reason,
            current: "boundary.delegation",
            transition: "transition.delegation",
            pending: vec!["delegation_result"],
            frontier: vec!["dispatch_specialist_agent", "collect_review_notes"],
            hint: "Delegation boundary reached. Resume with delegated findings.",
            weave: V::Null,
        },
        "tool_probe_required" => BoundaryPlan {
            reason,
            current: "boundary.tool_probe",
            transition: "transition.tool_probe",
            pending: vec!["probe_report"],
            frontier: vec!["probe_repo_structure", "probe_recent_logs"],
            hint: "Tool probing required before AO can continue.",
            weave: V::Null,
        },
        "weave_out_required" => {
            let evidence = context["evidence_references"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            let available = valid_evidence_references(&context["evidence_references"], context);
            BoundaryPlan {
                reason,
                current: "boundary.weave_out",
                transition: "transition.weave_out",
                pending: if available {
                    vec!["weave_back_result"]
                } else {
                    vec!["weave_back_result", "evidence_references"]
                },
                frontier: vec!["compare_frontier_a", "compare_frontier_b"],
                hint: if available {
                    "Weave-out request emitted with verified evidence references. Resume with a structured external comparison result."
                } else {
                    "Weave-out is blocked until a verified evidence_references manifest is supplied."
                },
                weave: if available {
                    json!({"objective":"compare candidate execution frontiers","artifacts":["frontier-a.json","frontier-b.json"],"evidence_references":evidence})
                } else {
                    V::Null
                },
            }
        }
        _ => BoundaryPlan {
            reason: "clarification_required",
            current: "boundary.clarification",
            transition: "transition.clarify",
            pending: vec!["confirmed_scope"],
            frontier: vec!["confirm_target_scope", "continue_with_confirmed_plan"],
            hint: "Clarification required. Resume with confirmed_scope in payload.",
            weave: V::Null,
        },
    }
}

fn merge_history(existing: &V, incoming: &V) -> V {
    let mut result = existing.as_array().cloned().unwrap_or_default();
    if let Some(items) = incoming.as_array() {
        for item in items {
            if !result.contains(item) {
                result.push(item.clone());
            }
        }
    }
    json!(result)
}

fn resume(args: &[String]) -> Result<V> {
    let options = session_options(
        args,
        &["--session-dir", "--session-id", "--result-file"],
        &["--audit-output", "--workspace-root"],
    )?;
    let session_id = get(&options, "--session-id").ok_or("missing session id")?;
    if !valid_session_id(session_id) {
        return Err("invalid session id".into());
    }
    let directory_input =
        Path::new(get(&options, "--session-dir").ok_or("missing session directory")?);
    ensure_outside_skill(directory_input)?;
    let directory = directory_input.canonicalize()?;
    let snapshot_path = directory.join(format!("session_{session_id}_workflow.json"));
    let event_path = directory.join(format!("session_{session_id}_events.jsonl"));
    let runtime_path = directory.join(format!("session_{session_id}_runtime.workflow.json"));
    let pointer_path = directory.join(format!(
        "session_{session_id}_runtime.workflow.pointer.json"
    ));
    if !event_path.is_file() {
        return Err("AO session is missing its event log file".into());
    }
    if !snapshot_path.is_file() || !runtime_path.is_file() {
        return Err("AO session files are missing".into());
    }
    let _lock = SessionLock::acquire(&snapshot_path)?;
    let envelope = read_json(get(&options, "--result-file").ok_or("missing result file")?)?;
    let transition = field(&envelope, "transition_id")?;
    let incoming = envelope
        .get("payload")
        .filter(|value| value.is_object())
        .ok_or("resume payload must be an object")?;
    if envelope
        .get("execution_error")
        .is_some_and(|v| !v.is_null())
        || envelope.get("wait_id").is_some_and(|v| !v.is_null())
    {
        return Err("execution_error and wait_id are workflow-file-only resume fields".into());
    }
    let mut snapshot = read_json(snapshot_path.to_str().ok_or("invalid snapshot path")?)?;
    if snapshot["status"] != "blocked" {
        return Err(format!(
            "Workflow is not in a resumable state ({})",
            snapshot["status"]
        )
        .into());
    }
    if snapshot["last_transition_id"] != transition {
        return Err("result transition does not match the current workflow boundary".into());
    }
    for (key, value) in incoming.as_object().ok_or("payload must be object")? {
        if key != "replan_history" {
            snapshot["context"][key] = value.clone();
        }
    }
    let existing = snapshot["context"]
        .get("replan_history")
        .cloned()
        .unwrap_or(V::Null);
    let incoming_history = incoming.get("replan_history").cloned().unwrap_or(V::Null);
    let mut history = merge_history(&existing, &incoming_history);
    let replan = meaningful(&incoming["blocker_report"])
        || incoming["replan_requested"] == true
        || (snapshot["last_boundary_reason"] == "replan_required"
            && meaningful(&incoming["outcome"]));
    if replan {
        history.as_array_mut().ok_or("replan history is not an array")?.push(json!({"sequence":snapshot["audit_step_sequence"].as_u64().unwrap_or(0)+1,"recorded_at":ask::utc_text(ask::now_seconds()),"workflow_file":snapshot_path,"workflow_instance_file":runtime_path,"current_node_id":snapshot["current_node_id"],"last_transition_id":transition,"blocker_reason":snapshot["last_boundary_reason"],"blocker_report":incoming["blocker_report"],"attempted_action":incoming.get("attempted_action").or_else(||incoming.get("selected_frontier_action")),"outcome":incoming.get("outcome").or_else(||incoming.get("blocker_report")),"attempt_history":incoming["attempt_history"],"evidence_references":incoming["evidence_references"],"event_log_file":event_path,"replan_strategy":incoming["replan_strategy"],"replan_anchor":incoming["replan_anchor"],"candidate_terminal_path":incoming["candidate_terminal_path"],"rollback_plan":incoming["rollback_plan"],"resume_payload":incoming}));
    }
    snapshot["context"]["replan_history"] = history;
    let completed = (snapshot["context"]["mark_completed"] == true
        || snapshot["context"]["completed"] == true
        || snapshot["context"]["is_completed"] == true)
        && meaningful(&snapshot["context"]["terminal_evidence"]);
    let boundary = if completed {
        BoundaryPlan {
            reason: "completed",
            current: "state.completed",
            transition: "transition.completed",
            pending: vec![],
            frontier: vec![],
            hint: "AO completed with provided terminal evidence.",
            weave: V::Null,
        }
    } else {
        plan(&snapshot["context"])
    };
    snapshot["status"] = json!(if completed { "completed" } else { "blocked" });
    if completed {
        snapshot["current_node_id"] = json!(boundary.current);
        snapshot["last_transition_id"] = V::Null;
        snapshot["last_boundary_reason"] = V::Null;
        snapshot["pending_requirements"] = V::Null;
        snapshot["next_frontier"] = V::Null;
        snapshot["human_or_agent_hint"] = json!(boundary.hint);
        snapshot["weave_out_request"] = V::Null;
    } else {
        snapshot["current_node_id"] = json!(boundary.current);
        snapshot["last_transition_id"] = json!(boundary.transition);
        snapshot["last_boundary_reason"] = json!(boundary.reason);
        snapshot["pending_requirements"] = json!(boundary.pending);
        snapshot["next_frontier"] = json!(boundary.frontier);
        snapshot["human_or_agent_hint"] = json!(boundary.hint);
        snapshot["weave_out_request"] = boundary.weave.clone();
    }
    snapshot["updated_at"] = json!(ask::utc_text(ask::now_seconds()));
    snapshot["audit_step_sequence"] = json!(
        snapshot["audit_step_sequence"]
            .as_u64()
            .unwrap_or(0)
            .saturating_add(1)
    );
    let mut runtime = current_runtime_for_resume(session_id, &runtime_path, &pointer_path)?;
    update_runtime(
        &mut runtime,
        &snapshot["context"],
        &boundary,
        if completed { "completed" } else { "blocked" },
    )?;
    workflow::validate(&runtime, "rust-ao")?;
    write_json(&snapshot_path, &snapshot)?;
    write_json(&runtime_path, &runtime)?;
    write_json(
        &pointer_path,
        &json!({
            "workflow_instance_file": runtime_path,
            "updated_at": ask::utc_text(ask::now_seconds()),
        }),
    )?;
    let audit = audit_artifacts(
        &runtime,
        &runtime_path,
        &snapshot,
        get(&options, "--audit-output"),
        get(&options, "--workspace-root"),
        if completed { "completed" } else { "blocked" },
    )?;
    record_boundary(
        &event_path,
        json!({"event":"resume","transitionId":transition,"status":snapshot["status"],"updatedAt":snapshot["updated_at"],"auditArtifacts":audit["audit_artifacts"]}),
        &snapshot,
        &runtime_path,
        &audit,
    )?;
    Ok(payload(
        session_id,
        &snapshot_path,
        &runtime_path,
        &event_path,
        &snapshot,
        &audit,
    ))
}

pub(super) fn dispatch(cmd: &str, args: &[String]) -> Result<ExitCode> {
    let result = match cmd {
        "run" => run(args)?,
        "resume" => resume(args)?,
        _ => return Err("unsupported legacy AO session command".into()),
    };
    Ok(cli::print("agent", &legacy_session_frames(result)))
}

fn legacy_session_frames(payload: V) -> V {
    let status = payload["status"].as_str().unwrap_or("failed");
    let progress = json!({
        "status": payload["status"],
        "session_id": payload["session_id"],
        "workflow_file": payload["workflow_file"],
        "workflow_instance_file": payload["workflow_instance_file"],
        "event_log_file": payload["event_log_file"],
        "current_node_id": payload["current_node_id"],
        "boundary_reason": payload["boundary_reason"],
        "human_or_agent_hint": payload["human_or_agent_hint"],
        "must_show_to_user_files": payload["must_show_to_user_files"],
        "workflow_location_summary": payload["workflow_location_summary"],
        "audit_artifacts": payload["audit_artifacts"],
    });
    let mut frames = vec![json!({
        "type": "progress",
        "timestampUtc": ask::utc_text(ask::now_seconds()),
        "payload": progress,
    })];
    frames.push(json!({
        "type": if status == "completed" { "result" } else { "boundary" },
        "timestampUtc": ask::utc_text(ask::now_seconds()),
        "payload": payload,
    }));
    json!({ "frames": frames, "exit": if status == "completed" { 0 } else { 3 } })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn session_ids_reject_paths() {
        for value in ["../session", "x/y", ""] {
            assert!(!valid_session_id(value));
        }
        assert!(valid_session_id("20261229_12345"));
    }
    #[test]
    fn replan_history_merge_keeps_distinct_entries() {
        assert_eq!(
            merge_history(
                &json!([{"sequence":1}]),
                &json!([{"sequence":1},{"sequence":2}])
            ),
            json!([{"sequence":1},{"sequence":2}])
        );
    }

    #[test]
    fn legacy_session_output_uses_ao_progress_and_terminal_frames() {
        let blocked = legacy_session_frames(json!({"status":"blocked","session_id":"s"}));
        assert_eq!(blocked["exit"], 3);
        assert_eq!(blocked["frames"][0]["type"], "progress");
        assert_eq!(blocked["frames"][1]["type"], "boundary");

        let completed = legacy_session_frames(json!({"status":"completed","session_id":"s"}));
        assert_eq!(completed["exit"], 0);
        assert_eq!(completed["frames"][1]["type"], "result");
    }

    #[test]
    fn external_runtime_merge_preserves_session_identity_and_context() {
        let current = json!({
            "instanceId":"session-1",
            "runtimeBinding":"rust-ao",
            "runtimeVersion":VERSION,
            "version":4,
            "status":"blocked",
            "lastActivityUtc":"session-time",
        });
        let external = json!({
            "instanceId":"candidate-1",
            "runtimeBinding":"rust-ao",
            "runtimeVersion":VERSION,
            "version":7,
            "status":"running",
            "lastActivityUtc":"candidate-time",
            "nodes":{},
            "context":{"candidate_fact":"kept"},
        });

        let mut merged = merge_external_runtime(&current, external, "session-1").unwrap();
        assert_eq!(merged["instanceId"], "session-1");
        assert_eq!(merged["version"], 7);
        assert_eq!(merged["status"], "blocked");
        assert_eq!(merged["lastActivityUtc"], "session-time");
        assert_eq!(merged["context"]["candidate_fact"], "kept");
        let boundary = BoundaryPlan {
            reason: "replan_required",
            current: "state.replan_current",
            transition: "transition.design_from_current",
            pending: vec!["replan_evidence_references"],
            frontier: vec![],
            hint: "resume",
            weave: V::Null,
        };
        update_runtime(
            &mut merged,
            &json!({"durable_fact":"from-session"}),
            &boundary,
            "blocked",
        )
        .unwrap();
        assert_eq!(merged["context"]["durable_fact"], "from-session");
    }

    #[test]
    fn external_runtime_merge_rejects_owner_and_version_mismatches() {
        let current = json!({"version":1,"status":"blocked","lastActivityUtc":"now"});
        let base = json!({
            "runtimeBinding":"rust-ao","runtimeVersion":VERSION,"nodes":{},"context":{}
        });
        let mut skill_owned = base.clone();
        skill_owned["ownerSkillSlug"] = json!("target-skill");
        assert!(merge_external_runtime(&current, skill_owned, "session-1").is_err());

        let mut wrong_version = base;
        wrong_version["runtimeVersion"] = json!("0.0.0");
        assert!(merge_external_runtime(&current, wrong_version, "session-1").is_err());
    }

    #[test]
    fn native_legacy_run_resume_writes_runtime_events_and_audit() {
        let root = env::temp_dir().join(format!(
            "loom-ao-session-test-{}-{}",
            std::process::id(),
            now_ms().unwrap()
        ));
        fs::create_dir_all(&root).unwrap();
        let objective = root.join("objective.md");
        fs::write(&objective, "Inspect the current plan and evidence.").unwrap();
        let sessions = root.join("sessions");
        let audit = root.join("audit");
        let workspace = root.join("workspace");
        let args = vec![
            "--objective-file".into(),
            objective.to_string_lossy().into_owned(),
            "--session-dir".into(),
            sessions.to_string_lossy().into_owned(),
            "--audit-output".into(),
            audit.to_string_lossy().into_owned(),
            "--workspace-root".into(),
            workspace.to_string_lossy().into_owned(),
        ];
        let started = run(&args).unwrap();
        let id = started["session_id"].as_str().unwrap();
        let workflow_file = started["workflow_file"].as_str().unwrap();
        let snapshot = read_json(workflow_file).unwrap();
        let result = root.join("result.json");
        fs::write(&result,serde_json::to_vec(&json!({"transition_id":snapshot["last_transition_id"],"payload":{"confirmed_scope":true,"probe_report":{"ok":true}}})).unwrap()).unwrap();
        let resumed = resume(&[
            "--session-dir".into(),
            sessions.to_string_lossy().into_owned(),
            "--session-id".into(),
            id.to_owned(),
            "--result-file".into(),
            result.to_string_lossy().into_owned(),
            "--audit-output".into(),
            audit.to_string_lossy().into_owned(),
            "--workspace-root".into(),
            workspace.to_string_lossy().into_owned(),
        ])
        .unwrap();
        assert_eq!(resumed["current_node_id"], "boundary.tool_probe");
        assert!(Path::new(resumed["workflow_instance_file"].as_str().unwrap()).is_file());
        assert!(Path::new(resumed["event_log_file"].as_str().unwrap()).is_file());
        assert!(
            resumed["audit_artifacts"]["summary_file"]
                .as_str()
                .is_some()
        );
        assert_eq!(
            resumed["audit_artifacts"]["mermaid_delivery"]["status"],
            "workspace_mirror"
        );
        assert_eq!(
            resumed["audit_artifacts"]["mermaid_delivery"]["mirror_status"],
            "copied"
        );
        let _ = fs::remove_dir_all(root);
    }

    fn evidence_root(case: &str) -> PathBuf {
        let root = env::temp_dir().canonicalize().unwrap().join(format!(
            "loom-ao-evidence-{case}-{}-{}",
            std::process::id(),
            now_ms().unwrap()
        ));
        fs::create_dir(&root).unwrap();
        fs::create_dir(root.join("docs")).unwrap();
        fs::write(root.join("docs/trace.md"), "first\nlast\n").unwrap();
        root
    }

    fn citation(path: &str, end: usize, role: &str) -> V {
        json!({"path":path,"start_line":1,"end_line":end,"role":role})
    }

    // Both AO boundaries must reject a bad manifest atomically.
    fn check_evidence(mut context: V, references: V, valid: bool) {
        assert_eq!(
            valid_evidence_references(&references, &context),
            valid,
            "{context} {references}"
        );
        context["force_boundary_reason"] = json!("weave_out_required");
        context["evidence_references"] = references.clone();
        let weave = plan(&context);
        assert_eq!(weave.current, "boundary.weave_out");
        assert_eq!(weave.pending.contains(&"evidence_references"), !valid);
        if valid {
            assert_eq!(weave.weave["evidence_references"], references);
        } else {
            assert!(weave.weave.is_null());
        }
        context
            .as_object_mut()
            .unwrap()
            .remove("evidence_references");
        context["force_boundary_reason"] = json!("replan_required");
        context["replan_history"] = json!([{"blocker_report":"compile blocked"}]);
        context["replan_strategy"] = json!("continue_from_current");
        context["replan_anchor"] = json!("boundary.clarification");
        context["candidate_terminal_path"] = json!(["state.replan_current", "state.done"]);
        context["replan_evidence_references"] = references;
        assert_eq!(
            plan(&context).current,
            if valid {
                "state.replan_current"
            } else {
                "state.replan_strategy"
            }
        );
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn evidence_rejects_root_directory_and_file_links_even_inside_the_root() {
        #[cfg(unix)]
        use std::os::unix::fs::{symlink as symlink_dir, symlink as symlink_file};
        #[cfg(windows)]
        use std::os::windows::fs::{symlink_dir, symlink_file};
        let root = evidence_root("links");
        let docs = root.join("docs");
        let trace = docs.join("trace.md");
        symlink_dir(&docs, root.join("alias")).unwrap();
        symlink_file(&trace, docs.join("file-link.md")).unwrap();
        fs::write(root.join("outside.md"), "valid text").unwrap();
        symlink_file(root.join("outside.md"), docs.join("outside-link.md")).unwrap();
        let valid = citation("docs/trace.md", 2, "guide");
        check_evidence(json!({"evidence_root":root}), json!([valid]), true);
        for path in ["alias/trace.md", "docs/file-link.md"] {
            check_evidence(
                json!({"evidence_root":root}),
                json!([valid, citation(path, 1, "guide")]),
                false,
            );
        }
        check_evidence(
            json!({"evidence_root":root.join("alias")}),
            json!([citation("trace.md", 1, "guide")]),
            false,
        );
        check_evidence(
            json!({"evidence_root":docs}),
            json!([citation("outside-link.md", 1, "guide")]),
            false,
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn evidence_rejects_blank_roles_without_dropping_just_the_bad_entry() {
        let root = evidence_root("roles");
        let good = citation("docs/trace.md", 1, "guide");
        for role in ["", " ", "\t\r\n", "\u{2003}"] {
            let bad = citation("docs/trace.md", 2, role);
            check_evidence(json!({"evidence_root":root}), json!([good, bad]), false);
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn evidence_root_falls_back_only_for_absent_or_blank_roots() {
        let root = evidence_root("roots");
        let refs = json!([citation("docs/trace.md", 2, "guide")]);
        let missing = root.join("missing");
        for context in [
            json!({"evidence_root":" ","workspace_root":root}),
            json!({"evidence_root":null,"workspace_root":root,"runtime_output_root":missing}),
            json!({"evidence_root":"\t","workspace_root":"\r\n","runtime_output_root":root}),
            json!({"evidence_root":root,"workspace_root":missing}),
        ] {
            check_evidence(context, refs.clone(), true);
        }
        check_evidence(
            json!({"evidence_root":missing,"workspace_root":root}),
            refs,
            false,
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn evidence_spans_count_cr_lf_and_crlf_like_stream_reader() {
        let root = evidence_root("lines");
        for (text, lines) in [
            ("a\rb", 2),
            ("a\r\rb\r", 3),
            ("a\r\nb\nc\rd", 4),
            ("a\n\rb", 3),
            ("\r", 1),
            ("", 0),
        ] {
            fs::write(root.join("docs/trace.md"), text).unwrap();
            for end in [lines, lines + 1] {
                check_evidence(
                    json!({"evidence_root":root}),
                    json!([citation("docs/trace.md", end, "guide")]),
                    end > 0 && end == lines,
                );
            }
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn legacy_confirmed_scope_matches_dotnet_boolean_text_and_free_form_answers() {
        for value in ["false", "False", "FALSE", " False ", "\tfaLse\n"] {
            assert!(!confirmed_scope(&json!(value)));
            assert_eq!(
                plan(&json!({"confirmed_scope":value})).current,
                "boundary.clarification"
            );
        }
        for value in [
            json!(true),
            json!("true"),
            json!(" TrUe "),
            json!("scope approved"),
        ] {
            assert!(confirmed_scope(&value));
            assert_eq!(
                plan(&json!({"confirmed_scope":value})).current,
                "boundary.tool_probe"
            );
        }
    }
}
