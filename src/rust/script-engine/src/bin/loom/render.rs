#[cfg(test)]
mod parity;
mod report;
mod view;
use serde_json::{Value, json};
use std::{fs, io::Write, path::Path};

fn audit_step(
    audit_root: Option<&Path>,
    workflow_id: &str,
    action: &str,
) -> super::Result<(std::path::PathBuf, std::path::PathBuf, u64)> {
    let root = audit_root.map(Path::to_path_buf).unwrap_or_else(|| {
        std::env::temp_dir().join("techne-loom-audit").join(format!(
            "exec-{}-{}",
            std::process::id(),
            unique_suffix()
        ))
    });
    if root.as_os_str().is_empty() {
        return Err("invalid audit output".into());
    }
    super::native::outside(&root)
        .map_err(|e| format!("--audit-output cannot point inside a skill-owned directory: {e}"))?;
    fs::create_dir_all(&root)?;
    let root = root.canonicalize()?;
    if root.ancestors().any(|p| p.join("SKILL.md").exists()) {
        return Err("audit output must be outside skill directories".into());
    }
    let steps = root.join(format!("wf-{}", segment(workflow_id, "workflow")));
    fs::create_dir_all(&steps)?;
    if !steps.canonicalize()?.starts_with(&root) {
        return Err("audit workflow directory escapes output root".into());
    }
    for sequence in 1u64.. {
        let candidate = steps.join(format!("step-{sequence:04}-{action}"));
        match fs::create_dir(&candidate) {
            Ok(()) => return Ok((root, candidate, sequence)),
            Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists && matches!(action,"compiled"|"rendered")=>{
                return Err(format!("Refusing to overwrite existing audit artifacts in {} (workflow.mermaid.md, workflow.html, workflow.json). Choose a different audit output root.",candidate.display()).into())
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Err("audit sequence exhausted".into())
}

#[derive(Debug)]
struct DeliveryError(Value);
impl std::fmt::Display for DeliveryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}
impl std::error::Error for DeliveryError {}

// The caller has just reserved this step with create_dir. A failed writer
// must not leave a directory that looks like an already completed delivery.
fn publish_step(
    step: &Path,
    mermaid: &str,
    html: &str,
    write_files: impl FnOnce() -> super::Result<()>,
) -> super::Result<()> {
    check_delivery(step, mermaid, html)
        .and_then(|_| write_files())
        .inspect_err(|_| {
            let _ = fs::remove_dir_all(step);
        })
}

fn check_delivery(step: &Path, mermaid: &str, html: &str) -> super::Result<()> {
    if !mermaid.contains("flowchart ")
        || !mermaid.contains('[')
        || !html.trim_end().ends_with("</html>")
    {
        return Err(Box::new(DeliveryError(
            json!({"step_directory":step,"mermaid_delivery":{
            "status":"delivery_failed","artifact_generated":false,"link_resolvable":false,"card_input_file":null,"card_fallback":null,
            "error":"Workflow diagram or HTML is truncated."}}),
        )));
    }
    Ok(())
}

pub(super) fn model_view_artifacts(artifacts: &Value) -> Value {
    json!({
        "workflow_id": artifacts["workflow_id"],
        "action": artifacts["action"],
        "sequence": artifacts["sequence"],
    })
}

pub(super) fn write(
    w: &Value,
    module: &str,
    action: &str,
    workflow_file: &Path,
    audit_root: Option<&Path>,
) -> super::Result<Value> {
    write_session(w, module, action, workflow_file, audit_root, "")
}

pub(super) fn write_session(
    w: &Value,
    module: &str,
    action: &str,
    workflow_file: &Path,
    audit_root: Option<&Path>,
    summary: &str,
) -> super::Result<Value> {
    let workflow_id = w["instanceId"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or("workflow");
    let script_output = action == "compiled" && !workflow_file.exists();
    let action_segment = segment(
        if script_output {
            "script-compiled"
        } else {
            action
        },
        "action",
    );
    let feedback = if action == "compiled" && !script_output {
        Some(super::feedback::success(workflow_file, module, w)?)
    } else {
        None
    };
    let (root, step, sequence) = audit_step(audit_root, workflow_id, &action_segment)?;
    let graph = view::Graph::new(w, module);
    let mut mermaid = graph.mermaid();
    if !summary.is_empty() {
        let comments = summary
            .lines()
            .map(|s| {
                format!(
                    "  %% {}\n",
                    s.replace(['\r', '`'], " ").replace("%%{", "% %{")
                )
            })
            .collect::<String>();
        if let Some(at) = mermaid.rfind("\n```") {
            mermaid.insert_str(at + 1, &comments);
        }
    }
    let analysis = analysis(w, workflow_id);
    let dataflow = analysis["dataflow"].clone();
    let mut html = html(workflow_id, module, action, workflow_file, &mermaid);
    if let Some(at) = html.rfind("</main>") {
        let mut details = graph.html();
        if let Some(feedback) = feedback {
            details.push_str(&report::audit(w, &feedback, &analysis));
        }
        html.insert_str(at, &details);
    }
    if !summary.is_empty()
        && let Some(at) = html.rfind("</main>")
    {
        html.insert_str(
            at,
            &format!(
                "<h2>Audit Summary</h2><pre>{}</pre>",
                html_escape(&summary.replace(" | ", ", "))
            ),
        );
    }
    let workflow_path = step.join("workflow.json");
    let mermaid_path = step.join("workflow.mermaid.md");
    let html_path = step.join("workflow.html");
    let analysis_path = step.join("workflow.analysis.json");
    let dataflow_path = step.join("workflow.dataflow.json");
    publish_step(&step, &mermaid, &html, || {
        write_new(&workflow_path, &serde_json::to_vec_pretty(w)?)?;
        write_new(&mermaid_path, mermaid.as_bytes())?;
        write_new(&html_path, html.as_bytes())?;
        write_new(&analysis_path, &serde_json::to_vec_pretty(&analysis)?)?;
        write_new(&dataflow_path, &serde_json::to_vec_pretty(&dataflow)?)?;
        Ok(())
    })?;

    let mermaid_url = file_url(&mermaid_path)?;
    let html_url = file_url(&html_path)?;
    let analysis_url = file_url(&analysis_path)?;
    let dataflow_url = file_url(&dataflow_path)?;
    let workflow_url = file_url(&workflow_path)?;
    let must_show = vec![
        mermaid_url.clone(),
        html_url.clone(),
        analysis_url.clone(),
        dataflow_url.clone(),
        workflow_url.clone(),
    ];
    Ok(json!({
        "audit_artifacts": {
            "output_root": root,
            "workflow_id": workflow_id,
            "sequence": sequence,
            "action": action_segment,
            "step_directory": step,
            "mermaid_file": mermaid_url,
            "html_file": html_url,
            "workflow_backup_file": workflow_path,
            "summary_file": null,
            "analysis_file": analysis_url,
            "dataflow_file": dataflow_url,
            "compile_feedback_file": null,
            "mermaid_delivery": delivery(&step,None,None)?
        },
        "must_show_to_user_files": must_show
    }))
}

pub(super) fn delivery(
    step: &Path,
    source: Option<&Path>,
    manifest: Option<&Path>,
) -> super::Result<Value> {
    let mermaid_path = step.join("workflow.mermaid.md");
    let html_path = step.join("workflow.html");
    let mermaid_url = file_url(&mermaid_path)?;
    let html_url = file_url(&html_path)?;
    let optional_sha256 = |name: &str| {
        let file = step.join(name);
        file.is_file().then(|| sha256(&file)).transpose()
    };
    Ok(json!({
        "status": "runtime_path_only", "mermaid_file": mermaid_url, "html_file": html_url,
        "workspace_root": null, "workspace_step_directory": null, "workspace_mermaid_file": null,
        "workspace_html_file": null, "mirror_status": "not-requested", "mermaid_exists": true,
        "html_exists": true, "mermaid_readable": true, "html_readable": true,
        "mermaid_size_bytes": fs::metadata(&mermaid_path)?.len(), "html_size_bytes": fs::metadata(&html_path)?.len(),
        "mermaid_sha256": sha256(&mermaid_path)?, "html_sha256": sha256(&html_path)?,
        "preview_status": "html_available", "card_status": "unavailable", "card_input_file": mermaid_path,
        "card_fallback": null, "source_step_directory": source, "reuse_manifest_file": manifest,
        "error": null, "workspace_relative_mermaid_file": null, "workspace_relative_html_file": null,
        "workspace_analysis_file": null, "workspace_dataflow_file": null,
        "workspace_relative_analysis_file": null, "workspace_relative_dataflow_file": null,
        "analysis_sha256": optional_sha256("workflow.analysis.json")?, "dataflow_sha256": optional_sha256("workflow.dataflow.json")?,
        "mirror_error":null,
        "generation_status": if source.is_some() {"reused"} else {"fresh"}, "artifact_generated": true, "link_resolvable": false,
        "visual_preview_rendered": false, "card_display_available": false
    }))
}

pub(super) fn failed_compile(
    w: &Value,
    workflow_file: &Path,
    feedback: &Value,
    audit_root: Option<&Path>,
) -> super::Result<Value> {
    let workflow_id = w["instanceId"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or("workflow");
    let (root, step, sequence) = audit_step(audit_root, workflow_id, "compile-failed")?;
    let workflow_backup = step.join("workflow.json");
    let feedback_file = step.join("workflow.compile-feedback.json");
    let result = (|| -> super::Result<()> {
        write_new(&workflow_backup, &fs::read(workflow_file)?)?;
        write_new(&feedback_file, &serde_json::to_vec_pretty(feedback)?)?;
        Ok(())
    })();
    if let Err(e) = result {
        let _ = fs::remove_dir_all(&step);
        return Err(e);
    }
    let workflow_url = file_url(&workflow_backup)?;
    let feedback_url = file_url(&feedback_file)?;
    Ok(json!({
        "audit_artifacts": {"output_root":root,"workflow_id":workflow_id,"sequence":sequence,"action":"compile-failed",
            "step_directory":step,"mermaid_file":null,"html_file":null,"workflow_backup_file":workflow_backup,
            "summary_file":null,"analysis_file":null,"dataflow_file":null,"compile_feedback_file":feedback_file},
        "must_show_to_user_files":[file_url(workflow_file)?,workflow_url, feedback_url]
    }))
}

fn analysis(w: &Value, id: &str) -> Value {
    let nodes = w["nodes"].as_object();
    let mut states = Vec::<String>::new();
    let mut transitions = Vec::<String>::new();
    let mut counts = serde_json::Map::new();
    let mut inputs = Vec::<String>::new();
    let mut published = Vec::<String>::new();
    let mut branches = Vec::<Value>::new();
    let mut loops = Vec::<Value>::new();
    let mut node_artifacts = Vec::<Value>::new();
    let mut edges = Vec::<(String, String, String)>::new();
    if let Some(nodes) = nodes {
        for (key, node) in nodes {
            let kind = node["$kind"].as_str().unwrap_or("");
            if kind.eq_ignore_ascii_case("state") {
                states.push(key.clone());
            } else if node.get("targetNodeId").is_some() || kind.eq_ignore_ascii_case("command") {
                transitions.push(key.clone());
            }
        }
        for key in &transitions {
            let node = &w["nodes"][key];
            if let Some(step) = node["stepKind"].as_str() {
                let next = counts.get(step).and_then(Value::as_u64).unwrap_or(0) + 1;
                counts.insert(step.to_owned(), json!(next));
            }
            let req = node["command"]["parameters"]["requiredInputs"]
                .as_array()
                .cloned()
                .or_else(|| node["requiredInputs"].as_array().cloned())
                .unwrap_or_default();
            inputs.extend(req.iter().filter_map(Value::as_str).map(str::to_owned));
            for family in node["publishesOutputFamilies"]
                .as_array()
                .into_iter()
                .flatten()
                .chain(node["outputFamilies"].as_array().into_iter().flatten())
                .filter_map(Value::as_str)
            {
                published.push(family.to_owned());
            }
            node_artifacts.push(json!({"nodeId":key,"nodeKind":"transition",
                "outputPaths":node["outputPath"].as_str().map(|s|vec![s]).unwrap_or_default(),
                "outputFamilies":node["publishesOutputFamilies"].as_array().cloned().or_else(||node["outputFamilies"].as_array().cloned()).unwrap_or_default(),
                "gateIds":node["satisfiesGateIds"].as_array().cloned().or_else(||node["gateIds"].as_array().cloned()).unwrap_or_default()}));
        }
        for state_id in &states {
            let state = &w["nodes"][state_id];
            node_artifacts.push(json!({"nodeId":state_id,"nodeKind":"state","outputPaths":[],"outputFamilies":[],"gateIds":[]}));
            for group in state["groups"].as_array().into_iter().flatten() {
                let tids: Vec<String> = group["transitionIds"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .filter(|tid| nodes.contains_key(*tid))
                    .map(str::to_owned)
                    .collect();
                let mut guards: Vec<String> = tids
                    .iter()
                    .map(|tid| {
                        nodes
                            .get(tid)
                            .and_then(|n| {
                                n["guardExpression"]["source"]
                                    .as_str()
                                    .or_else(|| n["guardExpression"].as_str())
                            })
                            .unwrap_or("true")
                            .to_owned()
                    })
                    .collect();
                let conditional = tids.iter().any(|tid| {
                    nodes.get(tid).is_some_and(|n| {
                        n["stepKind"]
                            .as_str()
                            .is_some_and(|k| k.eq_ignore_ascii_case("conditionBranch"))
                    })
                }) || guards.iter().any(|g| !g.eq_ignore_ascii_case("true"));
                guards.sort();
                guards.dedup();
                if tids.len() > 1 || conditional {
                    let is_switch = tids.len() > 2;
                    branches.push(json!({"stateId":state_id,"groupId":group["id"],"transitionIds":tids,"guardExpressions":guards,"isSwitchLike":is_switch}));
                }
                for tid in group["transitionIds"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                {
                    if let Some(target) = nodes
                        .get(tid)
                        .and_then(|n| n["targetNodeId"].as_str())
                        .filter(|t| {
                            nodes
                                .get(*t)
                                .is_some_and(|n| n["$kind"].as_str() == Some("state"))
                        })
                    {
                        edges.push((state_id.clone(), target.to_owned(), tid.to_owned()));
                    }
                }
            }
        }
        for (from, to, transition) in &edges {
            let self_loop = from == to;
            let has_return_path = path_exists(to, from, &edges, &mut Vec::new());
            if self_loop || has_return_path {
                loops.push(json!({"sourceStateId":from,"targetStateId":to,"transitionId":transition,"isSelfLoop":self_loop}));
            }
        }
        node_artifacts.sort_by(|a, b| a["nodeId"].as_str().cmp(&b["nodeId"].as_str()));
    }
    inputs.sort();
    inputs.dedup();
    published.sort();
    published.dedup();
    let dataflow_transitions: Vec<Value> = transitions.iter().map(|key| {
        let node=&w["nodes"][key];
        let input_paths=node["command"]["parameters"]["requiredInputs"].as_array().cloned().or_else(||node["inputPaths"].as_array().cloned()).unwrap_or_default();
        let output=node["outputPath"].as_str();
        let families=node["publishesOutputFamilies"].as_array().cloned().or_else(||node["outputFamilies"].as_array().cloned()).unwrap_or_default();
        json!({"transitionId":key,"stepKind":node["stepKind"],"inputPaths":input_paths,"payloadPaths":input_paths.clone(),
            "resumeOutputKey":node["command"]["parameters"]["resumeOutputKey"],"outputPath":output,"projectionMode":node["command"]["parameters"]["projectionMode"],
            "outputBindings":node["command"]["parameters"]["outputBindings"].as_object().cloned().unwrap_or_default(),"producedContextPaths":output.map(|s|vec![s]).unwrap_or_default(),
            "publishedOutputFamilies":families,"satisfiedGateIds":node["satisfiesGateIds"].as_array().cloned().or_else(||node["satisfiedGateIds"].as_array().cloned()).unwrap_or_default(),
            "routeNames":node["routeNames"].as_array().cloned().unwrap_or_default(),"unresolvedOutputFamilies":[],
            "emitterKind":if node["command"]["kind"]=="tool" {"externalResult"} else {"workflow"},"updatesKeys":node["updatesKeys"].as_array().cloned().unwrap_or_default(),"toolName":node["command"]["name"]})
    }).collect();
    let mut gate_ids: Vec<String> = w["validation"]["gates"]
        .as_object()
        .map(|g| g.keys().cloned().collect())
        .unwrap_or_default();
    for key in &transitions {
        gate_ids.extend(
            w["nodes"][key]["satisfiesGateIds"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned),
        );
    }
    gate_ids.sort();
    gate_ids.dedup();
    let mut user_seams = Vec::new();
    let mut runtime_seams = Vec::new();
    for key in &transitions {
        let node = &w["nodes"][key];
        let mode = node["ownedInputMode"].as_str().unwrap_or("");
        let kind = node["stepKind"].as_str().unwrap_or("");
        if kind.eq_ignore_ascii_case("askUser") || mode.eq_ignore_ascii_case("user") {
            user_seams.push(json!({"transitionId":key,"stepKind":node["stepKind"],"ownedInputMode":node["ownedInputMode"]}));
        }
        if kind.eq_ignore_ascii_case("waitResume") || mode.eq_ignore_ascii_case("runtime") {
            runtime_seams.push(json!({"transitionId":key,"stepKind":node["stepKind"],"ownedInputMode":node["ownedInputMode"]}));
        }
    }
    let control_risk = !loops.is_empty() && !branches.is_empty();
    let dataflow = json!({"instanceId":id,"transitions":dataflow_transitions,"gateRequiredOutputFamilies":super::governance::gate_families(w),"issues":[],"isResolved":true});
    json!({"instanceId":id,"stateCount":states.len(),"transitionCount":transitions.len(),"stepKindCounts":counts,"requestedInputFields":inputs,
        "publishedOutputFamilies":published,"branches":branches,"loops":loops,"userSeams":user_seams,"runtimeSeams":runtime_seams,"gateIds":gate_ids,
        "declaredUserOwnedFields":w["validation"]["declaredUserOwnedFields"].as_array().cloned().unwrap_or_default(),
        "reservedRuntimeOwnedFields":w["validation"]["reservedRuntimeOwnedFields"].as_array().cloned().unwrap_or_default(),
        "nodeArtifactMap":node_artifacts,"dataflow":dataflow,"hasTuringCompleteControlRisk":control_risk})
}

fn path_exists(
    current: &str,
    target: &str,
    edges: &[(String, String, String)],
    visited: &mut Vec<String>,
) -> bool {
    if current == target {
        return true;
    }
    if visited.iter().any(|v| v == current) {
        return false;
    }
    visited.push(current.to_owned());
    edges
        .iter()
        .filter(|(from, _, _)| from == current)
        .any(|(_, next, _)| path_exists(next, target, edges, visited))
}

fn html(id: &str, module: &str, action: &str, workflow_file: &Path, mermaid: &str) -> String {
    let escaped = html_escape(mermaid);
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>Workflow audit</title><style>body{{font:16px system-ui,sans-serif;max-width:72rem;margin:3rem auto;padding:0 1rem;color:#192536}}pre{{padding:1rem;background:#f4f6f8;overflow:auto}}dt{{font-weight:700}}dd{{margin-bottom:.5rem}}table{{width:100%;border-collapse:collapse;margin:1rem 0}}th,td{{padding:.6rem;text-align:left;border-bottom:1px solid #ccd5de}}.wf-state-active{{background:#fff7ed;outline:2px solid #ea580c}}.wf-legend,.ao-legend{{display:flex;gap:1rem;flex-wrap:wrap}}dd,td{{overflow-wrap:anywhere}}summary{{cursor:pointer;padding:.45rem 0}}@media(max-width:640px){{body{{font-size:14px}}dd{{margin-left:.5rem}}}}</style></head><body><main><p>TECHNE LOOM / WORKFLOW AUDIT</p><h1>Workflow audit</h1><dl><dt>Workflow</dt><dd>{}</dd><dt>Module</dt><dd>{}</dd><dt>Action</dt><dd>{}</dd><dt>Source file</dt><dd>{}</dd></dl><h2>Workflow diagram</h2><pre>{}</pre></main></body></html>",
        html_escape(id),
        html_escape(module),
        html_escape(action),
        html_escape(&workflow_file.display().to_string()),
        escaped
    )
}
fn segment(value: &str, fallback: &str) -> String {
    let s: String = value
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let s = s.trim_matches('-');
    if s.is_empty() {
        fallback.into()
    } else {
        s.chars().take(80).collect()
    }
}
fn label_escape(s: &str) -> String {
    s.replace('"', "'")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('`', "&#96;")
        .replace('|', "/")
        .replace(['\n', '\r'], " ")
}
fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
fn write_new(path: &Path, bytes: &[u8]) -> super::Result<()> {
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    Ok(())
}
fn unique_suffix() -> String {
    format!(
        "{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    )
}
pub(super) fn file_url(path: &Path) -> super::Result<String> {
    let p = path.canonicalize()?;
    let raw = p.to_string_lossy();
    #[cfg(windows)]
    let raw = format!("/{}", raw.trim_start_matches(r"\\?\").replace('\\', "/"));
    let mut encoded = String::new();
    for b in raw.bytes() {
        if b.is_ascii_alphanumeric() || b"/-._~:".contains(&b) {
            encoded.push(b as char);
        } else {
            encoded.push_str(&format!("%{b:02X}"));
        }
    }
    Ok(format!("file://{encoded}"))
}
fn sha256(path: &Path) -> super::Result<String> {
    Ok(super::ask::sha256(&fs::read(path)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn renders_real_nodes_and_safe_urls_without_overwriting() {
        let root = std::env::temp_dir().join(format!("loom-render-test-{}", unique_suffix()));
        let wf = json!({"instanceId":"wf test","nodes":{"state.start":{"$kind":"state","name":"Start","groups":[{"transitionIds":["go"]}]},"go":{"$kind":"command","name":"Do it","targetNodeId":"state.end","stepKind":"tool","outputPath":"result.go"},"state.end":{"$kind":"state","name":"End","groups":[]}}});
        let first = write(&wf, "skill", "progress", Path::new("in.json"), Some(&root)).unwrap();
        let artifacts = &first["audit_artifacts"];
        let markdown = fs::read_to_string(
            std::path::PathBuf::from(artifacts["step_directory"].as_str().unwrap())
                .join("workflow.mermaid.md"),
        )
        .unwrap();
        assert!(markdown.contains("state.start -->|Do it| state.end"));
        assert_eq!(
            first["must_show_to_user_files"].as_array().unwrap().len(),
            5
        );
        let second = write(&wf, "skill", "progress", Path::new("in.json"), Some(&root)).unwrap();
        assert_eq!(second["audit_artifacts"]["sequence"], 2);
        let _ = fs::remove_dir_all(root);
    }
}
