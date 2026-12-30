//! Read referenced contract fragments into the dispatch context only after
//! all pointers, sizes, and the identity of the owning directory are checked.
use super::*;
use std::{cell::RefCell, path::PathBuf, rc::Rc};

pub(super) fn owner_path(w: &V) -> Result<PathBuf> {
    let binding = &w["contractBinding"];
    let configured = binding["assetRootPath"]
        .as_str()
        .filter(|s| !s.trim().is_empty());
    let input = binding["assetRootInput"]
        .as_str()
        .and_then(|key| lookup(&w["context"], key))
        .and_then(V::as_str)
        .filter(|s| !s.trim().is_empty());
    if let (Some(root), Some(other)) = (configured, input)
        && root != other
        && fs::canonicalize(root)
            .ok()
            .zip(fs::canonicalize(other).ok())
            .is_none_or(|(a, b)| a != b)
    {
        return Err("contractBinding.assetRootPath and assetRootInput resolve to different owning skill roots".into());
    }
    let root = Path::new(
        configured
            .or(input)
            .ok_or("missing owning skill root for contractBinding")?,
    )
    .canonicalize()?;
    let path = match binding.get("path") {
        Some(_) => field(binding, "path")?,
        None => "assets/so-workflow/contract.json",
    };
    let path = root.join(path).canonicalize()?;
    if !path.starts_with(&root) {
        return Err("contract path escapes the declared asset root".into());
    }
    Ok(path)
}

pub(super) fn validate_refs(w: &V) -> Result<()> {
    for node in w["nodes"].as_object().ok_or("missing nodes")?.values() {
        for pointer in list(node, "contractRefs")? {
            let p = pointer
                .as_str()
                .ok_or("contractRefs requires string pointers")?;
            if !p.starts_with('/')
                || p.split('~')
                    .skip(1)
                    .any(|part| !part.starts_with(['0', '1']))
            {
                return Err(format!(
                    "SO1000: invalid JSON Pointer escape or path '{p}' in contractRefs"
                )
                .into());
            }
            if !w["contractBinding"].is_object() {
                return Err("missing contractBinding for contractRefs".into());
            }
        }
    }
    Ok(())
}

pub(super) fn bounded(v: &V, items: usize, props: usize, depth: usize) -> Result<()> {
    if depth > 6 {
        return Err("contract fragment exceeds max depth".into());
    }
    if let Some(arr) = v.as_array() {
        if arr.len() > items {
            return Err(format!("contract fragment exceeds max array items {items}").into());
        }
        for entry in arr {
            bounded(entry, items, props, depth + 1)?;
        }
    }
    if let Some(obj) = v.as_object() {
        if obj.len() > props {
            return Err(format!("contract fragment exceeds max object properties {props}").into());
        }
        for entry in obj.values() {
            bounded(entry, items, props, depth + 1)?;
        }
    }
    Ok(())
}

struct Snapshot {
    path: PathBuf,
    sha: String,
    root: V,
}
// A single previous snapshot per reader thread. Recheck bytes on every read.
thread_local! {static LAST:RefCell<Option<Rc<Snapshot>>>=const{RefCell::new(None)};}
fn read(path: PathBuf) -> Result<(Rc<Snapshot>, bool)> {
    let bytes = fs::read(&path)?;
    let sha = ask::sha256(&bytes);
    if let Some(hit) = LAST.with(|s| {
        s.borrow()
            .as_ref()
            .filter(|v| v.path == path && v.sha == sha)
            .cloned()
    }) {
        return Ok((hit, true));
    }
    let root: V = serde_json::from_slice(&bytes)?;
    field(&root, "name")?;
    for key in ["inputs", "outputs", "default_assumptions"] {
        if !root[key].is_object() {
            return Err(format!("contract requires object '{key}'").into());
        }
    }
    let doc = Rc::new(Snapshot { path, sha, root });
    LAST.with(|s| *s.borrow_mut() = Some(doc.clone()));
    Ok((doc, false))
}
fn fragments(path: PathBuf, refs: &[&str], max_bytes: usize) -> Result<(V, V)> {
    let (doc, hit) = read(path)?;
    let mut pieces = json!({});
    let mut size = 0;
    for p in refs {
        let value = super::super::native::inspect::pointer(&doc.root, p)?;
        let bytes = serde_json::to_vec(value)?.len();
        if bytes > max_bytes {
            return Err(format!("contract fragment '{p}' exceeds max bytes {max_bytes}").into());
        }
        bounded(value, 32, 32, 0)?;
        size += bytes;
        pieces[*p] = value.clone();
    }
    Ok((
        json!({"fragments":pieces}),
        json!({"path":doc.path,"sha256":doc.sha,"read_at_utc":ask::utc_text(ask::now_seconds()),"cache_hit":hit,"returned_bytes":size,"refs":refs}),
    ))
}

pub(super) fn inject(w: &mut V, selected: &str) -> Result<()> {
    let ao = w["runtimeBinding"] == "rust-ao";
    let state = &w["nodes"][field(w, "currentNodeId")?];
    let mut refs = vec![];
    let mut seen = HashSet::new();
    for group in list(state, "groups")? {
        for id in list(group, "transitionIds")? {
            let id = id.as_str().ok_or("invalid transition id")?;
            if !ao && id != selected {
                continue;
            }
            for p in list(&w["nodes"][id], "contractRefs")? {
                let path = p.as_str().ok_or("invalid contractRefs")?;
                if seen.insert(path) {
                    refs.push(path);
                }
            }
        }
    }
    let key = if ao {
        "ao_runtime.contract_read"
    } else {
        "loom_runtime.contract_read"
    };
    if refs.is_empty() {
        if let Some(context) = w["context"].as_object_mut() {
            context.remove("contract_context");
            context.remove(key);
        }
        return Ok(());
    }
    let (context, metadata) = fragments(contract_path(w)?, &refs, 256 * 1024)?;
    w["context"]["contract_context"] = context;
    w["context"][key] = metadata;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    struct Owner(PathBuf);
    impl Owner {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "loom-contract-owner-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&dir).unwrap();
            let s = Self(dir.canonicalize().unwrap());
            s.write("one");
            s
        }
        fn path(&self) -> PathBuf {
            self.0.join("assets/so-workflow/contract.json")
        }
        fn write(&self, value: &str) {
            let mut doc = json!({"name":"demo","inputs":{},"outputs":{},"default_assumptions":{},
       "context_fields":{"schemaVersion":"loom.context-fields.v1","fields":[{"path":"result.status","type":"string","nullable":false,"owner":"runtime","description":"Status"}]},
       "rules":{"first":true,"second":true,"value":value,"request":{"required":true}},"list":[1,2],"small":{"value":"ok"},"ignored":"x".repeat(10_000)});
            doc["rules"]["/~"] = json!(true);
            fs::create_dir_all(self.path().parent().unwrap()).unwrap();
            fs::write(self.path(), doc.to_string()).unwrap();
        }
        fn wf(&self) -> V {
            json!({"currentNodeId":"start","runtimeBinding":"rust-so","contractBinding":{"assetRootPath":self.0},"context":{},
    "nodes":{"start":{"groups":[{"transitionIds":["one","two"]}]},"one":{"contractRefs":["/rules/first"]},"two":{"contractRefs":["/rules/second","/rules/second"]}}})
        }
    }
    impl Drop for Owner {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn owner_identity_must_resolve_to_one_contained_directory() {
        let owner = Owner::new();
        let other = Owner::new();
        let mut w = owner.wf();
        let p = contract_path(&w).unwrap();
        assert_eq!(p, owner.path());
        let doc = read(p.clone()).unwrap().0;
        assert_eq!(doc.sha.len(), 64);
        assert!(
            load_context_catalog(&doc.root, &p)
                .unwrap()
                .declares("result.status")
        );
        w["contractBinding"]["assetRootInput"] = json!("skill_root");
        w["context"]["skill_root"] = json!(owner.0.join("."));
        assert_eq!(contract_path(&w).unwrap(), p);
        w["context"]["skill_root"] = json!(other.0);
        assert!(
            contract_path(&w)
                .unwrap_err()
                .to_string()
                .contains("different owning")
        );
        let upper = owner.0.with_file_name(
            owner
                .0
                .file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .to_uppercase(),
        );
        if !upper.exists() {
            w["context"]["skill_root"] = json!(upper);
            assert!(contract_path(&w).is_err());
        }
        w["contractBinding"] = json!({});
        assert!(
            contract_path(&w)
                .unwrap_err()
                .to_string()
                .contains("owning skill root")
        );
        w["contractBinding"] = json!({"assetRootPath":owner.0,"path":other.path()});
        assert!(
            contract_path(&w)
                .unwrap_err()
                .to_string()
                .contains("escapes")
        );
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&other.0, owner.0.join("link")).unwrap();
            w["contractBinding"]["path"] = json!("link/assets/so-workflow/contract.json");
            assert!(
                contract_path(&w)
                    .unwrap_err()
                    .to_string()
                    .contains("escapes")
            );
        }
    }
    #[test]
    fn bounded_reads_refresh_by_bytes_and_require_the_contract_surfaces() {
        let owner = Owner::new();
        let (small, meta) = fragments(owner.path(), &["/small", "/rules/request"], 128).unwrap();
        assert_eq!(small["fragments"]["/small"]["value"], "ok");
        assert_eq!(small["fragments"]["/rules/request"]["required"], true);
        assert_eq!(meta["cache_hit"], false);
        assert!(meta["returned_bytes"].as_u64().unwrap() > 0);
        let (second, hit) = fragments(owner.path(), &["/rules/value"], 128).unwrap();
        assert_eq!(second["fragments"]["/rules/value"], "one");
        assert_eq!(hit["cache_hit"], true);
        assert_eq!(hit["sha256"], meta["sha256"]);
        owner.write("two");
        let (changed, new) = fragments(owner.path(), &["/rules/value"], 128).unwrap();
        assert_eq!(new["cache_hit"], false);
        assert_ne!(new["sha256"], hit["sha256"]);
        assert_eq!(changed["fragments"]["/rules/value"], "two");
        assert!(fragments(owner.path(), &["/ignored"], 128).is_err());
        for k in ["name", "inputs", "outputs", "default_assumptions"] {
            let mut doc = json!({"name":"demo","inputs":{},"outputs":{},"default_assumptions":{}});
            doc.as_object_mut().unwrap().remove(k);
            fs::write(owner.path(), doc.to_string()).unwrap();
            assert!(
                fragments(owner.path(), &[], 128)
                    .unwrap_err()
                    .to_string()
                    .contains(k)
            );
        }
    }
    #[test]
    fn contract_pointers_validate_mixed_escapes_and_canonical_indices() {
        let owner = Owner::new();
        assert_eq!(
            fragments(owner.path(), &["/rules/~1~0"], 128).unwrap().0["fragments"]["/rules/~1~0"],
            true
        );
        for pointer in [
            "/rules/~2~0value",
            "/rules/~",
            "/rules/~x",
            "/list/01",
            "/list/-1",
            "/list/+1",
            "/list/2",
        ] {
            let e = fragments(owner.path(), &[pointer], 128)
                .unwrap_err()
                .to_string();
            assert!(e.contains(if pointer.starts_with("/list") {
                "invalid array index"
            } else {
                "escape"
            }));
        }
    }
    #[test]
    fn ao_collects_all_candidates_so_reads_only_selected_and_rolls_back_on_failure() {
        for (binding, key) in [
            ("rust-ao", "ao_runtime.contract_read"),
            ("rust-so", "loom_runtime.contract_read"),
        ] {
            let owner = Owner::new();
            let mut w = owner.wf();
            w["runtimeBinding"] = json!(binding);
            inject(&mut w, "one").unwrap();
            let ctx = &w["context"];
            let refs = &ctx["contract_context"]["fragments"];
            assert_eq!(refs["/rules/first"], true);
            assert_eq!(refs["/rules/second"] == true, binding == "rust-ao");
            assert_eq!(ctx[key]["path"], json!(owner.path()));
            assert_eq!(
                ctx[key]["refs"].as_array().unwrap().len(),
                if binding == "rust-ao" { 2 } else { 1 }
            );
            let previous = ctx.clone();
            for invalid in ["/missing", "/list/01", "/rules/~2~0value"] {
                w["nodes"]["one"]["contractRefs"] = json!(["/rules", invalid]);
                assert!(inject(&mut w, "one").is_err());
                assert_eq!(w["context"], previous);
            }
            w["nodes"]["one"]["contractRefs"] = json!([]);
            w["nodes"]["two"]["contractRefs"] = json!([]);
            inject(&mut w, "one").unwrap();
            assert_eq!(w["context"], json!({}));
        }
    }
}

#[cfg(test)]
#[test]
fn handoff_preserves_typed_reads_user_choices_projection_and_map_consumers() {
    let root = std::env::temp_dir().join(format!("loom-contract-reads-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let rows = json!([
     {"path":"quantity","type":"integer","minimum":0,"maximum":12},
     {"path":"enabled","type":"boolean","owner":"user","suggestion_reason":"Only the requester knows.","allowed_values":[true,false],"suggested_values":[{"value":true},{"value":false}]},
     {"path":"label","type":"string"},{"path":"request.flags","type":"object","valueType":"boolean"},
     {"path":"request.key","type":"string"},{"path":"request.gate","type":"string"},{"path":"request.value","type":"string"}
    ]);
    fs::write(
        root.join("contract.json"),
        json!({"context_fields":{"fields":rows}}).to_string(),
    )
    .unwrap();
    let mut w = json!({"context":{},"contractBinding":{"assetRootPath":root,"path":"contract.json"},
     "activeWaitGroups":[{"entries":[{"transitionId":"decision","completed":false}]}],
     "nodes":{"decision":{"id":"decision","stepKind":"waitResume","targetNodeId":"next",
        "satisfiesGateIds":["gate.review"],"command":{"parameters":{"requiredInputs":["quantity","enabled"],"outputBindings":{"request.copy":"$context:request.value"}}}},
     "next":{"groups":[{"transitionIds":["consume"]}]},
     "consume":{"id":"consume","guardExpression":{"source":"context.Get<bool>(\"request.flags.\" + context.Get<string>(\"request.key\"))"}}},
     "validation":{"gates":{"gate.review":{"passExpression":{"source":"context.Get<string>(\"request.gate\") != null"}}}}
    });
    for (condition, path, ty, read) in [
        ("ctx:get('enabled') == true", "enabled", "boolean", "bool"),
        ("ctx:get('quantity') > 0", "quantity", "integer", "long"),
        ("ctx:integer('label') > 0", "label", "string", "long"),
        ("ctx:nonblank('label')", "label", "string", "nonblank"),
    ] {
        let source = format!("return ({condition}) == true");
        w["nodes"]["decision"]["passExpression"] = json!({"source":source});
        let handoff = handoff::metadata(&w, "skill").unwrap();
        let row = |path: &str| {
            handoff["context_fields"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["path"] == path)
                .unwrap()
        };
        let entry = row(path);
        assert_eq!(entry["type"], ty);
        let consumer = &entry["consumer_expressions"][0];
        assert_eq!(consumer["source"], source);
        assert_eq!(consumer["read_as"], read);
        assert_eq!(
            consumer["location"],
            "transition:decision/succeedExpression"
        );
        assert_eq!(row("enabled")["allowed_values"], json!([true, false]));
        assert_eq!(
            row("enabled")["suggested_values"].as_array().unwrap().len(),
            2
        );
        assert!(
            row("enabled")["host_decision_guidance"]
                .as_str()
                .unwrap()
                .contains("user")
        );
        assert_eq!(
            row("enabled")["suggestion_reason"],
            "Only the requester knows."
        );
        assert_eq!(row("quantity")["minimum"], 0);
        assert_eq!(row("quantity")["maximum"], 12);
        assert_eq!(
            row("request.value")["consumer_expressions"][0]["location"],
            "transition:decision/outputBindings/request.copy"
        );
        assert_eq!(
            row("request.value")["consumer_expressions"][0]["read_as"],
            "projection"
        );
        assert_eq!(
            row("request.gate")["consumer_expressions"][0]["location"],
            "validation.gates.gate.review/passExpression"
        );
        assert_eq!(
            row("request.gate")["consumer_expressions"][0]["read_as"],
            "string"
        );
        assert_eq!(row("request.flags")["value_type"], "boolean");
        assert_eq!(
            row("request.flags")["consumer_expressions"][0]["read_as"],
            "bool"
        );
    }
    fs::remove_dir_all(root).unwrap();
}
