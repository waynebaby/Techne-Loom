mod graph;
pub(crate) mod strict;
use super::*;
use graph::Graph;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

const SESSION_SCHEMA: &str = "loom.workflow-fragment-session.v1";
const BLUEPRINT_SCHEMA: &str = "loom.workflow-fragment-blueprint.v1";

fn options(args: &[String], repeated: &[&str]) -> Result<BTreeMap<String, Vec<String>>> {
    let mut values = BTreeMap::<String, Vec<String>>::new();
    let mut index = 0;
    while index < args.len() {
        let key = args[index].as_str();
        if !key.starts_with("--") || index + 1 >= args.len() || args[index + 1].starts_with("--") {
            return Err(format!("invalid fragment-design option '{}'.", args[index]).into());
        }
        if !repeated.contains(&key) && values.contains_key(key) {
            return Err(format!("repeated fragment-design option '{key}'.").into());
        }
        values
            .entry(key.to_owned())
            .or_default()
            .push(args[index + 1].clone());
        index += 2;
    }
    Ok(values)
}

fn option<'a>(options: &'a BTreeMap<String, Vec<String>>, key: &str) -> Result<&'a str> {
    options
        .get(key)
        .and_then(|values| values.first())
        .map(String::as_str)
        .ok_or_else(|| format!("required fragment-design option '{key}' is missing.").into())
}

fn allow(options: &BTreeMap<String, Vec<String>>, names: &[&str]) -> Result<()> {
    if let Some(key) = options.keys().find(|key| !names.contains(&key.as_str())) {
        return Err(format!("unexpected fragment-design option '{key}'.").into());
    }
    Ok(())
}

fn read(path: &str) -> Result<V> {
    strict::parse(&fs::read_to_string(path)?)
}

fn write_json(path: &Path, value: &V, create_new: bool) -> Result<()> {
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    let mut temp_name = path.as_os_str().to_owned();
    temp_name.push(format!(".loom-{}.tmp", std::process::id()));
    let temp = Path::new(&temp_name);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(temp)?;
    let result = (|| -> Result<()> {
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        if create_new {
            fs::hard_link(temp, path)?;
        } else {
            ask::replace_file(temp, path)?;
        }
        Ok(())
    })();
    let _ = fs::remove_file(temp);
    result
}

fn digest(value: &str) -> String {
    ask::sha256(value.as_bytes())
}

fn now_ms() -> Result<u64> {
    Ok(std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis()
        .try_into()?)
}

fn read_session(root: &str) -> Result<(PathBuf, V)> {
    let requested = Path::new(root);
    if fs::symlink_metadata(requested)?.file_type().is_symlink() {
        return Err("workflow design session directory cannot be a link".into());
    }
    let root = requested.canonicalize()?;
    let temp = env::temp_dir().canonicalize()?;
    if root.parent() != Some(temp.as_path())
        || !root
            .file_name()
            .and_then(|x| x.to_str())
            .is_some_and(|x| x.starts_with("loom-fragment-session-rust-"))
    {
        return Err(
            "expected a private Rust Loom fragment session under the system temporary directory"
                .into(),
        );
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if fs::metadata(&root)?.permissions().mode() & 0o077 != 0 {
            return Err("workflow design session directory must be private to its owner".into());
        }
    }
    let head_path = root.join("head");
    if fs::symlink_metadata(&head_path)?.file_type().is_symlink() {
        return Err("workflow design session head cannot be a link".into());
    }
    let head = fs::read_to_string(head_path)?;
    if head.len() != 64 || !head.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("workflow fragment session head is corrupt".into());
    }
    let snapshot_path = root.join(format!("{head}.json"));
    if fs::symlink_metadata(&snapshot_path)?
        .file_type()
        .is_symlink()
    {
        return Err("workflow design session snapshot cannot be a link".into());
    }
    let text = fs::read_to_string(&snapshot_path)?;
    if digest(&text) != head {
        return Err("workflow fragment session checksum mismatch".into());
    }
    let state: V = serde_json::from_str(&text)?;
    if state["schema"] != SESSION_SCHEMA {
        return Err("unsupported workflow fragment session schema".into());
    }
    Ok((root, state))
}

struct SessionLock(PathBuf);

impl SessionLock {
    fn acquire(root: &str) -> Result<Self> {
        let requested = Path::new(root);
        if fs::symlink_metadata(requested)?.file_type().is_symlink() {
            return Err("workflow design session directory cannot be a link".into());
        }
        let root = requested.canonicalize()?;
        let temp = env::temp_dir().canonicalize()?;
        if root.parent() != Some(temp.as_path())
            || !root
                .file_name()
                .and_then(|x| x.to_str())
                .is_some_and(|name| name.starts_with("loom-fragment-session-rust-"))
        {
            return Err(
                "expected a Rust Loom fragment session under the system temporary directory".into(),
            );
        }
        let path = root.join("head.lock");
        for attempt in 0..2 {
            match fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
            {
                Ok(mut file) => {
                    file.write_all(std::process::id().to_string().as_bytes())?;
                    file.sync_all()?;
                    return Ok(Self(path));
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists && attempt == 0 => {
                    #[cfg(target_os = "linux")]
                    {
                        let owner = fs::read_to_string(&path)
                            .ok()
                            .and_then(|text| text.parse::<u32>().ok());
                        if owner
                            .is_some_and(|pid| !Path::new("/proc").join(pid.to_string()).exists())
                        {
                            let _ = fs::remove_file(&path);
                            continue;
                        }
                    }
                    return Err("workflow design session is locked by another process".into());
                }
                Err(error) => return Err(error.into()),
            }
        }
        Err("could not acquire workflow design session lock".into())
    }
}

impl Drop for SessionLock {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn publish_session(root: &Path, mut state: V) -> Result<()> {
    let text = serde_json::to_string_pretty(&state)? + "\n";
    let key = digest(&text);
    state["schema"] = json!(SESSION_SCHEMA);
    let snapshot = root.join(format!("{key}.json"));
    if snapshot.exists() {
        if fs::read_to_string(&snapshot)? != text {
            return Err("workflow fragment session snapshot collision or corruption".into());
        }
    } else {
        fs::write(&snapshot, &text)?;
    }
    let head = root.join("head");
    let temp = root.join(format!("head.{}.tmp", std::process::id()));
    fs::write(&temp, key)?;
    ask::replace_file(&temp, &head)?;
    Ok(())
}

fn fragment_id(value: &V) -> Result<(String, String, String)> {
    let kind = field(value, "kind")?;
    let owner = field(value, "owner")?;
    let slot = value.get("slot").and_then(V::as_str).unwrap_or("");
    if !matches!(kind, "state" | "transition" | "group" | "gate" | "route") {
        return Err(format!("unsupported fragment kind '{kind}'.").into());
    }
    if owner.contains('|') || slot.contains('|') || (kind == "group") == slot.is_empty() {
        return Err("invalid fragment owner or slot".into());
    }
    Ok((kind.to_owned(), owner.to_owned(), slot.to_owned()))
}

fn graph_ids(workflow: &V) -> BTreeSet<String> {
    Graph::index(workflow).locations.into_keys().collect()
}

fn public_ids(state: &V) -> Result<Vec<V>> {
    state["authorizedFragments"]
        .as_array()
        .ok_or("Missing fragment scope")?
        .iter()
        .map(|id| {
            let mut parts = id.as_str().ok_or("Invalid fragment scope")?.split('|');
            let mut item = json!({"kind":parts.next(),"owner":parts.next()});
            if let Some(slot) = parts.next().filter(|s| !s.is_empty()) {
                item["slot"] = json!(slot);
            }
            encoded_id(&item)?;
            Ok(item)
        })
        .collect()
}

fn encoded_id(value: &V) -> Result<String> {
    let (kind, owner, slot) = fragment_id(value)?;
    Ok(format!("{kind}|{owner}|{slot}"))
}

fn verify_baseline(state: &V, binding: &str) -> Result<()> {
    if state["inputs"]["runtimeBinding"] != binding || state["inputs"]["runtimeVersion"] != VERSION
    {
        return Err("Fragment session requires its original runtime binding and version".into());
    }
    let path = field(&state["inputs"], "baselinePath")?;
    let text = fs::read_to_string(path)?;
    if digest(&text) != field(&state["inputs"], "baselineSha256")? {
        return Err("source workflow changed; start a fresh fragment session".into());
    }
    let baseline: V = serde_json::from_str(&text)?;
    if baseline["instanceId"] != state["inputs"]["instanceId"]
        || baseline["runtimeBinding"] != state["inputs"]["runtimeBinding"]
        || baseline["runtimeVersion"] != state["inputs"]["runtimeVersion"]
    {
        return Err("workflow design session identity differs from its baseline".into());
    }
    if let Some(contract_path) = state["inputs"]["contractPath"].as_str() {
        let contract = fs::read_to_string(contract_path)?;
        if digest(&contract) != field(&state["inputs"], "contractSha256")? {
            return Err("owning context catalog changed; start a fresh fragment session".into());
        }
    }
    Ok(())
}

fn status(root: &Path, state: &V, candidate: Option<&str>) -> V {
    json!({"status":"succeeded","session_dir":root,"generation":state["generation"],
        "fragment_count":state["fragments"].as_object().map_or(0, |m|m.len()),
        "lock_event_count":state["lockEvents"].as_array().map_or(0, |a|a.len()),"candidate_file":candidate})
}

fn candidate_prefix(workflow: &V) -> Result<String> {
    let owner = workflow
        .get("ownerSkillSlug")
        .and_then(V::as_str)
        .unwrap_or_default();
    if owner.is_empty() {
        return Ok(String::new());
    }
    if owner.split('-').any(|part| {
        part.is_empty()
            || !part
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
    }) {
        return Err("ownerSkillSlug must be lowercase kebab-case before fragment compile".into());
    }
    Ok(format!("{owner}--"))
}

fn compile_candidate(module: &str, workflow_path: &Path, audit: Option<&str>) -> Result<V> {
    let mut args = vec![
        module.to_owned(),
        "compile".to_owned(),
        "--workflow-file".to_owned(),
        workflow_path.to_string_lossy().into_owned(),
    ];
    if let Some(directory) = audit {
        args.push("--audit-output".to_owned());
        args.push(directory.to_owned());
    }
    let response = super::execute_command(&args, super::Surface::Cli)?;
    if let Some(path) = response["compile_audit_path"].as_str() {
        eprintln!("Validation artifacts: {path}");
    }
    Ok(response)
}

fn expression_sources(value: &V, location: &str, output: &mut Vec<(String, String)>) {
    match value {
        V::Object(map) => {
            for (key, child) in map {
                let child_location = if location.is_empty() {
                    key.clone()
                } else {
                    format!("{location}/{key}")
                };
                if matches!(
                    key.as_str(),
                    "source" | "guardExpression" | "passExpression"
                ) && let Some(source) = child.as_str()
                {
                    output.push((child_location.clone(), source.to_owned()));
                }
                expression_sources(child, &child_location, output);
            }
        }
        V::Array(items) => {
            for (index, child) in items.iter().enumerate() {
                expression_sources(child, &format!("{location}/{index}"), output);
            }
        }
        _ => (),
    }
}

fn check_expressions(
    workflow: &V,
    manifest_path: &str,
    cache_dir: Option<&str>,
) -> Result<(Vec<String>, usize, usize)> {
    let mut expressions = Vec::new();
    expression_sources(workflow, "", &mut expressions);
    if let Some(directory) = cache_dir {
        fs::create_dir_all(directory)?;
    }
    let manifest_sha = digest(&fs::read_to_string(manifest_path)?);
    let contract_sha = workflow
        .get("contractBinding")
        .map(|binding| {
            let root = binding["assetRootPath"].as_str().unwrap_or_default();
            let path = binding["path"].as_str().unwrap_or_default();
            Path::new(root)
                .join(path)
                .canonicalize()
                .ok()
                .and_then(|path| fs::read_to_string(path).ok())
                .map(|text| digest(&text))
                .unwrap_or_default()
        })
        .unwrap_or_default();
    let mut errors = Vec::new();
    let mut checked = 0usize;
    let mut reused = 0usize;
    for (location, source) in expressions {
        let key = digest(&format!(
            "decision-v2|{manifest_sha}|{}|{}|{}|{location}|{source}",
            workflow["instanceId"], workflow["expressionBinding"], contract_sha
        ));
        let cache = cache_dir.map(|dir| Path::new(dir).join(format!("{key}.json")));
        if cache
            .as_ref()
            .and_then(|file| fs::read(file).ok())
            .and_then(|bytes| serde_json::from_slice::<V>(&bytes).ok())
            .is_some_and(|v| v["key"] == key && v["version"] == VERSION)
        {
            reused += 1;
            continue;
        }
        checked += 1;
        match techne_loom_script_engine::compile_decision_syntax(source.as_bytes()) {
            Ok(_) => {
                if let Some(file) = cache {
                    write_json(&file, &json!({"key":key,"version":VERSION}), false)?;
                }
            }
            Err(error) => errors.push(format!("{location}: {error}")),
        }
    }
    Ok((errors, checked, reused))
}

fn apply_edit(workflow: &mut V, edit: &V) -> Result<()> {
    match field(edit, "kind")? {
        "state-description" => {
            let id = field(edit, "stateId")?;
            let node = workflow["nodes"]
                .get_mut(id)
                .filter(|n| n["$kind"] == "state")
                .ok_or("state edit target not found")?;
            node["description"] = json!(field(edit, "description")?);
        }
        "transition-target" => {
            let id = field(edit, "transitionId")?;
            let target = field(edit, "targetStateId")?;
            if workflow["nodes"][target]["$kind"] != "state" {
                return Err("transition target state not found".into());
            }
            let node = workflow["nodes"]
                .get_mut(id)
                .ok_or("transition edit target not found")?;
            if node["$kind"] != "command" && node["$kind"] != "expr" {
                return Err("transition edit target is not a transition".into());
            }
            node["targetNodeId"] = json!(target);
        }
        "group-links" => {
            let state = field(edit, "stateId")?;
            let group_id = field(edit, "groupId")?;
            let ids = edit["transitionIds"]
                .as_array()
                .ok_or("transitionIds must be an array")?;
            let mut seen = BTreeSet::new();
            for id in ids {
                let id = id.as_str().ok_or("transition id must be a string")?;
                if !seen.insert(id) || workflow["nodes"][id].is_null() {
                    return Err("group transition ids must be unique and declared".into());
                }
            }
            let node = workflow["nodes"]
                .get_mut(state)
                .ok_or("group owner state not found")?;
            let group = node["groups"]
                .as_array_mut()
                .ok_or("state groups must be an array")?
                .iter_mut()
                .find(|g| g["id"] == group_id)
                .ok_or("group not found")?;
            group["transitionIds"] = V::Array(ids.clone());
        }
        "gate-predicate" => {
            let id = field(edit, "gateId")?;
            let source = field(edit, "source")?;
            let reads = techne_loom_script_engine::static_reads(source);
            if let Some(families) = governance::gate_families(workflow).get(id) {
                for family in families {
                    if !reads.iter().any(|(_, path)| {
                        path == family
                            || path
                                .strip_prefix(*family)
                                .is_some_and(|p| p.starts_with('.'))
                    }) {
                        return Err(format!(
                            "Gate {id} does not reference required output family {family}"
                        )
                        .into());
                    }
                }
            }
            let predicate = workflow["validation"]["gates"]
                .get_mut(id)
                .and_then(|g| g.pointer_mut("/passExpression/source"))
                .ok_or("gate predicate not found")?;
            *predicate = json!(source);
        }
        _ => return Err("unsupported fragment edit kind".into()),
    }
    Ok(())
}

fn blueprint(
    options: &BTreeMap<String, Vec<String>>,
    binding: &str,
) -> Result<(V, Vec<String>, usize)> {
    let manifest_path = Path::new(option(options, "--design-file")?).canonicalize()?;
    let path = manifest_path.to_str().ok_or("invalid blueprint path")?;
    let manifest = read(path)?;
    if manifest["schema"] != BLUEPRINT_SCHEMA || field(&manifest, "instanceId").is_err() {
        return Err("versioned fragment blueprint and workflow identity are required".into());
    }
    let root = manifest_path
        .parent()
        .ok_or("blueprint path has no directory")?;
    let mut workflow = json!({"instanceId":manifest["instanceId"],"runtimeBinding":binding,"runtimeVersion":VERSION,
        "status":"drafting","ownerSkillSlug":manifest["ownerSkillSlug"],"templateKind":manifest["templateKind"],
        "workflowKind":manifest["workflowKind"],"taskType":manifest["taskType"],"startNodeId":manifest["startNodeId"],
        "currentNodeId":manifest["startNodeId"],"endNodeId":manifest["endNodeId"],"nodes":{},"context":manifest.get("context").cloned().unwrap_or_else(||json!({})),
        "expressionBinding":manifest.get("expressionBinding").cloned().unwrap_or_else(||json!({})),
        "contractBinding":manifest["contractBinding"],"validation":{"gates":{},"routes":{},"declaredUserOwnedFields":manifest["declaredUserOwnedFields"],"reservedRuntimeOwnedFields":manifest["reservedRuntimeOwnedFields"]}});
    for key in ["ownerSkillSlug", "templateKind", "workflowKind", "taskType"] {
        if workflow[key].is_null() {
            workflow.as_object_mut().unwrap().remove(key);
        }
    }
    workflow["version"] = json!(0);
    for key in ["history", "activeWaitGroups", "fanoutCancellationSignals"] {
        workflow[key] = json!([]);
    }
    for key in ["declaredUserOwnedFields", "reservedRuntimeOwnedFields"] {
        if workflow["validation"][key].is_null() {
            workflow["validation"].as_object_mut().unwrap().remove(key);
        }
    }
    let mut unresolved = Vec::new();
    if manifest["contractBinding"].is_null() {
        unresolved.push("The owning context catalog requires a contractBinding.".to_owned());
    }
    let mut count = 0usize;
    let read_list = |name: &str| -> Result<Vec<String>> {
        let values = manifest[name]
            .as_array()
            .ok_or_else(|| format!("blueprint {name} must be an array"))?;
        values
            .iter()
            .map(|x| {
                x.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| format!("blueprint {name} paths must be strings").into())
            })
            .collect()
    };
    for (list_name, destination) in [("states", "nodes"), ("transitions", "nodes")] {
        for file in read_list(list_name)? {
            if Path::new(&file).is_absolute() {
                return Err("blueprint fragment paths must be relative".into());
            }
            let candidate = root.join(&file).canonicalize()?;
            if !candidate.starts_with(root.canonicalize()?) {
                return Err("blueprint fragment escapes its root".into());
            }
            let item = read(candidate.to_str().ok_or("invalid fragment path")?)?;
            let id = field(&item, "id")?.to_owned();
            let nodes = workflow[destination]
                .as_object_mut()
                .ok_or("assembled workflow nodes must be an object")?;
            if nodes.insert(id.clone(), item).is_some() {
                return Err(format!("duplicate fragment id '{id}'").into());
            }
            count += 1;
        }
    }
    for (list_name, destination) in [("gates", "gates"), ("routes", "routes")] {
        for file in read_list(list_name)? {
            if Path::new(&file).is_absolute() {
                return Err("blueprint fragment paths must be relative".into());
            }
            let path = root.join(file).canonicalize()?;
            if !path.starts_with(root.canonicalize()?) {
                return Err("blueprint fragment escapes its root".into());
            }
            let item = read(path.to_str().ok_or("invalid fragment path")?)?;
            let id = field(&item, "id")?;
            let key = destination.strip_suffix('s').unwrap_or(destination);
            if !item[key].is_object() || workflow["validation"][destination].get(id).is_some() {
                return Err(format!("Invalid or duplicate {key} fragment {id}").into());
            }
            workflow["validation"][destination]
                .as_object_mut()
                .ok_or("validation fragment map must be an object")?
                .insert(id.to_owned(), item[key].clone());
            count += 1;
        }
    }
    for file in read_list("groups")? {
        if Path::new(&file).is_absolute() {
            return Err("blueprint fragment paths must be relative".into());
        }
        let path = root.join(file).canonicalize()?;
        if !path.starts_with(root.canonicalize()?) {
            return Err("blueprint fragment escapes its root".into());
        }
        let item = read(path.to_str().ok_or("invalid fragment path")?)?;
        let state = field(&item, "stateId")?;
        let group = item.get("group").ok_or("group fragment missing group")?;
        let node = workflow["nodes"]
            .get_mut(state)
            .ok_or("group owner state is missing")?;
        if let Some(groups) = node["groups"].as_array_mut() {
            groups.push(group.clone());
        } else {
            node["groups"] = json!([group]);
        }
        count += 1;
    }
    if workflow["nodes"][workflow["startNodeId"].as_str().unwrap_or("")].is_null()
        || workflow["nodes"][workflow["startNodeId"].as_str().unwrap_or("")]["$kind"] != "state"
    {
        unresolved.push("A declared start state is required.".to_owned());
    }
    if let Some(end) = workflow["endNodeId"].as_str()
        && workflow["nodes"][end]["$kind"] != "state"
    {
        unresolved.push(format!("End state '{end}' has not been declared."));
    }
    if let Some(nodes) = workflow["nodes"].as_object() {
        for (id, node) in nodes {
            if let Some(target) = node["targetNodeId"].as_str()
                && workflow["nodes"][target]["$kind"] != "state"
            {
                unresolved.push(format!(
                    "Transition '{id}' requires target state '{target}'."
                ));
            }
            if let Some(groups) = node["groups"].as_array() {
                let mut group_ids = BTreeSet::new();
                for group in groups {
                    let group_id = group["id"].as_str().unwrap_or_default();
                    if group_id.is_empty() || !group_ids.insert(group_id) {
                        unresolved
                            .push(format!("State '{id}' has a missing or duplicate group id."));
                    }
                    if let Some(target) = group["joinTargetStateId"].as_str()
                        && workflow["nodes"][target]["$kind"] != "state"
                    {
                        unresolved.push(format!(
                            "Group '{group_id}' requires owner state '{target}'."
                        ));
                    }
                    if let Some(members) = group["transitionIds"].as_array() {
                        for member in members.iter().filter_map(V::as_str) {
                            if workflow["nodes"][member].is_null()
                                || workflow["nodes"][member]["$kind"] == "state"
                            {
                                unresolved.push(format!(
                                    "Group '{group_id}' requires transition '{member}'."
                                ));
                            }
                        }
                    }
                }
            }
            if node["$kind"] != "state" {
                let params = &node["command"]["parameters"];
                for (key, map) in [
                    ("satisfiesGateIds", "gates"),
                    ("terminalRoutes", "routes"),
                    ("blockedRoutes", "routes"),
                ] {
                    let values = node
                        .get(key)
                        .and_then(V::as_array)
                        .or_else(|| params.get(key).and_then(V::as_array));
                    if let Some(values) = values {
                        for referenced in values.iter().filter_map(V::as_str) {
                            if workflow["validation"][map][referenced].is_null() {
                                unresolved.push(format!("Transition '{id}' requires missing {map} fragment '{referenced}'."));
                            }
                        }
                    }
                }
            }
        }
    }
    if let Some(gates) = workflow["validation"]["gates"].as_object() {
        for (id, gate) in gates {
            if gate["passExpression"]["source"]
                .as_str()
                .is_none_or(str::is_empty)
            {
                unresolved.push(format!("Gate '{id}' requires a pass expression."));
            }
        }
    }
    if let Some(routes) = workflow["validation"]["routes"].as_object() {
        for (id, route) in routes {
            for key in ["requiredTerminalGateIds", "requiredBlockedGateIds"] {
                if let Some(gates) = route[key].as_array() {
                    for gate in gates.iter().filter_map(V::as_str) {
                        if workflow["validation"]["gates"][gate].is_null() {
                            unresolved
                                .push(format!("Route '{id}' requires missing gate '{gate}'."));
                        }
                    }
                }
            }
        }
    }
    Ok((workflow, unresolved, count))
}

pub(super) fn dispatch(module: &str, args: &[String]) -> Result<ExitCode> {
    if !matches!(module, "agent" | "skill") {
        return Err("fragment-design route must be agent or skill".into());
    }
    let Some((action, tail)) = args.split_first() else {
        return Err("fragment-design requires an action".into());
    };
    if action == "--help" || action == "-h" {
        println!("fragment-design start|status|edit|compose|check|build|prompt");
        return Ok(ExitCode::SUCCESS);
    }
    let parsed = options(tail, &[])?;
    let binding = if module == "agent" {
        "rust-ao"
    } else {
        "rust-so"
    };
    let response = match action.as_str() {
        "start" => {
            allow(&parsed, &["--workflow-file", "--scope-file"])?;
            let workflow_path = option(&parsed, "--workflow-file")?;
            let scope = read(option(&parsed, "--scope-file")?)?;
            let text = fs::read_to_string(workflow_path)?;
            let baseline = strict::parse(&text)?;
            if workflow::validate(&baseline, binding).is_err() {
                return Err("baseline workflow failed Rust validation".into());
            }
            let ids = graph_ids(&baseline);
            let scope_items = scope
                .as_array()
                .ok_or("scope-file must contain a fragment ID array")?;
            let mut authorized = BTreeSet::new();
            for value in scope_items {
                let encoded = encoded_id(value)?;
                if !ids.contains(&encoded) || !authorized.insert(encoded) {
                    return Err("scope contains an unknown or duplicate fragment".into());
                }
            }
            let folder = env::temp_dir().join(format!(
                "loom-fragment-session-rust-{}-{}",
                std::process::id(),
                now_ms()?
            ));
            fs::create_dir(&folder)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&folder, fs::Permissions::from_mode(0o700))?;
            }
            let mut revisions = serde_json::Map::new();
            let mut events = Vec::new();
            for id in ids {
                revisions.insert(
                    id.clone(),
                    json!({"contentRevision":0,"lastValidatedGeneration":0,"frozen":true}),
                );
                events.push(json!({"fragment":id,"action":"freeze","contentRevision":0,"generation":0,"recordedAtUtc":ask::utc_text(now_ms()?/1000),"reason":"Owning baseline validation passed."}));
            }
            let (contract_path, contract_sha) = if baseline.get("contractBinding").is_some() {
                let path = workflow::contract_path(&baseline)?;
                (json!(path), json!(digest(&fs::read_to_string(&path)?)))
            } else {
                return Err("fragment design requires an owning contractBinding".into());
            };
            let state = json!({"schema":SESSION_SCHEMA,"generation":0,"owningValidationCount":1,"workflowJson":text,"inputs":{"baselinePath":fs::canonicalize(workflow_path)?,"baselineSha256":digest(&text),"instanceId":baseline["instanceId"],"runtimeVersion":VERSION,"runtimeBinding":binding,"contractPath":contract_path,"contractSha256":contract_sha},"authorizedFragments":authorized,"fragments":revisions,"lockEvents":events});
            publish_session(&folder, state.clone())?;
            status(&folder, &state, None)
        }
        "status" => {
            allow(&parsed, &["--session-dir"])?;
            let session = option(&parsed, "--session-dir")?;
            let _lock = SessionLock::acquire(session)?;
            let (root, state) = read_session(session)?;
            verify_baseline(&state, binding)?;
            status(&root, &state, None)
        }
        "edit" => {
            allow(&parsed, &["--session-dir", "--edit-file"])?;
            let session = option(&parsed, "--session-dir")?;
            let _lock = SessionLock::acquire(session)?;
            let (root, mut state) = read_session(session)?;
            verify_baseline(&state, binding)?;
            let patch = read(option(&parsed, "--edit-file")?)?;
            let generation = patch["expectedGeneration"]
                .as_u64()
                .ok_or("expectedGeneration must be an unsigned integer")?;
            if generation != state["generation"].as_u64().unwrap_or(u64::MAX) {
                return Err("workflow design session changed; reload its generation".into());
            }
            if field(&patch, "reason")?.trim().is_empty() {
                return Err("fragment edit reason must be non-empty".into());
            }
            let edit = &patch["edit"];
            let id = match field(edit, "kind")? {
                "state-description" => format!("state|{}|", field(edit, "stateId")?),
                "transition-target" => format!("transition|{}|", field(edit, "transitionId")?),
                "group-links" => format!(
                    "group|{}|{}",
                    field(edit, "stateId")?,
                    field(edit, "groupId")?
                ),
                "gate-predicate" => format!("gate|{}|", field(edit, "gateId")?),
                _ => return Err("unsupported fragment edit kind".into()),
            };
            if !state["authorizedFragments"]
                .as_array()
                .is_some_and(|a| a.iter().any(|x| x.as_str() == Some(id.as_str())))
            {
                return Err("fragment is outside the authorized edit scope".into());
            }
            let mut workflow: V = serde_json::from_str(field(&state, "workflowJson")?)?;
            let previous = workflow.clone();
            apply_edit(&mut workflow, edit)?;
            if workflow == previous {
                println!("{}", status(&root, &state, None));
                return Ok(ExitCode::SUCCESS);
            }
            let description = edit["kind"] == "state-description";
            let freeze_reason = if description {
                "Reused pinned owning validation for a description-only change."
            } else {
                workflow::validate(&workflow, binding)?;
                state["owningValidationCount"] = json!(
                    state["owningValidationCount"]
                        .as_u64()
                        .unwrap_or(1)
                        .checked_add(1)
                        .ok_or("validation counter overflow")?
                );
                "Owning candidate validation passed."
            };
            let revalidated = if description {
                BTreeSet::from([id.clone()])
            } else {
                Graph::index(&previous).impact(
                    &Graph::index(&workflow),
                    BTreeSet::from([id.clone()]),
                    edit["kind"] == "gate-predicate",
                )
            };
            let new_generation = generation
                .checked_add(1)
                .ok_or("workflow design generation overflow")?;
            state["generation"] = json!(new_generation);
            state["workflowJson"] = json!(serde_json::to_string_pretty(&workflow)?);
            let revisions = state["fragments"]
                .as_object_mut()
                .ok_or("invalid fragment revisions")?;
            for changed in revalidated {
                if let Some(r) = revisions.get_mut(&changed) {
                    r["lastValidatedGeneration"] = json!(new_generation);
                }
            }
            let revision = revisions
                .get_mut(&id)
                .ok_or("fragment revision is missing")?;
            let content_revision = revision["contentRevision"]
                .as_u64()
                .unwrap_or_default()
                .checked_add(1)
                .ok_or("fragment revision overflow")?;
            revision["contentRevision"] = json!(content_revision);
            revision["lastValidatedGeneration"] = json!(new_generation);
            let recorded = ask::utc_text(now_ms()? / 1000);
            state["lockEvents"].as_array_mut().ok_or("invalid lock history")?.extend([json!({"fragment":id,"action":"unfreeze","contentRevision":content_revision-1,"generation":new_generation,"recordedAtUtc":recorded,"reason":patch["reason"]}),json!({"fragment":id,"action":"freeze","contentRevision":content_revision,"generation":new_generation,"recordedAtUtc":recorded,"reason":freeze_reason})]);
            publish_session(&root, state.clone())?;
            status(&root, &state, None)
        }
        "compose" => {
            allow(&parsed, &["--session-dir", "--audit-output"])?;
            let session = option(&parsed, "--session-dir")?;
            let _lock = SessionLock::acquire(session)?;
            let (root, state) = read_session(session)?;
            verify_baseline(&state, binding)?;
            let workflow: V = serde_json::from_str(field(&state, "workflowJson")?)?;
            workflow::validate(&workflow, binding)?;
            let generation = state["generation"].as_u64().unwrap_or_default();
            let stamp = now_ms()?;
            let prefix = candidate_prefix(&workflow)?;
            let path = root.join(format!("{prefix}candidate-{generation}-{stamp}.json"));
            let staging = root.join(format!(
                "{prefix}candidate-{generation}-{stamp}.staging.json"
            ));
            write_json(&staging, &workflow, true)?;
            let audit = parsed
                .get("--audit-output")
                .and_then(|x| x.first())
                .map(String::as_str);
            let compiled = compile_candidate(module, &staging, audit)?;
            let _ = fs::remove_file(&path);
            fs::rename(&staging, &path)?;
            let mut out = status(&root, &state, path.to_str());
            out["compile_audit_path"] = compiled
                .get("compile_audit_path")
                .cloned()
                .unwrap_or(V::Null);
            out
        }
        "check" | "build" => {
            allow(
                &parsed,
                if action == "build" {
                    &["--design-file", "--audit-output"]
                } else {
                    &["--design-file", "--cache-dir"]
                },
            )?;
            let (mut workflow, unresolved, count) = blueprint(&parsed, binding)?;
            let cache = if action == "check" {
                Some(
                    parsed
                        .get("--cache-dir")
                        .and_then(|v| v.first())
                        .map(PathBuf::from)
                        .unwrap_or_else(|| {
                            env::temp_dir().join(format!(
                                "loom-fragment-cache-{}-{}",
                                std::process::id(),
                                now_ms().unwrap_or_default()
                            ))
                        }),
                )
            } else {
                None
            };
            let (errors, checked, reused) = if action == "check" {
                check_expressions(
                    &workflow,
                    option(&parsed, "--design-file")?,
                    cache.as_deref().and_then(Path::to_str),
                )?
            } else {
                (Vec::new(), 0, 0)
            };
            let ready = unresolved.is_empty() && errors.is_empty();
            if action == "build" && !ready {
                return Err("fragment blueprint is incomplete or invalid; run check".into());
            }
            if action == "build" {
                workflow["status"] = json!("readyToStart");
                let scratch = env::temp_dir().join(format!(
                    "loom-fragment-build-{}-{}",
                    std::process::id(),
                    now_ms()?
                ));
                fs::create_dir(&scratch)?;
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    fs::set_permissions(&scratch, fs::Permissions::from_mode(0o700))?;
                }
                let prefix = candidate_prefix(&workflow)?;
                let staging = scratch.join(format!("{prefix}candidate.staging.json"));
                write_json(&staging, &workflow, true)?;
                let audit = parsed
                    .get("--audit-output")
                    .and_then(|x| x.first())
                    .map(String::as_str);
                let compiled = compile_candidate(module, &staging, audit)?;
                let candidate = scratch.join(format!("{prefix}candidate.json"));
                fs::rename(&staging, &candidate)?;
                json!({"status":"succeeded","candidate_file":candidate,"compile_audit_path":compiled.get("compile_audit_path"),"fragment_count":count})
            } else {
                json!({"status":if !errors.is_empty(){"invalid"}else if ready{"ready_for_compile"}else{"incomplete"},"error_count":errors.len(),"fragment_count":count,"unresolved":unresolved,"errors":errors,"checked_expression_count":checked,"reused_expression_count":reused,"cache_dir":cache})
            }
        }
        "prompt" => {
            allow(&parsed, &["--objective-file", "--session-dir"])?;
            let objective = option(&parsed, "--objective-file")?;
            if !Path::new(objective).is_file() {
                return Err("objective file does not exist".into());
            };
            let session = parsed.get("--session-dir").and_then(|x| x.first());
            let handoff = if let Some(session) = session {
                let _lock = SessionLock::acquire(session)?;
                let (root, state) = read_session(session)?;
                verify_baseline(&state, binding)?;
                let workflow: V = serde_json::from_str(field(&state, "workflowJson")?)?;
                let authorized = public_ids(&state)?;
                let handoff_text = serde_json::to_string_pretty(
                    &json!({"schema":"loom.fragment-design-handoff.v1","generation":state["generation"],"workflow":workflow,"authorizedFragments":authorized}),
                )?;
                let path = root.join(format!("handoff-{}.json", digest(&handoff_text)));
                if !path.exists() {
                    fs::write(&path, &handoff_text)?;
                }
                Some(
                    json!({"generation":state["generation"],"baseline_file":state["inputs"]["baselinePath"],"handoff_file":path,"authorized_fragments":authorized}),
                )
            } else {
                None
            };
            json!({"schema":"loom.fragment-design-prompt.v1","mode":if session.is_some(){"edit"}else{"new"},"runtime_binding":binding,"runtime_version":VERSION,"objective_file":objective,"session_dir":session,"baseline_file":handoff.as_ref().map(|x|&x["baseline_file"]),"handoff_file":handoff.as_ref().map(|x|&x["handoff_file"]),"expected_generation":handoff.as_ref().map(|x|&x["generation"]),"authorized_fragments":handoff.as_ref().map(|x|&x["authorized_fragments"]),"instructions":["Use the objective and authoritative business evidence; preserve goals, outputs, and human approvals.","Map requested changes to owning fragments and keep out-of-scope fragments frozen.","Run fragment-design check after each design stage and build only with gates and evidence contracts in place."]})
        }
        _ => return Err(format!("unknown fragment-design action '{action}'").into()),
    };
    println!("{}", serde_json::to_string(&response)?);
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fragment_scope_uses_typed_owner_slot_identity() {
        let value = json!({"kind":"group","owner":"state.review","slot":"reviewers"});
        assert_eq!(encoded_id(&value).unwrap(), "group|state.review|reviewers");
        assert!(encoded_id(&json!({"kind":"other","owner":"x"})).is_err());
    }

    #[test]
    fn options_reject_duplicates_and_unknown_options() {
        let args = vec![
            "--session-dir".to_owned(),
            "/tmp/s".to_owned(),
            "--session-dir".to_owned(),
            "/tmp/t".to_owned(),
        ];
        assert!(options(&args, &[]).is_err());
        let parsed = options(&args[..2], &[]).unwrap();
        assert!(allow(&parsed, &["--edit-file"]).is_err());
    }

    #[test]
    fn graph_includes_states_transitions_and_nested_groups() {
        let workflow = json!({"nodes":{"s":{"$kind":"state","groups":[{"id":"g"}]},"t":{"$kind":"command"}},"validation":{"gates":{"gate":{}},"routes":{"route":{}}}});
        let ids = graph_ids(&workflow);
        for id in [
            "state|s|",
            "transition|t|",
            "group|s|g",
            "gate|gate|",
            "route|route|",
        ] {
            assert!(ids.contains(id));
        }
    }

    #[test]
    fn session_snapshot_and_lock_use_real_files() {
        let root = env::temp_dir().join(format!(
            "loom-fragment-session-rust-test-{}-{}",
            std::process::id(),
            now_ms().unwrap()
        ));
        fs::create_dir(&root).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        }
        let state = json!({"schema":SESSION_SCHEMA,"generation":0,"workflowJson":"{}","inputs":{},"authorizedFragments":[],"fragments":{},"lockEvents":[]});
        publish_session(&root, state).unwrap();
        let root_text = root.to_string_lossy().into_owned();
        let (_canonical, loaded) = read_session(&root_text).unwrap();
        assert_eq!(loaded["generation"], 0);
        let lock = SessionLock::acquire(&root_text).unwrap();
        assert!(SessionLock::acquire(&root_text).is_err());
        drop(lock);
        assert!(SessionLock::acquire(&root_text).is_ok());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn expression_cache_reuses_valid_compilation_from_real_files() {
        let root = env::temp_dir().join(format!(
            "loom-fragment-cache-test-{}-{}",
            std::process::id(),
            now_ms().unwrap()
        ));
        fs::create_dir(&root).unwrap();
        let manifest = root.join("blueprint.json");
        let cache = root.join("cache");
        fs::write(&manifest, "{}\n").unwrap();
        let workflow = json!({"instanceId":"w","expressionBinding":{"language":"lua","languageVersion":"5.4"},"nodes":{"n":{"guardExpression":{"source":"return (true) == true"}}}});
        let first =
            check_expressions(&workflow, manifest.to_str().unwrap(), cache.to_str()).unwrap();
        let second =
            check_expressions(&workflow, manifest.to_str().unwrap(), cache.to_str()).unwrap();
        assert!(first.0.is_empty());
        assert_eq!((first.1, first.2), (1, 0));
        assert_eq!((second.1, second.2), (0, 1));
        let _ = fs::remove_dir_all(root);
    }
}
