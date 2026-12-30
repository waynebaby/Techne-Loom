use super::*;
use techne_loom_script_engine::{compile_decision, static_reads};

pub(super) fn resolve(mut workflow: V) -> Result<V> {
    if workflow.get("contractBinding").is_some() {
        let path = super::super::workflow::contract_path(&workflow)?;
        let doc: V = serde_json::from_reader(fs::File::open(&path)?)?;
        super::super::workflow::load_context_catalog(&doc, &path)?;
        workflow["context_fields"] = doc["context_fields"].clone();
    }
    Ok(workflow)
}

fn covered_by(path: &str, prefix: &str) -> bool {
    prefix == path
        || path
            .strip_prefix(prefix)
            .is_some_and(|tail| tail.starts_with('.'))
}
pub(super) fn overlap(a: &str, b: &str) -> bool {
    covered_by(a, b) || covered_by(b, a)
}

pub(super) fn fields(w: &V) -> impl Iterator<Item = &V> {
    w["context_fields"]["fields"]
        .as_array()
        .into_iter()
        .flatten()
}

// A map's valueType declares direct child keys, not arbitrary descendants.
fn field(w: &V, path: &str) -> Option<V> {
    if let Some(f) = fields(w).find(|f| f["path"] == path) {
        return Some(f.clone());
    }
    let (parent, key) = path.rsplit_once('.')?;
    let map = fields(w).find(|f| f["path"] == parent)?;
    if key.is_empty()
        || (map["type"] != "object" && map["kind"] != "object")
        || !map["valueType"].is_string()
    {
        return None;
    }
    Some(json!({"path":path,"type":map["valueType"],"owner":map["owner"],"nullable":false}))
}
fn port(id: &str, direction: &str, path: &str, f: &V) -> V {
    let kind = f["kind"]
        .as_str()
        .or(f["type"].as_str())
        .unwrap_or("unknown");
    let mut descriptor = json!({"phaseId":id,"direction":direction,"path":path,"type":kind,"nullable":f["nullable"].as_bool().unwrap_or(false),"owner":f["owner"].as_str().unwrap_or("caller")});
    for k in ["valueType", "itemType"] {
        if !f[k].is_null() {
            descriptor[k] = f[k].clone()
        }
    }
    descriptor
}

pub(super) fn ports(ps: &BTreeMap<String, V>, w: &V, d: &mut Vec<V>) -> Vec<V> {
    let mut ports = Vec::new();
    let mut exports = Vec::<(String, String)>::new();
    let mut prefix_errors = BTreeSet::new();
    if w.get("context_fields").is_some()
        && let Err(e) = ContextCatalog::from_json(&w["context_fields"]["fields"].to_string())
    {
        d.push(diag("LOOM.PHASE.CATALOG_INVALID", e.to_string(), None));
    }
    for (key, direction) in [("exports", "export"), ("imports", "import")] {
        for (id, p) in ps {
            for path in arr(p, key).unwrap_or_default() {
                let Some(f) = field(w, &path) else {
                    d.push(diag(
                        "LOOM.PHASE.PORT_UNKNOWN",
                        format!("Unknown context path {path}"),
                        Some(id),
                    ));
                    continue;
                };
                let descriptor = port(id, direction, &path, &f);
                let owner = descriptor["owner"].as_str().unwrap_or_default();
                if owner == "caller"
                    && !path.starts_with("p00_input.")
                    && prefix_errors.insert((id, path.clone()))
                {
                    d.push(diag(
                        "LOOM.PHASE.CALLER_INPUT_PREFIX",
                        format!("Caller path {path} requires p00_input. prefix"),
                        Some(id),
                    ));
                }
                let mut producer = false;
                for (other, source) in &exports {
                    if !overlap(&path, source) {
                        continue;
                    }
                    producer = true;
                    if id == other {
                        continue;
                    }
                    if key == "exports" {
                        let code = if source == &path {
                            "LOOM.PHASE.MULTIPLE_PRODUCERS"
                        } else {
                            "LOOM.PHASE.PARENT_CHILD_PRODUCER_CONFLICT"
                        };
                        d.push(diag(
                            code,
                            format!("{path} overlaps {source} exported by {other}"),
                            Some(id),
                        ));
                    } else if !arr(p, "dependencies").unwrap_or_default().contains(other) {
                        d.push(diag(
                            "LOOM.PHASE.IMPORT_DEPENDENCY_MISSING",
                            format!("Import {path} requires a direct dependency on {other}"),
                            Some(id),
                        ));
                    }
                }
                if key == "exports" {
                    exports.push((id.clone(), path))
                } else if !producer && owner == "agent" {
                    d.push(diag(
                        "LOOM.PHASE.FIELD_PRODUCER_MISSING",
                        format!("Agent field {path} needs a producing phase"),
                        Some(id),
                    ));
                }
                ports.push(descriptor);
            }
        }
    }
    ports
}

fn each(v: &V) -> impl Iterator<Item = &str> {
    v.as_str()
        .into_iter()
        .chain(v.as_array().into_iter().flatten().filter_map(V::as_str))
}

#[derive(Default)]
pub(super) struct Usage {
    pub(super) reads: BTreeSet<String>,
    pub(super) writes: BTreeSet<String>,
    expressions: Vec<(String, String)>,
}
pub(super) fn usage(node: &V) -> Usage {
    let mut u = Usage::default();
    walk(node, &mut u.expressions, "");
    for (_, source) in &u.expressions {
        u.reads
            .extend(static_reads(source).into_iter().map(|(_, path)| path));
    }
    u.reads
        .extend(each(&node["plan"]["inputPaths"]).map(str::to_owned));
    u.writes.extend(
        each(&node["outputPath"])
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned),
    );
    let params = &node["command"]["parameters"];
    let mut payload = each(&params["resumeOutputKey"]).collect::<BTreeSet<_>>();
    for k in ["updates", "outputBindings"] {
        for (path, v) in params[k].as_object().into_iter().flatten() {
            u.writes.insert(path.clone());
            if let Some(s) = v.as_str() {
                if let Some(x) = s.strip_prefix("$context:") {
                    u.reads.insert(x.to_owned());
                }
                if let Some(x) = s.strip_prefix("$payload:") {
                    payload.insert(x);
                }
            }
        }
    }
    u.reads.extend(
        each(&params["requiredInputs"])
            .filter(|s| !payload.contains(s))
            .map(str::to_owned),
    );
    u
}

pub(super) fn check_usage(w: &V, p: &V, nodes: &Map<String, V>, d: &mut Vec<V>) -> Vec<V> {
    let id = p["id"].as_str();
    let inputs = arr(p, "imports").unwrap_or_default();
    let outputs = arr(p, "exports").unwrap_or_default();
    let mut requests = Vec::new();
    let mut catalog_fields = fields(w).cloned().collect::<Vec<_>>();
    let mut catalog_paths: BTreeSet<String> = catalog_fields
        .iter()
        .filter_map(|f| f["path"].as_str().map(str::to_owned))
        .collect();
    let mut checks = Vec::new();
    let mut seen = BTreeSet::new();
    let mut inspect = |node: Option<&str>, x: &V| {
        let u = usage(x);
        for (writing, paths) in [(false, u.reads), (true, u.writes)] {
            for path in paths {
                let kind = if let Some(spec) = field(w, &path) {
                    if catalog_paths.insert(path.clone()) {
                        catalog_fields.push(spec);
                    }
                    if outputs.iter().any(|k| covered_by(&path, k))
                        || (!writing && inputs.iter().any(|k| covered_by(&path, k)))
                    {
                        continue;
                    }
                    if writing { "addExport" } else { "addImport" }
                } else {
                    "addContextField"
                };
                if seen.insert((kind, node.map(str::to_owned), path.clone())) {
                    requests.push(json!({"kind":kind,"reason":format!("Frozen phase interface requires {kind} for {path}."),"nodeId":node,"contextPath":path}));
                }
            }
        }
        checks.extend(u.expressions);
    };
    for (name, x) in nodes {
        inspect(Some(name), x)
    }
    for gate in each(&p["gateIds"]) {
        if let Some(g) = w["validation"]["gates"].get(gate) {
            inspect(None, g)
        } else {
            d.push(diag(
                "LOOM.PHASE.GATE_MISSING",
                format!("Missing gate {gate}"),
                id,
            ));
        }
    }
    if let Ok(cat) = ContextCatalog::from_json(&json!(catalog_fields).to_string()) {
        for (loc, src) in checks {
            let unresolved = static_reads(&src)
                .iter()
                .any(|(_, path)| !cat.declares(path));
            if let Err(e) = compile_decision_syntax(src.as_bytes()) {
                d.push(diag(
                    "LOOM.PHASE.EXPRESSION_INVALID",
                    format!("{loc}: {e}"),
                    id,
                ));
            } else if !unresolved && let Err(e) = compile_decision(src.as_bytes(), &cat) {
                d.push(diag(
                    "LOOM.EXPR.CONTEXT.FIELD_TYPE_MISMATCH",
                    format!("{loc}: {e}"),
                    id,
                ));
            }
        }
    }
    requests
}

pub(super) fn routes(s: &V) -> impl Iterator<Item = &V> {
    ["routes", "backedges"]
        .into_iter()
        .flat_map(move |key| s[key].as_array().into_iter().flatten())
}

pub(super) fn check_nodes(s: &V, p: &V, nodes: &Map<String, V>, d: &mut Vec<V>) {
    let id = p["id"].as_str();
    let transition = |n: &str| {
        nodes.get(n).is_some_and(|v| {
            matches!(
                v["$kind"].as_str(),
                Some("command" | "expr" | "expression" | "toBeRefined")
            )
        })
    };
    for entry in each(&p["entries"]) {
        if nodes.get(entry).is_none_or(|v| v["$kind"] != "state") {
            d.push(diag(
                "LOOM.PHASE.ENTRY_MISSING",
                format!("Entry {entry} is not a state"),
                id,
            ));
        }
    }
    for exit in each(&p["exits"]) {
        if !transition(exit) {
            d.push(diag(
                "LOOM.PHASE.EXIT_MISSING",
                format!("Exit {exit} is not a transition"),
                id,
            ));
        }
    }
    let mut terminals = BTreeSet::new();
    for (name, node) in nodes {
        if name.starts_with("__loom_phase_harness.") {
            d.push(diag(
                "LOOM.PHASE.SYNTHETIC_NODE",
                format!("Reserved harness node {name}"),
                id,
            ));
        }
        if node["$kind"] == "state" {
            for group in node["groups"].as_array().into_iter().flatten() {
                for tr in each(&group["transitionIds"]) {
                    if !transition(tr) {
                        d.push(diag(
                            "LOOM.PHASE.TRANSITION_MISSING",
                            format!("{name} references missing transition {tr}"),
                            id,
                        ));
                    }
                }
            }
            continue;
        }
        if !transition(name) {
            d.push(diag(
                "LOOM.PHASE.NODE_KIND_INVALID",
                format!("Invalid node kind for {name}"),
                id,
            ));
        }
        let declared = &node["terminalRoutes"];
        terminals.extend(
            each(if each(declared).next().is_some() {
                declared
            } else {
                &node["command"]["parameters"]["terminalRoutes"]
            })
            .filter(|r| !r.trim().is_empty()),
        );
        if let Some(target) = node["targetNodeId"].as_str() {
            let required =
                routes(s).find(|r| r["fromPhaseId"] == p["id"] && r["fromExitId"] == *name);
            if required.is_some_and(|r| r["toEntryId"] != target) {
                d.push(diag(
                    "LOOM.PHASE.ROUTE_TARGET_CONFLICT",
                    format!("Target {target} conflicts with a frozen route"),
                    id,
                ));
            }
            if required.is_none() && nodes.get(target).is_none_or(|v| v["$kind"] != "state") {
                d.push(diag(
                    "LOOM.PHASE.ROUTE_UNDECLARED",
                    format!("{name} targets undeclared state {target}"),
                    id,
                ));
            }
        }
    }
    if terminals != each(&p["terminalRoutes"]).collect() {
        d.push(diag(
            "LOOM.PHASE.TERMINAL_ROUTES_MISMATCH",
            "Terminal routes differ from the frozen phase",
            id,
        ));
    }
}
