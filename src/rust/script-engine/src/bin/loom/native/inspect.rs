use super::*;

struct Limits {
    bytes: usize,
    items: usize,
    props: usize,
    depth: usize,
}
impl Limits {
    fn new(o: &Options) -> Result<Self> {
        let l = Self {
            bytes: o.number("--max-bytes", 262144)?,
            items: o.number("--max-array-items", 32)?,
            props: o.number("--max-object-properties", 32)?,
            depth: o.number("--max-depth", 6)?,
        };
        if l.bytes < 128 {
            return Err("--max-bytes must be at least 128".into());
        }
        Ok(l)
    }
    fn project(&self, v: &V, d: usize, reason: &mut Option<&'static str>) -> V {
        if d >= self.depth && (v.is_array() || v.is_object()) {
            reason.get_or_insert("max_depth");
            return json!({"$truncated":true,"reason":"max_depth"});
        }
        match v {
            V::Array(a) => {
                let values = a
                    .iter()
                    .take(self.items)
                    .map(|x| self.project(x, d + 1, reason))
                    .collect();
                if a.len() > self.items {
                    reason.get_or_insert("max_array_items");
                }
                V::Array(values)
            }
            V::Object(m) => {
                let values = m
                    .iter()
                    .take(self.props)
                    .map(|(k, x)| (k.clone(), self.project(x, d + 1, reason)))
                    .collect();
                if m.len() > self.props {
                    reason.get_or_insert("max_properties");
                }
                V::Object(values)
            }
            _ => v.clone(),
        }
    }
}
fn pointer<'a>(v: &'a V, path: &str) -> Result<&'a V> {
    if path.split('~').skip(1).any(|s| !s.starts_with(['0', '1'])) {
        return Err("invalid JSON pointer escape".into());
    }
    v.pointer(path)
        .ok_or_else(|| "JSON pointer does not resolve".into())
}
fn summary(w: &V, limit: usize) -> V {
    let nodes = &w["nodes"];
    let current = w.get("currentNodeId").unwrap_or(&w["current_node_id"]);
    let mut transitions = Vec::new();
    for group in nodes[current.as_str().unwrap_or_default()]["groups"]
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
            let node = &nodes[id];
            if node.is_object() && transitions.len() < limit {
                transitions.push(json!({"id":id,"name":node["name"],"stepKind":node["stepKind"],"targetNodeId":node["targetNodeId"]}));
            }
        }
    }
    let context = w["context"].as_object();
    let keys = context
        .into_iter()
        .flat_map(|m| m.keys())
        .take(limit)
        .collect::<Vec<_>>();
    let len = |k: &str| w[k].as_array().map_or(0, Vec::len);
    let mut out = json!({"instanceId":w.get("instanceId").unwrap_or(&w["instance_id"]).as_str().unwrap_or_default(),
      "startNodeId":w.get("startNodeId").unwrap_or(&w["start_node_id"]),"currentNodeId":current,"endNodeId":w.get("endNodeId").unwrap_or(&w["end_node_id"]),
      "version":w.get("version").unwrap_or(&w["audit_step_sequence"]).as_i64().unwrap_or_default(),
      "nodeCount":nodes.as_object().map_or(0,|m|m.len()),"transitionCount":nodes.as_object().into_iter().flat_map(|m|m.values()).filter(|n|n["$kind"]!="state").count(),
      "historyCount":len("history"),"activeWaitGroupCount":len("activeWaitGroups"),"lastActivityUtc":w.get("lastActivityUtc").unwrap_or(&w["last_activity_utc"]),
      "contextKeys":keys,"contextKeysTruncated":context.is_some_and(|m|m.len()>limit),"currentTransitions":transitions});
    for k in [
        "templateKind",
        "taskType",
        "workflowKind",
        "caseId",
        "runId",
        "status",
        "ownerSkillSlug",
    ] {
        out[k] = w[k].clone();
    }
    out
}
pub(super) fn workflow(o: &Options) -> Result<V> {
    let l = Limits::new(o)?;
    let w = read(o.get("--workflow-file")?)?;
    if !w.is_object() {
        return Err("workflow must be an object".into());
    }
    let path = o.opt("--json-pointer");
    let mut reason = None;
    let mut fragment = V::Null;
    let mut size = 0;
    if let Some(p) = path {
        fragment = l.project(pointer(&w, p)?, 0, &mut reason);
        size = serde_json::to_vec(&fragment)?.len();
        if size > l.bytes {
            size = 0;
            fragment = V::Null;
            reason = Some("max_bytes");
        }
    }
    Ok(
        json!({"summary":summary(&w,l.items),"jsonPointer":path,"fragment":fragment,"returnedBytes":size,"truncated":reason.is_some(),"truncationReason":reason,"operation_id":o.opt("--operation-id")}),
    )
}
pub(super) fn contract(o: &Options) -> Result<V> {
    let l = Limits::new(o)?;
    let path = match (o.opt("--workflow-file"), o.opt("--contract-file")) {
        (None, Some(p)) => fs::canonicalize(p)?,
        (Some(p), None) => {
            let w = read(p)?;
            super::super::workflow::contract_path(&w)?
        }
        _ => return Err("expected exactly one of --workflow-file or --contract-file".into()),
    };
    let bytes = fs::read(&path)?;
    let doc: V = serde_json::from_slice(&bytes)?;
    field(&doc, "name")?;
    if ["inputs", "outputs", "default_assumptions"]
        .iter()
        .any(|k| !doc[*k].is_object())
    {
        return Err("contract requires inputs, outputs and default_assumptions objects".into());
    }
    let p = o.opt("--json-pointer").unwrap_or_default();
    let mut fragments = json!({});
    let mut size = 0;
    if !p.trim().is_empty() {
        let value = pointer(&doc, p)?;
        let mut reason = None;
        fragments[p] = l.project(value, 0, &mut reason);
        size = serde_json::to_vec(value)?.len();
        if size > l.bytes || reason.is_some() {
            return Err("contract fragment exceeds limits".into());
        }
    }
    Ok(
        json!({"contractPath":path,"contractSha256":ask::sha256(&bytes),"readAtUtc":ask::utc_text(ask::now_seconds()),"cacheHit":false,"fragments":fragments,"returnedBytes":size,
       "limits":{"maxBytes":l.bytes,"maxArrayItems":l.items,"maxDepth":l.depth,"maxObjectProperties":l.props}}),
    )
}
