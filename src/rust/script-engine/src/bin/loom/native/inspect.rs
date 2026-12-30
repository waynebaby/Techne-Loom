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
    // Contract reads reject an oversized fragment. Workflow inspection can truncate it.
    fn check_contract(&self, value: &V, path: &str, depth: usize) -> Result<()> {
        let exceeded =
            |name: &str, limit| format!("Contract fragment '{path}' exceeds max {name} {limit}.");
        if depth > self.depth {
            return Err(exceeded("depth", self.depth).into());
        }
        match value {
            V::Array(items) if items.len() > self.items => {
                return Err(exceeded("array items", self.items).into());
            }
            V::Object(map) if map.len() > self.props => {
                return Err(exceeded("object properties", self.props).into());
            }
            V::Array(items) => {
                for item in items {
                    self.check_contract(item, path, depth + 1)?;
                }
            }
            V::Object(map) => {
                for item in map.values() {
                    self.check_contract(item, path, depth + 1)?;
                }
            }
            _ => {}
        }
        Ok(())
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
pub(in super::super) fn pointer<'a>(mut v: &'a V, path: &str) -> Result<&'a V> {
    if path.is_empty() {
        return Ok(v);
    }
    let segments = path
        .strip_prefix('/')
        .ok_or("JSON pointer must be empty or start with '/'")?;
    for raw in segments.split('/') {
        if raw.split('~').skip(1).any(|s| !s.starts_with(['0', '1'])) {
            return Err("invalid JSON pointer escape".into());
        }
        let key = raw.replace("~1", "/").replace("~0", "~");
        v = match v {
            V::Object(map) => map.get(&key).ok_or("JSON pointer does not resolve")?,
            V::Array(items) => {
                if key.starts_with(['+', '-']) || (key.starts_with('0') && key.len() > 1) {
                    return Err("invalid array index".into());
                }
                key.parse::<usize>()
                    .ok()
                    .and_then(|i| items.get(i))
                    .ok_or("invalid array index")?
            }
            _ => return Err("JSON pointer cannot descend through scalar".into()),
        };
    }
    Ok(v)
}

// Run and resume hold this sidecar across atomic workflow replacements.
// Inspectors never create a sidecar in a read-only template directory.
fn read_lock(path: &Path) -> Result<Option<fs::File>> {
    let mut name = path.as_os_str().to_owned();
    name.push(".lock");
    match fs::File::open(name) {
        Ok(file) => {
            file.lock_shared()?;
            Ok(Some(file))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}
pub(super) fn workflow_file(path: &Path) -> Result<V> {
    let _guard = read_lock(path)?;
    Ok(
        json!({"status":"succeeded","workflow_json_file":path,"workflow_json_bytes":fs::metadata(path)?.len()}),
    )
}
// serde_json::Value sorts object keys. Read just the context names from
// the same byte snapshot to honor the author's order before limiting them.
fn context_keys(bytes: &[u8], limit: usize) -> Result<Vec<String>> {
    use serde_core::de::{DeserializeSeed, Deserializer, IgnoredAny, MapAccess, Visitor};
    struct Keys {
        root: bool,
        limit: usize,
    }
    impl<'de> DeserializeSeed<'de> for Keys {
        type Value = Vec<String>;
        fn deserialize<D: Deserializer<'de>>(
            self,
            d: D,
        ) -> std::result::Result<Self::Value, D::Error> {
            d.deserialize_map(self)
        }
    }
    impl<'de> Visitor<'de> for Keys {
        type Value = Vec<String>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a workflow object")
        }
        fn visit_map<A: MapAccess<'de>>(
            self,
            mut map: A,
        ) -> std::result::Result<Self::Value, A::Error> {
            let mut keys = Vec::new();
            while let Some(k) = map.next_key::<String>()? {
                if self.root && k == "context" {
                    keys = map.next_value_seed(Keys {
                        root: false,
                        limit: self.limit,
                    })?;
                    continue;
                }
                if !self.root && keys.len() < self.limit {
                    keys.push(k);
                }
                map.next_value::<IgnoredAny>()?;
            }
            Ok(keys)
        }
    }
    Ok(Keys { root: true, limit }.deserialize(&mut serde_json::Deserializer::from_slice(bytes))?)
}
fn summary(w: &V, limit: usize, keys: Vec<String>) -> V {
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
    let path = fs::canonicalize(o.get("--workflow-file")?)?;
    let _guard = read_lock(&path)?;
    let bytes = fs::read(path)?;
    let w: V = serde_json::from_slice(&bytes)?;
    if !w.is_object() {
        return Err("workflow must be an object".into());
    }
    let keys = if w["context"].is_object() {
        context_keys(&bytes, l.items)?
    } else {
        vec![]
    };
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
        json!({"summary":summary(&w,l.items,keys),"jsonPointer":path,"fragment":fragment,"returnedBytes":size,"truncated":reason.is_some(),"truncationReason":reason,"operation_id":o.opt("--operation-id")}),
    )
}
// Use the original UTF-8 slice, including whitespace and escapes, just as the
// managed provider does. The parsed pointer has already passed syntax checks.
fn raw_fragment_bytes(bytes: &[u8], path: &str) -> Result<usize> {
    use serde_json::value::RawValue;
    use std::collections::BTreeMap;
    let mut raw: &RawValue = serde_json::from_slice(bytes)?;
    for token in path.split('/').skip(1) {
        let key = token.replace("~1", "/").replace("~0", "~");
        raw = if raw.get().starts_with('[') {
            serde_json::from_str::<Vec<&RawValue>>(raw.get())?
                .get(key.parse::<usize>()?)
                .copied()
        } else {
            serde_json::from_str::<BTreeMap<String, &RawValue>>(raw.get())?.remove(&key)
        }
        .ok_or("JSON pointer does not resolve")?;
    }
    Ok(raw.get().len())
}

pub(super) fn contract(o: &Options) -> Result<V> {
    let l = Limits::new(o)?;
    let path = match (o.opt("--workflow-file"), o.opt("--contract-file")) {
        (None, Some(p)) => fs::canonicalize(p)?,
        (Some(p), None) => {
            let _guard = read_lock(Path::new(p))?;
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
        size = raw_fragment_bytes(&bytes, p)?;
        if size > l.bytes {
            return Err(format!("Contract fragment '{p}' exceeds max bytes {}.", l.bytes).into());
        }
        l.check_contract(value, p, 0)?;
        fragments[p] = value.clone();
    }
    Ok(
        json!({"contractPath":path,"contractSha256":ask::sha256(&bytes),"readAtUtc":ask::utc_text(ask::now_seconds()),"cacheHit":false,"fragments":fragments,"returnedBytes":size,
       "limits":{"maxBytes":l.bytes,"maxArrayItems":l.items,"maxDepth":l.depth,"maxObjectProperties":l.props}}),
    )
}
