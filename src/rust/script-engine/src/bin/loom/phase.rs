use super::{Result, V};
use serde_json::{Map, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
};
use techne_loom_script_engine::{ContextCatalog, compile_decision_syntax};
#[derive(Debug, Clone)]
pub struct PhaseResponse {
    pub json: V,
    pub exit_code: u8,
}
pub fn handles(c: &str) -> bool {
    matches!(c, "skeleton-check" | "phase-compile" | "merge" | "impact")
}
fn read(p: &str) -> Result<V> {
    Ok(serde_json::from_slice(&fs::read(p)?)?)
}
fn save(p: &str, v: &V) -> Result<()> {
    use std::io::Write;
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(p)?;
    serde_json::to_writer_pretty(&mut f, v)?;
    f.write_all(b"\n")?;
    f.sync_all()?;
    Ok(())
}
fn opts(a: &[String]) -> Result<BTreeMap<String, Vec<String>>> {
    let mut m = BTreeMap::new();
    let mut i = 0;
    while i < a.len() {
        let k = a[i].strip_prefix("--").ok_or("expected option")?.to_owned();
        i += 1;
        let v = a.get(i).ok_or("missing value")?.clone();
        i += 1;
        if v.starts_with("--") {
            return Err(format!("missing --{k} value").into());
        }
        m.entry(k).or_insert_with(Vec::new).push(v)
    }
    Ok(m)
}
fn one<'a>(m: &'a BTreeMap<String, Vec<String>>, k: &str) -> Result<&'a str> {
    let v = m.get(k).ok_or_else(|| format!("missing --{k}"))?;
    if v.len() != 1 {
        return Err(format!("--{k} must appear once").into());
    }
    Ok(&v[0])
}
fn many(m: &BTreeMap<String, Vec<String>>, k: &str) -> Vec<String> {
    m.get(k).cloned().unwrap_or_default()
}
fn st<'a>(v: &'a V, k: &str) -> Result<&'a str> {
    v.get(k)
        .and_then(V::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("missing {k}").into())
}
fn arr(v: &V, k: &str) -> Result<Vec<String>> {
    v[k].as_array()
        .ok_or_else(|| format!("{k} must be array"))?
        .iter()
        .map(|x| {
            x.as_str()
                .map(str::to_owned)
                .ok_or_else(|| format!("{k} item must be string").into())
        })
        .collect()
}
fn diag(c: &str, m: impl Into<String>, p: Option<&str>) -> V {
    let mut d = json!({"severity":"error","code":c,"message":m.into()});
    if let Some(p) = p {
        d["phaseId"] = json!(p)
    }
    d
}
fn phases(s: &V) -> Result<BTreeMap<String, V>> {
    let mut m = BTreeMap::new();
    for p in s["phases"].as_array().ok_or("phases must be array")? {
        let id = st(p, "id")?.to_owned();
        if m.insert(id.clone(), p.clone()).is_some() {
            return Err(format!("duplicate phase '{id}'").into());
        }
    }
    if m.is_empty() {
        return Err("phases cannot be empty".into());
    }
    Ok(m)
}
fn edge(e: &V) -> Result<(String, String, String, String)> {
    Ok((
        st(e, "fromPhaseId")?.into(),
        st(e, "fromExitId")?.into(),
        st(e, "toPhaseId")?.into(),
        st(e, "toEntryId")?.into(),
    ))
}
fn ports(s: &V, w: &V) -> Vec<V> {
    let mut out = Vec::new();
    let Some(fields) = w.pointer("/context_fields/fields").and_then(V::as_array) else {
        return out;
    };
    let Ok(ps) = phases(s) else { return out };
    for (id, p) in ps {
        for (direction, key) in [("input", "imports"), ("output", "exports")] {
            for path in arr(&p, key).unwrap_or_default() {
                let field = fields.iter().find(|f| f["path"] == path);
                if let Some(f) = field {
                    let kind = f["kind"]
                        .as_str()
                        .or(f["type"].as_str())
                        .unwrap_or("unknown");
                    let mut descriptor = json!({"phaseId":id,"direction":direction,"path":path,"type":kind,"nullable":f["nullable"].as_bool().unwrap_or(false),"owner":f["owner"].as_str().unwrap_or("caller")});
                    if !f["itemType"].is_null() {
                        descriptor["itemType"] = f["itemType"].clone()
                    }
                    if !f["valueType"].is_null() {
                        descriptor["valueType"] = f["valueType"].clone()
                    }
                    out.push(descriptor)
                }
            }
        }
    }
    out
}
fn check(s: &V, w: &V) -> Vec<V> {
    let mut d = Vec::new();
    if s["schemaVersion"] != "loom.workflow-skeleton.v1" {
        d.push(diag(
            "LOOM.PHASE.SCHEMA_INVALID",
            "Unsupported skeleton schema.",
            None,
        ))
    }
    let wid = w["instanceId"].as_str().or(w["workflowId"].as_str());
    if st(s, "workflowId").ok() != wid {
        d.push(diag(
            "LOOM.PHASE.WORKFLOW_MISMATCH",
            "Skeleton workflowId differs from workflow.",
            None,
        ))
    }
    let ps = match phases(s) {
        Ok(x) => x,
        Err(e) => {
            d.push(diag("LOOM.PHASE.SKELETON_INVALID", e.to_string(), None));
            return d;
        }
    };
    let cat = w
        .pointer("/context_fields/fields")
        .and_then(|x| ContextCatalog::from_json(&x.to_string()).ok());
    let mut prefixes = BTreeSet::new();
    for (id, p) in &ps {
        let mode = p["mode"].as_str().unwrap_or("");
        let prefix = p["prefix"].as_str().unwrap_or("");
        if mode != "legacy" && mode != "phaseSliced" {
            d.push(diag(
                "LOOM.PHASE.MODE_INVALID",
                format!("Invalid mode for {id}"),
                Some(id),
            ))
        }
        if mode == "phaseSliced" && prefix != format!("{id}.") {
            d.push(diag(
                "LOOM.PHASE.PREFIX_INVALID",
                format!("Prefix for {id} must be '{id}.'"),
                Some(id),
            ))
        }
        if !prefix.is_empty() && !prefixes.insert(prefix.to_owned()) {
            d.push(diag(
                "LOOM.PHASE.PREFIX_DUPLICATE",
                format!("Duplicate phase prefix {prefix}"),
                Some(id),
            ))
        }
        for k in [
            "entries",
            "exits",
            "imports",
            "exports",
            "dependencies",
            "gateIds",
            "terminalRoutes",
        ] {
            match arr(p, k) {
                Err(e) => d.push(diag("LOOM.PHASE.SKELETON_INVALID", e.to_string(), Some(id))),
                Ok(xs) => {
                    if matches!(k, "entries" | "exits") && xs.is_empty() {
                        d.push(diag(
                            "LOOM.PHASE.PORTS_EMPTY",
                            format!("{id} needs {k}"),
                            Some(id),
                        ))
                    }
                    if matches!(k, "entries" | "exits")
                        && mode == "phaseSliced"
                        && xs.iter().any(|x| !x.starts_with(prefix))
                    {
                        d.push(diag(
                            "LOOM.PHASE.PORT_PREFIX",
                            format!("{id} {k} do not use phase prefix"),
                            Some(id),
                        ))
                    }
                    if k == "dependencies" {
                        for x in &xs {
                            if x == id || !ps.contains_key(x) {
                                d.push(diag(
                                    "LOOM.PHASE.DEPENDENCY_INVALID",
                                    format!("{id} has invalid dependency {x}"),
                                    Some(id),
                                ))
                            }
                        }
                    }
                    if k == "imports" || k == "exports" {
                        for x in xs {
                            if cat.as_ref().is_some_and(|c| !c.declares(&x)) {
                                d.push(diag(
                                    "LOOM.PHASE.PORT_UNKNOWN",
                                    format!("Unknown context path {x}"),
                                    Some(id),
                                ))
                            }
                        }
                    }
                }
            }
        }
    }
    for k in ["routes", "backedges"] {
        let Some(es) = s[k].as_array() else {
            d.push(diag(
                "LOOM.PHASE.SKELETON_INVALID",
                format!("{k} must be array"),
                None,
            ));
            continue;
        };
        let mut seen = BTreeSet::new();
        let mut froms = BTreeSet::new();
        for e in es {
            match edge(e) {
                Err(e) => d.push(diag("LOOM.PHASE.EDGE_INVALID", e.to_string(), None)),
                Ok((a, x, b, y)) => {
                    if !seen.insert((a.clone(), x.clone(), b.clone(), y.clone())) {
                        d.push(diag(
                            "LOOM.PHASE.EDGE_DUPLICATE",
                            "Duplicate edge",
                            Some(&a),
                        ))
                    }
                    if a == b || !ps.contains_key(&a) || !ps.contains_key(&b) {
                        d.push(diag(
                            "LOOM.PHASE.EDGE_PHASE_UNKNOWN",
                            "Edge uses unknown or identical phases",
                            Some(&a),
                        ));
                        continue;
                    }
                    if !arr(&ps[&a], "exits").unwrap_or_default().contains(&x)
                        || !arr(&ps[&b], "entries").unwrap_or_default().contains(&y)
                    {
                        d.push(diag(
                            "LOOM.PHASE.EDGE_PORT_UNKNOWN",
                            "Edge uses undeclared port",
                            Some(&a),
                        ))
                    }
                    if !froms.insert((a.clone(), x.clone())) {
                        d.push(diag(
                            "LOOM.PHASE.EXIT_MULTIPLE_TARGETS",
                            "Exit has multiple targets",
                            Some(&a),
                        ))
                    }
                }
            }
        }
    }
    d
}
fn walk(v: &V, o: &mut Vec<(String, String)>, path: &str) {
    match v {
        V::Object(m) => {
            for (k, x) in m {
                let p = if path.is_empty() {
                    k.clone()
                } else {
                    format!("{path}.{k}")
                };
                if matches!(k.as_str(), "source" | "guardExpression" | "passExpression")
                    && let Some(s) = x.as_str()
                {
                    o.push((p.clone(), s.into()))
                }
                walk(x, o, &p)
            }
        }
        V::Array(a) => {
            for (i, x) in a.iter().enumerate() {
                walk(x, o, &format!("{path}[{i}]"))
            }
        }
        _ => (),
    }
}
fn result(w: &V, s: &V, f: &V, id: &str) -> V {
    let wid = w["instanceId"]
        .as_str()
        .or(w["workflowId"].as_str())
        .unwrap_or("");
    let mut d = check(s, w);
    let ps = phases(s).unwrap_or_default();
    let Some(p) = ps.get(id) else {
        d.push(diag("LOOM.PHASE.UNKNOWN", "Unknown phase", Some(id)));
        return result_doc(wid, id, "failed", d, None);
    };
    if f["schemaVersion"] != "loom.workflow-phase-fragment.v1"
        || f["skeletonSchemaVersion"] != "loom.workflow-skeleton.v1"
        || f["workflowId"] != s["workflowId"]
        || f["phaseId"] != id
    {
        d.push(diag(
            "LOOM.PHASE.FRAGMENT_IDENTITY",
            "Fragment identity mismatch",
            Some(id),
        ))
    }
    let Some(nodes) = f["nodes"].as_object() else {
        d.push(diag(
            "LOOM.PHASE.FRAGMENT_INVALID",
            "Fragment nodes must be object",
            Some(id),
        ));
        return result_doc(wid, id, "failed", d, None);
    };
    if nodes.is_empty() {
        d.push(diag(
            "LOOM.PHASE.FRAGMENT_EMPTY",
            "Fragment nodes empty",
            Some(id),
        ))
    }
    let pre = p["prefix"].as_str().unwrap_or("");
    for (n, x) in nodes {
        if x["id"] != *n {
            d.push(diag(
                "LOOM.PHASE.NODE_ID_MISMATCH",
                format!("Node key {n} differs from node id"),
                Some(id),
            ))
        }
        if p["mode"] == "phaseSliced" && !n.starts_with(pre) {
            d.push(diag(
                "LOOM.PHASE.NODE_PREFIX",
                format!("Node {n} lacks phase prefix"),
                Some(id),
            ))
        }
    }
    let mut src = Vec::new();
    walk(&f["nodes"], &mut src, "nodes");
    for (loc, x) in src {
        if let Err(e) = compile_decision_syntax(x.as_bytes()) {
            d.push(diag(
                "LOOM.PHASE.EXPRESSION_INVALID",
                format!("{loc}: {e}"),
                Some(id),
            ))
        }
    }
    let bad = d.iter().any(|x| x["severity"] == "error");
    result_doc(
        wid,
        id,
        if bad { "failed" } else { "passed" },
        d,
        if bad { None } else { Some(f.clone()) },
    )
}
fn result_doc(w: &str, id: &str, status: &str, d: Vec<V>, f: Option<V>) -> V {
    json!({"schemaVersion":"loom.workflow-phase-result.v1","workflowId":w,"skeletonSchemaVersion":"loom.workflow-skeleton.v1","phaseId":id,"status":status,"staticOnly":true,"syntheticBoundaryIds":[format!("__loom_phase_harness.{id}.input"),format!("__loom_phase_harness.{id}.output")],"diagnostics":d,"interfaceChangeRequests":[],"fragment":f})
}
fn load_results(paths: Vec<String>) -> Result<BTreeMap<String, V>> {
    let mut m = BTreeMap::new();
    for p in paths {
        let r = read(&p)?;
        if r["schemaVersion"] != "loom.workflow-phase-result.v1"
            || r["staticOnly"] != true
            || r["status"] != "passed"
            || r["fragment"].is_null()
        {
            return Err(format!("invalid or non-passing phase result '{p}'").into());
        }
        let id = st(&r, "phaseId")?.to_owned();
        if m.insert(id.clone(), r).is_some() {
            return Err(format!("duplicate phase result '{id}'").into());
        }
    }
    Ok(m)
}
pub fn dispatch(module: &str, command: &str, args: &[String]) -> Result<PhaseResponse> {
    if !matches!(module, "agent" | "skill") || !handles(command) {
        return Err("unsupported phase route".into());
    }
    let m = opts(args)?;
    let (json, exit_code) = match command {
        "skeleton-check" => {
            let w = read(one(&m, "workflow-file")?)?;
            let s = read(one(&m, "skeleton-file")?)?;
            let d = check(&s, &w);
            let ok = !d.iter().any(|x| x["severity"] == "error");
            (
                json!({"diagnostics":d,"ports":ports(&s,&w),"isValid":ok}),
                if ok { 0 } else { 1 },
            )
        }
        "phase-compile" => {
            let w = read(one(&m, "workflow-file")?)?;
            let s = read(one(&m, "skeleton-file")?)?;
            let f = read(one(&m, "fragment-file")?)?;
            let id = one(&m, "phase-id")?;
            let out = one(&m, "output-file")?;
            let r = result(&w, &s, &f, id);
            save(out, &r)?;
            (
                json!({"status":r["status"],"phase_id":id,"static_only":true,"result_file":out}),
                if r["status"] == "passed" { 0 } else { 1 },
            )
        }
        "merge" => {
            let wf = one(&m, "workflow-file")?;
            let s = read(one(&m, "skeleton-file")?)?;
            let out = one(&m, "output-file")?;
            let files = many(&m, "result-file");
            if files.is_empty() {
                return Err("merge requires results".into());
            }
            let mut w = read(wf)?;
            let ps = phases(&s)?;
            let mut rs = BTreeMap::new();
            for path in files {
                let r = read(&path)?;
                let id = st(&r, "phaseId")?.to_owned();
                if r["schemaVersion"] != "loom.workflow-phase-result.v1"
                    || r["staticOnly"] != true
                    || r["status"] != "passed"
                    || r["fragment"].is_null()
                    || result(&w, &s, &r["fragment"], &id)["status"] != "passed"
                {
                    return Err(format!("result {id} not passing").into());
                }
                if rs.insert(id.clone(), r).is_some() {
                    return Err(format!("duplicate result {id}").into());
                }
            }
            if rs.len() != ps.len() || ps.keys().any(|x| !rs.contains_key(x)) {
                return Err("one result required for every phase".into());
            }
            let mut ns = Map::new();
            for id in ps.keys() {
                let r = &rs[id];
                if r["workflowId"] != s["workflowId"]
                    || r["skeletonSchemaVersion"] != "loom.workflow-skeleton.v1"
                {
                    return Err(format!("result identity mismatch {id}").into());
                }
                for (n, x) in r["fragment"]["nodes"].as_object().ok_or("missing nodes")? {
                    if ns.insert(n.clone(), x.clone()).is_some() {
                        return Err(format!("duplicate node {n}").into());
                    }
                }
            }
            *w["nodes"]
                .as_object_mut()
                .ok_or("workflow nodes not object")? = ns;
            if check(&s, &w).iter().any(|x| x["severity"] == "error") {
                return Err("merged workflow fails skeleton check".into());
            }
            w["currentNodeId"] = w["startNodeId"].clone();
            super::workflow::validate(
                &w,
                if module == "agent" {
                    "rust-ao"
                } else {
                    "rust-so"
                },
            )?;
            save(out, &w)?;
            (
                json!({"status":"succeeded","compile_status":"passed","workflow_file":out}),
                0,
            )
        }
        "impact" => {
            let pw = read(one(&m, "previous-workflow-file")?)?;
            let ps = read(one(&m, "previous-skeleton-file")?)?;
            let cw = read(one(&m, "candidate-workflow-file")?)?;
            let cs = read(one(&m, "candidate-skeleton-file")?)?;
            let out = one(&m, "output-file")?;
            let a = phases(&ps)?;
            let b = phases(&cs)?;
            let pr = load_results(many(&m, "previous-result-file"))?;
            let cr = load_results(many(&m, "candidate-result-file"))?;
            let mut hit = BTreeSet::new();
            let mut reasons = Vec::new();
            let allbad = ps["workflowId"] != cs["workflowId"]
                || !check(&ps, &pw).is_empty()
                || !check(&cs, &cw).is_empty();
            if allbad {
                hit.extend(b.keys().cloned());
                reasons.push(json!({"code":"LOOM.PHASE.IMPACT.FULL_REVALIDATION","message":"Identity or skeleton validity changed."}))
            }
            for id in many(&m, "changed-phase-id") {
                if b.contains_key(&id) {
                    hit.insert(id.clone());
                    reasons.push(json!({"code":"LOOM.PHASE.IMPACT.AUTHORED_PHASE_CHANGED","message":format!("Phase {id} changed."),"phaseId":id}))
                } else if !a.contains_key(&id) {
                    hit.extend(b.keys().cloned());
                    reasons.push(json!({"code":"LOOM.PHASE.IMPACT.CHANGED_PHASE_UNKNOWN","message":format!("Unknown changed phase {id}.")}))
                }
            }
            for (id, p) in &b {
                if a.get(id) != Some(p) {
                    hit.insert(id.clone());
                } else {
                    let Some(r) = pr.get(id) else {
                        hit.insert(id.clone());
                        reasons.push(json!({"code":"LOOM.PHASE.IMPACT.PRIOR_RESULT_MISSING","message":format!("No reusable prior result for phase {id}."),"phaseId":id}));
                        continue;
                    };
                    if r["workflowId"] != ps["workflowId"]
                        || r["phaseId"] != id.as_str()
                        || result(&pw, &ps, &r["fragment"], id)["status"] != "passed"
                        || result(&cw, &cs, &r["fragment"], id)["status"] != "passed"
                    {
                        hit.insert(id.clone());
                        reasons.push(json!({"code":"LOOM.PHASE.IMPACT.RESULT_INCOMPATIBLE","message":format!("Prior result for phase {id} is incompatible with candidate."),"phaseId":id}));
                    }
                    if let Some(candidate) = cr.get(id)
                        && (candidate["workflowId"] != cs["workflowId"]
                            || result(&cw, &cs, &candidate["fragment"], id)["status"] != "passed")
                    {
                        hit.insert(id.clone());
                        reasons.push(json!({"code":"LOOM.PHASE.IMPACT.CANDIDATE_RESULT_INVALID","message":format!("Candidate result for phase {id} is invalid."),"phaseId":id}));
                    }
                }
            }
            let mut again = true;
            while again {
                again = false;
                for (id, p) in &b {
                    if !hit.contains(id)
                        && arr(p, "dependencies")
                            .unwrap_or_default()
                            .iter()
                            .any(|x| hit.contains(x))
                    {
                        hit.insert(id.clone());
                        again = true
                    }
                }
            }
            let full = allbad || hit.len() == b.len();
            let re: Vec<_> = hit.iter().cloned().collect();
            let reuse: Vec<_> = b
                .keys()
                .filter(|x| !hit.contains(*x) && a.contains_key(*x))
                .cloned()
                .collect();
            let removed: Vec<_> = a.keys().filter(|x| !b.contains_key(*x)).cloned().collect();
            let doc = json!({"schemaVersion":"loom.workflow-impact.v1","workflowId":cs["workflowId"],"status":if full{"fullRevalidation"}else{"targeted"},"fullWorkflowCompileRequired":true,"fullRevalidationRequired":full,"revalidatePhaseIds":re,"reusablePhaseIds":reuse,"removedPhaseIds":removed,"reasons":reasons});
            save(out, &doc)?;
            (
                json!({"status":"succeeded","full_revalidation_required":full,"revalidate_phase_ids":doc["revalidatePhaseIds"],"reusable_phase_ids":doc["reusablePhaseIds"],"analysis_file":out}),
                0,
            )
        }
        _ => unreachable!(),
    };
    Ok(PhaseResponse { json, exit_code })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn routes() {
        assert!(handles("merge"));
        assert!(!handles("fragment-design"))
    }
    #[test]
    fn invalid_lua_fails() {
        let w = json!({"instanceId":"w","context_fields":{"fields":[]}});
        let s = json!({"schemaVersion":"loom.workflow-skeleton.v1","workflowId":"w","phases":[{"id":"p","prefix":"p.","mode":"phaseSliced","entries":["p.a"],"exits":["p.b"],"imports":[],"exports":[],"dependencies":[],"gateIds":[],"terminalRoutes":[]}],"routes":[],"backedges":[]});
        let f = json!({"schemaVersion":"loom.workflow-phase-fragment.v1","skeletonSchemaVersion":"loom.workflow-skeleton.v1","workflowId":"w","phaseId":"p","nodes":{"p.a":{"id":"p.a","source":"return ("}}});
        assert_eq!(result(&w, &s, &f, "p")["status"], "failed")
    }
    #[test]
    fn impact_reuses_only_a_compatible_prior_result() {
        let dir = std::env::temp_dir().join(format!("loom-phase-impact-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let workflow = json!({"instanceId":"wf","context_fields":{"fields":[]}});
        let skeleton = json!({"schemaVersion":"loom.workflow-skeleton.v1","workflowId":"wf","phases":[{"id":"p","prefix":"p.","mode":"phaseSliced","entries":["p.in"],"exits":["p.out"],"imports":[],"exports":[],"dependencies":[],"gateIds":[],"terminalRoutes":[]}],"routes":[],"backedges":[]});
        let fragment = json!({"schemaVersion":"loom.workflow-phase-fragment.v1","skeletonSchemaVersion":"loom.workflow-skeleton.v1","workflowId":"wf","phaseId":"p","nodes":{"p.in":{"id":"p.in","source":"return (true) == true"}}});
        let prior = result_doc("wf", "p", "passed", vec![], Some(fragment));
        let paths = [
            ("pw.json", &workflow),
            ("ps.json", &skeleton),
            ("cw.json", &workflow),
            ("cs.json", &skeleton),
            ("pr.json", &prior),
        ];
        for (name, value) in paths {
            fs::write(dir.join(name), serde_json::to_vec(value).unwrap()).unwrap();
        }
        let args = [
            "--previous-workflow-file",
            "pw.json",
            "--previous-skeleton-file",
            "ps.json",
            "--candidate-workflow-file",
            "cw.json",
            "--candidate-skeleton-file",
            "cs.json",
            "--previous-result-file",
            "pr.json",
            "--output-file",
            "analysis.json",
        ];
        let args: Vec<String> = args
            .chunks_exact(2)
            .flat_map(|pair| {
                [
                    pair[0].to_owned(),
                    dir.join(pair[1]).to_string_lossy().to_string(),
                ]
            })
            .collect();
        let response = dispatch("skill", "impact", &args).unwrap();
        assert_eq!(response.exit_code, 0);
        assert_eq!(response.json["full_revalidation_required"], false);
        let analysis: V =
            serde_json::from_slice(&fs::read(dir.join("analysis.json")).unwrap()).unwrap();
        assert_eq!(analysis["reusablePhaseIds"], json!(["p"]));
        let _ = fs::remove_dir_all(dir);
    }
}
