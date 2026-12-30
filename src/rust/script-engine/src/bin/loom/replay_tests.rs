//! Exercise the disk-backed command route including locks and the durable response.
use super::*;
use std::path::PathBuf;

struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Fixture {
    fn new(label: &str) -> Self {
        let root = env::temp_dir().join(format!("loom-replay-{label}-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let fixture = Self(root);
        let mut w = governance::tests::governed();
        for k in [
            "ownerSkillSlug",
            "templateKind",
            "validation",
            "workflowKind",
            "taskType",
        ] {
            w.as_object_mut().unwrap().remove(k);
        }
        // Replay fixtures have no validation model. Do not retain the
        // sample gate and publication after replacing the sample writer.
        for key in [
            "satisfiesGateIds",
            "publishesOutputFamilies",
            "terminalRoutes",
        ] {
            w["nodes"]["write"].as_object_mut().unwrap().remove(key);
        }
        w["history"] = json!([]);
        w["activeWaitGroups"] = json!([]);
        w["version"] = json!(0);
        w["nodes"]["write"]["stepKind"] = json!("toolCall");
        w["nodes"]["write"]["outputPath"] = json!("result.message");
        w["nodes"]["write"]["command"] =
            json!({"kind":"tool","name":"echo","parameters":{"message":"hello"}});
        fixture.store(&w);
        fixture
    }
    fn path(&self) -> PathBuf {
        self.0.join("w.json")
    }
    fn get(&self) -> V {
        serde_json::from_slice(&fs::read(self.path()).unwrap()).unwrap()
    }
    fn store(&self, w: &V) {
        fs::write(self.path(), w.to_string()).unwrap()
    }
    fn execute(&self) -> Result<V> {
        run(&[
            "skill",
            "run",
            "--workflow-file",
            self.path().to_str().unwrap(),
            "--operation-id",
            "write",
        ]
        .map(String::from))
    }
    fn rejected(&self) -> String {
        let before = fs::read(self.path()).unwrap();
        let events = self.0.join("w.json.events.jsonl");
        let saved = fs::read(&events).ok();
        let reason = self.execute().unwrap_err().to_string();
        assert_eq!(fs::read(self.path()).unwrap(), before);
        assert_eq!(fs::read(events).ok(), saved);
        reason
    }
}
#[test]
fn completed_operation_replays_once_without_changing_workflow_or_events() {
    let f = Fixture::new("success");
    let first = f.execute().unwrap();
    let w = f.get();
    assert_eq!(w["context"]["result"]["message"], "hello");
    assert_eq!(w["status"], "succeeded");
    assert_eq!(w["executionEvents"][0]["operation_id"], "write");
    assert_eq!(f.execute().unwrap(), first);
    assert_eq!(w, f.get());
    assert_eq!(
        fs::read_to_string(f.0.join("w.json.events.jsonl"))
            .unwrap()
            .lines()
            .count(),
        1
    );
}
#[test]
fn replays_revalidate_runtime_owned_targets_before_returning_results() {
    let f = Fixture::new("ownership");
    f.execute().unwrap();
    let mut w = f.get();
    fs::write(
        f.0.join("contract.json"),
        json!({"context_fields":{"fields":[
            {"path":"answer","type":"string","owner":"caller","nullable":false},
            {"path":"result.message","type":"string","owner":"runtime","nullable":false}
        ]}})
        .to_string(),
    )
    .unwrap();
    w["contractBinding"] = json!({"assetRootPath":f.0,"path":"contract.json","format":"json"});
    for (path, binding) in [
        ("result.message", None),
        ("answer", Some("$result")),
        ("answer", Some("$context:answer")),
    ] {
        let tr = &mut w["nodes"]["write"];
        tr["stepKind"] = json!("askUser");
        tr["outputPath"] = json!(path);
        tr["command"] = json!({"kind":"tool","name":"ask_user","parameters":{}});
        if let Some(binding) = binding {
            tr["command"]["parameters"]["outputBindings"] = json!({"result.message":binding});
        }
        f.store(&w);
        let error = f.rejected();
        assert!(error.contains("RUNTIME_OWNED"), "{error}");
    }
}
#[test]
fn replay_rejects_started_conflicting_and_malformed_records_without_writes() {
    let f = Fixture::new("invalid");
    f.execute().unwrap();
    let w = f.get();
    for status in ["started", "unknown", "incomplete"] {
        let mut bad = w.clone();
        bad["operationLedger"]["write"]["status"] = json!(status);
        f.store(&bad);
        assert!(f.rejected().contains("invalid"));
    }
    for value in [
        V::Null,
        json!(1),
        json!(true),
        json!([]),
        json!("{bad json"),
    ] {
        let mut bad = w.clone();
        bad["operationLedger"]["write"]["response"] = value;
        f.store(&bad);
        assert!(f.rejected().contains("invalid"));
    }
    let mut conflict = w;
    conflict["operationLedger"]["write"]["request"]["context"] = json!({"extra":true});
    f.store(&conflict);
    assert!(f.rejected().contains("different input"));
}
#[test]
fn concurrent_completion_records_one_durable_response() {
    let f = Fixture::new("concurrent");
    let barrier = std::sync::Barrier::new(4);
    std::thread::scope(|s| {
        let threads: Vec<_> = (0..4)
            .map(|_| {
                s.spawn(|| {
                    barrier.wait();
                    f.execute().ok()
                })
            })
            .collect();
        let responses: Vec<_> = threads
            .into_iter()
            .filter_map(|t| t.join().unwrap())
            .collect();
        assert!(!responses.is_empty());
        assert!(responses.iter().all(|r| *r == responses[0]));
    });
    let w = f.get();
    assert_eq!(w["executionEvents"].as_array().unwrap().len(), 1);
    assert_eq!(w["operationLedger"].as_object().unwrap().len(), 1);
    assert_eq!(
        w["operationLedger"]["write"]["response"],
        f.execute().unwrap()
    );
}
#[test]
fn tool_results_project_only_produced_values_and_literal_updates() {
    let f = Fixture::new("writers");
    let initial = f.get();
    for step in ["memoryWrite", "stateUpdate", "toolCall"] {
        let mut w = initial.clone();
        let node = &mut w["nodes"]["write"];
        node["stepKind"] = json!(step);
        node["command"] =
            json!({"kind":"tool","name":"noop","parameters":{"updates":{"nested.key":42}}});
        node.as_object_mut().unwrap().remove("outputPath");
        f.store(&w);
        f.execute().unwrap();
        assert_eq!(
            f.get()["context"]["nested"]["key"],
            if step == "toolCall" {
                V::Null
            } else {
                json!(42)
            }
        );
    }
    fs::write(
        f.0.join("contract.json"),
        json!({"context_fields":{"fields":[
            {"path":"saved","type":"string","owner":"runtime","nullable":false},
            {"path":"result.message","type":"string","owner":"runtime","nullable":false}
        ]}})
        .to_string(),
    )
    .unwrap();
    let mut initial = initial;
    initial["contractBinding"] =
        json!({"assetRootPath":f.0,"path":"contract.json","format":"json"});
    for (name, args, expected) in [
        ("echo", json!({"message":"hello"}), json!("hello")),
        (
            "write-file",
            json!({"path":f.0.join("x.txt"),"content":"text"}),
            json!(f.0.canonicalize().unwrap().join("x.txt")),
        ),
    ] {
        let mut w = initial.clone();
        let node = &mut w["nodes"]["write"];
        node["command"] = json!({"kind":"tool","name":name,"parameters":args});
        node["command"]["parameters"]["outputBindings"] = json!({"saved":"$result"});
        f.store(&w);
        f.execute().unwrap();
        assert_eq!(f.get()["context"]["saved"], expected);
    }
}

#[test]
fn governed_run_rechecks_routes_before_writing_any_state() {
    let f = Fixture::new("routes");
    let w = governance::tests::governed();
    for key in ["validation", "validation.routes", "validation.gates"] {
        let mut broken = w.clone();
        if let Some((_, child)) = key.split_once('.') {
            broken["validation"].as_object_mut().unwrap().remove(child);
        } else {
            broken.as_object_mut().unwrap().remove(key);
        }
        f.store(&broken);
        let message = f.rejected();
        assert!(
            message.contains("validation") || message.contains("gate"),
            "{message}"
        );
    }
}

fn guide_package(label: &str) -> Fixture {
    let f = Fixture::new(label);
    write_guide_bundle(&f.0);
    f
}

fn write_guide_bundle(root: &Path) {
    let docs = root.join("docs").join("en");
    let contracts = docs.join("contracts");
    fs::create_dir_all(&contracts).unwrap();
    for file in [
        docs.join("loom-guide.md"),
        contracts.join("index.md"),
        contracts.join("workflow-builder.lua"),
    ] {
        fs::write(file, "direct").unwrap();
    }
}

#[test]
fn guide_verifies_normalized_paths_but_returns_the_original_package_paths() {
    let f = guide_package("ordinary");
    let nested = f.0.join("cache").join("hosts").join("rust");
    for dir in [f.0.join("with spaces"), f.0.join("安装目录"), nested] {
        write_guide_bundle(&dir);
        check_guide_paths(&dir);
    }
    for root in [
        f.0.clone(),
        f.0.canonicalize().unwrap(),
        f.0.join("docs").join(".."),
    ] {
        check_guide_paths(&root);
    }
}

fn check_guide_paths(root: &Path) {
    let g = installed_guide(root).unwrap();
    let docs = root.join("docs").join("en");
    let contracts = docs.join("contracts");
    assert_eq!(g["docs_root"], json!(docs));
    assert_eq!(g["contract_docs_root"], json!(contracts));
    for (key, file) in [
        ("guide_path", docs.join("loom-guide.md")),
        ("contract_index_path", contracts.join("index.md")),
        (
            "builder_template_path",
            contracts.join("workflow-builder.lua"),
        ),
    ] {
        assert_eq!(g[key], json!(file));
        assert_eq!(fs::read(file).unwrap(), b"direct");
    }
}

#[cfg(unix)]
#[test]
fn guide_accepts_an_aliased_installation_root() {
    let f = guide_package("alias");
    let alias = f.0.join("alias");
    std::os::unix::fs::symlink(&f.0, &alias).unwrap();
    let paths = installed_guide(&alias).unwrap();
    assert_eq!(paths["docs_root"], json!(alias.join("docs/en")));
}

#[cfg(unix)]
#[test]
fn guide_rejects_a_contract_directory_redirected_to_another_package() {
    let f = guide_package("owned");
    let other = guide_package("foreign");
    let contracts = f.0.join("docs/en/contracts");
    fs::rename(&contracts, f.0.join("original")).unwrap();
    std::os::unix::fs::symlink(other.0.join("docs/en/contracts"), contracts).unwrap();
    assert!(installed_guide(&f.0).is_err());
}

#[test]
fn invalid_output_promises_are_rejected_before_journal_or_context_changes() {
    for (key, value) in [
        ("satisfiesGateIds", json!(["missing"])),
        ("publishesOutputFamilies", json!(["answer"])),
        ("publishesBlockedOutputFamilies", json!(["missing"])),
        ("publishesOutputFamilies", json!("answer")),
    ] {
        let f = Fixture::new("invalid-output");
        let mut w = f.get();
        w["nodes"]["write"][key] = value;
        f.store(&w);
        assert!(f.rejected().contains("Dataflow validation failed"), "{key}");
    }
}
