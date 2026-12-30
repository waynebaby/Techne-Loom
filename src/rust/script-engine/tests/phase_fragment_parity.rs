//! Exercise the installed CLI surface using isolated, file-backed Rust fixtures.
use serde_json::{Value as V, json};
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Root(PathBuf);
impl Root {
    fn new() -> Self {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!(
            "loom-phase-fragment-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        Self(p.canonicalize().unwrap())
    }
    fn write(&self, name: &str, v: &V) {
        fs::write(self.0.join(name), serde_json::to_vec(v).unwrap()).unwrap()
    }
    fn read(&self, name: &str) -> V {
        serde_json::from_slice(&fs::read(self.0.join(name)).unwrap()).unwrap()
    }
    fn command(&self, module: &str, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_loom"));
        c.env("LOOM_NO_COMPAT_HINT", "1");
        c.current_dir(&self.0)
            .env("PATH", "")
            .env("TMPDIR", &self.0)
            .env("TEMP", &self.0)
            .env("TMP", &self.0)
            .arg(module)
            .args(args);
        c
    }
    fn run(&self, module: &str, args: &[&str], exit: i32) -> Output {
        let out = self.command(module, args).output().unwrap();
        assert_eq!(
            out.status.code(),
            Some(exit),
            "{module} {args:?}: {} {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        out
    }
    fn ok(&self, module: &str, args: &[&str]) -> V {
        let out = self.run(module, args, 0);
        serde_json::from_slice(&out.stdout)
            .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&out.stdout)))
    }
}
impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
const MODULES: [&str; 2] = ["agent", "skill"];
const TEMPLATE: &str = "sample-skill--template.json";
fn prefix(i: usize) -> String {
    if i == 0 {
        "p00_input".into()
    } else {
        format!("p{i:02}")
    }
}
fn state_id(i: usize) -> String {
    let p = prefix(i / 25);
    if i.is_multiple_of(25) {
        format!("{p}.start")
    } else {
        format!("{p}.s{i}")
    }
}
fn partition(root: &Root, module: &str, count: usize, owned: bool) -> Vec<String> {
    let binding = if module == "agent" {
        "rust-ao"
    } else {
        "rust-so"
    };
    let mut w = json!({"runtimeBinding":binding,"runtimeVersion":option_env!("LOOM_PACKAGE_VERSION").unwrap_or(env!("CARGO_PKG_VERSION")),
      "expressionBinding":{"language":"lua","languageVersion":"5.4","contractId":"loom.expression.lua","contractVersion":"1"},
      "contractBinding":{"format":"json","assetRootPath":root.0,"path":"contract.json"},
      "instanceId":"wf","status":"readyToStart","context":{},"version":0,"history":[],"activeWaitGroups":[],"nodes":{},
      "startNodeId":state_id(0),"currentNodeId":state_id(0),"endNodeId":state_id(count-1)});
    if owned {
        w["ownerSkillSlug"] = json!("sample-skill")
    }
    root.write(TEMPLATE, &w);
    root.write("contract.json",&json!({"context_fields":{"schemaVersion":"loom.context-fields.v1","fields":[{"path":"p00_input.value","owner":"caller","type":"string","nullable":false,"description":"Request."}]}}));
    let mut phases = Vec::new();
    let mut routes = Vec::new();
    let mut ids = Vec::new();
    let mut total = 0;
    for i in 0..count.div_ceil(25) {
        let id = prefix(i);
        let start = i * 25;
        let end = (start + 25).min(count);
        let mut nodes = json!({});
        let mut exit = String::new();
        for position in start..end {
            let state = state_id(position);
            let mut groups = json!([]);
            if position + 1 < count {
                exit = format!("{id}.t{position}");
                let target = (position + 1 < end).then(|| state_id(position + 1));
                groups = json!([{"id":"primary","strategy":"firstPass","transitionIds":[exit]}]);
                nodes[&exit] = json!({"$kind":"expr","id":exit,"name":"Continue","targetNodeId":target,"stepKind":"conditionBranch","guardExpression":{"source":"return (true) == true"},"passExpression":{"source":"return (true) == true"}});
            }
            nodes[&state] =
                json!({"$kind":"state","id":state,"name":state,"groups":groups,"workflowPhase":id});
        }
        let authored = nodes
            .as_object()
            .unwrap()
            .values()
            .filter(|v| v["$kind"] == "state")
            .count();
        assert!((1..=25).contains(&authored));
        total += authored;
        let imports = if i == 0 {
            json!(["p00_input.value"])
        } else {
            json!([])
        };
        phases.push(json!({"id":id,"prefix":format!("{id}."),"entries":[state_id(start)],"exits":[exit],"imports":imports,"exports":[],"dependencies":[],"gateIds":[],"terminalRoutes":[],"mode":"phaseSliced"}));
        if end < count {
            routes.push(json!({"fromPhaseId":id,"fromExitId":exit,"toPhaseId":prefix(i+1),"toEntryId":state_id(end)}))
        }
        root.write(&format!("{id}.json"),&json!({"schemaVersion":"loom.workflow-phase-fragment.v1","skeletonSchemaVersion":"loom.workflow-skeleton.v1","workflowId":"wf","phaseId":id,"nodes":nodes}));
        ids.push(id);
    }
    assert_eq!(total, count);
    assert_eq!(routes.len(), phases.len() - 1);
    root.write("skeleton.json",&json!({"schemaVersion":"loom.workflow-skeleton.v1","workflowId":"wf","phases":phases,"routes":routes,"backedges":[]}));
    let check = root.ok(
        module,
        &[
            "skeleton-check",
            "--workflow-file",
            TEMPLATE,
            "--skeleton-file",
            "skeleton.json",
        ],
    );
    assert_eq!(check["isValid"], true);
    assert_eq!(check["ports"][0]["type"], "string");
    ids
}
fn compile(root: &Root, module: &str, ids: &[String]) -> Vec<String> {
    ids.iter()
        .map(|id| {
            let file = format!("{id}.result.json");
            let input = format!("{id}.json");
            root.ok(
                module,
                &[
                    "phase-compile",
                    "--workflow-file",
                    TEMPLATE,
                    "--skeleton-file",
                    "skeleton.json",
                    "--phase-id",
                    id,
                    "--fragment-file",
                    &input,
                    "--output-file",
                    &file,
                ],
            );
            let result = root.read(&file);
            assert_eq!(result["schemaVersion"], "loom.workflow-phase-result.v1");
            assert_eq!(
                result["fragment"]["schemaVersion"],
                "loom.workflow-phase-fragment.v1"
            );
            assert_eq!(result["workflowId"], "wf");
            assert_eq!(result["fragment"]["phaseId"], *id);
            assert_eq!(result["status"], "passed");
            assert_eq!(result["staticOnly"], true);
            assert_eq!(result["fragment"], root.read(&input));
            file
        })
        .collect()
}
fn merge(root: &Root, module: &str, results: &[String], out: &str, error: Option<&str>) {
    let mut args = vec![
        "merge",
        "--workflow-file",
        TEMPLATE,
        "--skeleton-file",
        "skeleton.json",
        "--output-file",
        out,
    ];
    for name in results {
        args.extend(["--result-file", name]);
    }
    if let Some(text) = error {
        let response = root.run(module, &args, 2);
        let msg = format!(
            "{} {}",
            String::from_utf8_lossy(&response.stdout),
            String::from_utf8_lossy(&response.stderr)
        );
        assert!(msg.contains(text), "{msg}");
        assert!(!root.0.join(out).exists());
    } else {
        assert_eq!(root.ok(module, &args)["compile_status"], "passed");
    }
}
#[test]
fn owned_and_generic_native_compile_merge_impact() {
    for module in MODULES {
        for owned in [true, false] {
            let root = Root::new();
            let ids = partition(&root, module, 2, owned);
            let results = compile(&root, module, &ids);
            if owned {
                merge(
                    &root,
                    module,
                    &results,
                    "wrong.json",
                    Some("must begin with"),
                )
            }
            let out = if owned {
                "sample-skill--candidate.json"
            } else {
                "candidate.json"
            };
            merge(&root, module, &results, out, None);
            let candidate = root.read(out);
            assert_eq!(candidate["currentNodeId"], "p00_input.start");
            assert_eq!(candidate["nodes"].as_object().unwrap().len(), 3);
            assert!(candidate.get("context_fields").is_none());
            root.ok(
                module,
                &[
                    "impact",
                    "--previous-workflow-file",
                    TEMPLATE,
                    "--previous-skeleton-file",
                    "skeleton.json",
                    "--previous-result-file",
                    &results[0],
                    "--candidate-workflow-file",
                    TEMPLATE,
                    "--candidate-skeleton-file",
                    "skeleton.json",
                    "--changed-phase-id",
                    "p00_input",
                    "--output-file",
                    "impact.json",
                ],
            );
            let impact = root.read("impact.json");
            assert_eq!(impact["fullWorkflowCompileRequired"], true);
            assert_eq!(impact["revalidatePhaseIds"], json!(["p00_input"]));
        }
    }
}
#[test]
fn phase_partitions_route_deterministically_without_mutation() {
    for (count, phase_count, module) in [
        (40, 2, "skill"),
        (200, 8, "skill"),
        (200, 8, "agent"),
        (500, 20, "agent"),
    ] {
        let root = Root::new();
        let ids = partition(&root, module, count, false);
        assert_eq!(ids.len(), phase_count);
        let template = root.read(TEMPLATE);
        let mut results = compile(&root, module, &ids);
        let first = root.read(&results[0]);
        merge(&root, module, &results, "candidate.json", None);
        assert_eq!(template, root.read(TEMPLATE));
        assert_eq!(first, root.read(&results[0]));
        assert!(first["fragment"]["nodes"]["p00_input.t24"]["targetNodeId"].is_null());
        let w = root.read("candidate.json");
        assert_eq!(w["nodes"]["p00_input.t24"]["targetNodeId"], "p01.start");
        assert_eq!(w["currentNodeId"], "p00_input.start");
        assert_eq!(w["endNodeId"], state_id(count - 1));
        let nodes = w["nodes"].as_object().unwrap();
        assert_eq!(nodes.len(), count * 2 - 1);
        assert!(nodes.keys().is_sorted());
        assert_eq!(
            nodes.values().filter(|n| n["$kind"] == "state").count(),
            count
        );
        results.reverse();
        merge(&root, module, &results, "second.json", None);
        assert_eq!(
            fs::read(root.0.join("candidate.json")).unwrap(),
            fs::read(root.0.join("second.json")).unwrap()
        );
    }
}
#[test]
fn missing_files_and_duplicate_results_leave_no_candidate() {
    for module in MODULES {
        let root = Root::new();
        merge(
            &root,
            module,
            &["missing.json".into()],
            "out.json",
            Some(""),
        );
        let ids = partition(&root, module, 40, false);
        let mut results = compile(&root, module, &ids);
        merge(
            &root,
            module,
            &results[..1],
            "out.json",
            Some("exactly one result"),
        );
        results.push(results[0].clone());
        merge(
            &root,
            module,
            &results,
            "out.json",
            Some("duplicate result"),
        );
    }
}
#[test]
fn merge_rechecks_interface_and_rejects_execution_state() {
    let root = Root::new();
    let ids = partition(&root, "skill", 2, false);
    let files = compile(&root, "skill", &ids);
    let original = root.read(&files[0]);
    let mut stale = original.clone();
    stale["fragment"]["nodes"]["p00_input.t0"]["guardExpression"]["source"] =
        json!("return (ctx:has('p00_input.value')) == true");
    root.write("updated.json", &stale["fragment"]);
    root.ok(
        "skill",
        &[
            "phase-compile",
            "--workflow-file",
            TEMPLATE,
            "--skeleton-file",
            "skeleton.json",
            "--phase-id",
            "p00_input",
            "--fragment-file",
            "updated.json",
            "--output-file",
            "updated.result.json",
        ],
    );
    let mut skeleton = root.read("skeleton.json");
    skeleton["phases"][0]["imports"] = json!([]);
    root.write("skeleton.json", &skeleton);
    merge(
        &root,
        "skill",
        &["updated.result.json".into()],
        "out.json",
        Some("static revalidation"),
    );
    for status in ["interfaceChangeRequested", "failed", "invalid"] {
        let mut rejected = original.clone();
        rejected["status"] = json!(status);
        root.write("rejected.json", &rejected);
        merge(
            &root,
            "skill",
            &["rejected.json".into()],
            "out.json",
            Some(status),
        );
    }
    let template = root.read(TEMPLATE);
    for (key, v) in [
        ("status", json!("running")),
        ("version", json!(1)),
        ("history", json!([{}])),
        ("leaseOwner", json!("agent")),
        ("activeWaitGroups", json!([{}])),
        ("fanoutCancellationSignals", json!([{}])),
        ("lastActivityUtc", json!("2026-01-01T03:00:00Z")),
    ] {
        let mut active = template.clone();
        active[key] = v;
        root.write(TEMPLATE, &active);
        merge(
            &root,
            "skill",
            &files,
            "out.json",
            Some("design template only"),
        );
    }
}

fn inspect(root: &Root, args: &[&str]) -> V {
    let mut command = vec![
        "inspect-workflow-fragment",
        "--workflow-file",
        "workflow.json",
    ];
    command.extend_from_slice(args);
    root.ok("skill", &command)
}
#[test]
fn inspect_waits_for_a_committed_generation() {
    use std::{process::Stdio, time::Duration};
    let root = Root::new();
    root.write("workflow.json", &json!({"instanceId":"draft"}));
    let lock = fs::File::create(root.0.join("workflow.json.lock")).unwrap();
    for command in ["inspect-workflow", "inspect-workflow-fragment"] {
        lock.lock().unwrap();
        let mut reader = root
            .command("skill", &[command, "--workflow-file", "workflow.json"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_millis(100));
        assert!(reader.try_wait().unwrap().is_none());
        let workflow = json!({"instanceId":"failed-flags","status":"failed","version":7,"context":{"flag":false}});
        root.write("workflow.json", &workflow);
        lock.unlock().unwrap();
        let out = reader.wait_with_output().unwrap();
        assert_eq!(out.status.code(), Some(0));
        let doc: V = serde_json::from_slice(&out.stdout).unwrap();
        if command == "inspect-workflow" {
            let path = root.0.join("workflow.json");
            assert_eq!(doc["workflow_json_file"], json!(path));
            assert_eq!(
                doc["workflow_json_bytes"],
                fs::metadata(path).unwrap().len()
            );
        } else {
            assert_eq!(doc["summary"]["instanceId"], "failed-flags");
            assert_eq!(doc["summary"]["status"], "failed");
        }
        assert_eq!(root.read("workflow.json"), workflow);
    }
}
#[test]
fn fragment_summary_preserves_order_and_redacts_values() {
    let root = Root::new();
    fs::write(root.0.join("workflow.json"),r#"{"instanceId":"fragment-summary","version":7,"context":{"secret":"do-not-return","request_kind":"analysis"},"nodes":{},"history":[]}"#).unwrap();
    let doc = inspect(&root, &[]);
    assert_eq!(doc["fragment"], V::Null);
    assert_eq!(doc["truncated"], false);
    assert_eq!(doc["summary"]["version"], 7);
    assert_eq!(doc["summary"]["instanceId"], "fragment-summary");
    assert_eq!(
        doc["summary"]["contextKeys"],
        json!(["secret", "request_kind"])
    );
    assert!(!doc.to_string().contains("do-not-return"));
    assert!(!doc.to_string().contains("workflow.json"));
    let limited = inspect(&root, &["--max-array-items", "1"]);
    assert_eq!(limited["summary"]["contextKeys"], json!(["secret"]));
    assert_eq!(limited["summary"]["contextKeysTruncated"], true);
    let secret = inspect(&root, &["--json-pointer", "/context/secret"]);
    assert_eq!(secret["jsonPointer"], "/context/secret");
    assert_eq!(secret["fragment"], "do-not-return");
    for content in [
        r#"{"x":{"context":{"hidden":9}},"context":{"z":null,"a":true}}"#,
        r#"{"context":{"z":{"a":[]},"a":4}}"#,
        r#"{"context":{"\u007a":"value","a":7}}"#,
    ] {
        fs::write(root.0.join("workflow.json"), content).unwrap();
        assert_eq!(
            inspect(&root, &[])["summary"]["contextKeys"],
            json!(["z", "a"])
        );
    }
}
#[test]
fn pointer_traversal_errors_and_escaped_segments() {
    let root = Root::new();
    root.write(
        "workflow.json",
        &json!({"context":{"scalar":"value","x/y":"slash","a~b":"tilde","items":[1,2],"~1":true}}),
    );
    for (path, expected) in [
        ("/context/x~1y", json!("slash")),
        ("/context/a~0b", json!("tilde")),
        ("/context/scalar", json!("value")),
        ("/context/~01", json!(true)),
        ("/context/items/1", json!(2)),
    ] {
        assert_eq!(
            inspect(&root, &["--json-pointer", path])["fragment"],
            expected
        );
    }
    for (path, message) in [
        ("context/items", "must be empty or start with '/'"),
        ("/context/scalar/child", "cannot descend"),
        ("/context/items/01", "array index"),
        ("/context/items/-1", "array index"),
        ("/context/items/2", "array index"),
        ("/context/items/+0", "array index"),
        ("/context/items/-", "array index"),
        ("/context/items/18446744073709551616", "array index"),
        ("/context/a~2b", "invalid JSON pointer escape"),
        ("/context/a~", "invalid JSON pointer escape"),
        ("/context/x~3y", "invalid JSON pointer escape"),
        ("/context/~4", "invalid JSON pointer escape"),
    ] {
        let out = root.run(
            "skill",
            &[
                "inspect-workflow-fragment",
                "--workflow-file",
                "workflow.json",
                "--json-pointer",
                path,
            ],
            2,
        );
        let msg = format!(
            "{} {}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let decoded = String::from_utf8_lossy(&out.stdout)
            .lines()
            .find_map(|line| serde_json::from_str::<V>(line).ok())
            .unwrap_or_default();
        assert!(
            decoded["payload"]["message"]
                .as_str()
                .is_some_and(|m| m.contains(message))
                || msg.contains(message),
            "{msg}"
        );
    }
}
#[test]
fn fragment_projection_enforces_independent_limits() {
    let root = Root::new();
    root.write(
        "workflow.json",
        &json!({"context":{"items":[1,2,3],"nested":{"a":1,"b":2},"large":"x".repeat(160)}}),
    );
    let arr = inspect(
        &root,
        &[
            "--json-pointer",
            "/context/items",
            "--max-array-items",
            "2",
            "--max-bytes",
            "256",
            "--max-depth",
            "4",
        ],
    );
    assert_eq!(arr["fragment"], json!([1, 2]));
    assert_eq!(arr["truncated"], true);
    assert_eq!(arr["truncationReason"], "max_array_items");
    let obj = inspect(
        &root,
        &[
            "--json-pointer",
            "/context/nested",
            "--max-object-properties",
            "1",
            "--max-array-items",
            "8",
            "--max-depth",
            "4",
            "--max-bytes",
            "256",
        ],
    );
    assert_eq!(obj["fragment"].as_object().unwrap().len(), 1);
    assert_eq!(obj["truncated"], true);
    assert_eq!(obj["truncationReason"], "max_properties");
    let all = inspect(
        &root,
        &[
            "--json-pointer",
            "",
            "--max-bytes",
            "128",
            "--max-array-items",
            "4",
            "--max-depth",
            "4",
        ],
    );
    assert!(all["fragment"].is_null());
    assert_eq!(all["truncated"], true);
    assert_eq!(all["truncationReason"], "max_bytes");
    let depth = inspect(&root, &["--json-pointer", "", "--max-depth", "1"]);
    assert_eq!(depth["truncationReason"], "max_depth");
    for (key, value) in [
        ("--max-bytes", "64"),
        ("--max-array-items", "0"),
        ("--max-object-properties", "0"),
        ("--max-depth", "0"),
    ] {
        let out = root.run(
            "skill",
            &[
                "inspect-workflow-fragment",
                "--workflow-file",
                "workflow.json",
                key,
                value,
            ],
            2,
        );
        assert!(
            format!(
                "{} {}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            )
            .contains(key)
        );
    }
}
#[test]
fn fragment_default_256_kib_counts_serialized_bytes() {
    let root = Root::new();
    let max = 256 * 1024;
    for length in [max - 3, max - 2, max - 1, max] {
        root.write(
            "workflow.json",
            &json!({"context":{"payload":"x".repeat(length)}}),
        );
        let doc = inspect(&root, &["--json-pointer", "/context/payload"]);
        let rejected = length + 2 > max;
        assert_eq!(doc["truncated"], rejected);
        assert_eq!(doc["returnedBytes"], if rejected { 0 } else { length + 2 });
        assert_eq!(doc["fragment"].is_null(), rejected);
        if rejected {
            assert_eq!(doc["truncationReason"], "max_bytes")
        }
    }
}

#[test]
fn ao_fragment_legacy_snapshot_and_explicit_context() {
    let r = Root::new();
    for snapshot in [
        json!({"instanceId":"ao-fragment","currentNodeId":"state.start","status":"running","context":{"secret":"do-not-return"}}),
        json!({"current_node_id":"boundary.plan","audit_step_sequence":4,"status":"blocked","context":{"secret":"do-not-return"}}),
    ] {
        r.write("wf.json", &snapshot);
        let doc = r.ok(
            "agent",
            &["inspect-workflow-fragment", "--workflow-file", "wf.json"],
        );
        assert!(doc["fragment"].is_null());
        assert!(!doc.to_string().contains("do-not-return"));
        if snapshot["status"] == "blocked" {
            let s = &doc["summary"];
            assert_eq!(s["currentNodeId"], "boundary.plan");
            assert_eq!(s["version"], 4);
            assert_eq!(s["status"], "blocked");
        }
        let selected = r.ok(
            "agent",
            &[
                "inspect-workflow-fragment",
                "--workflow-file",
                "wf.json",
                "--json-pointer",
                "/context/secret",
            ],
        );
        assert_eq!(selected["jsonPointer"], "/context/secret");
        assert_eq!(selected["fragment"], "do-not-return");
    }
}
fn export(root: &Root, module: &str) -> V {
    let out = root.run(
        module,
        &["--schema-demo-output", root.0.to_str().unwrap()],
        0,
    );
    assert!(out.stderr.is_empty(), "{out:?}");
    let paths: V = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(paths["outputDirectory"], json!(root.0));
    assert!(!paths["runtimeVersion"].as_str().unwrap().trim().is_empty());
    for key in [
        "schemaFile",
        "demoFile",
        "modelFile",
        "builderScriptFile",
        "verifierScriptFile",
        "contextContractFile",
        "inputFile",
    ] {
        assert!(
            std::path::Path::new(paths[key].as_str().unwrap()).is_file(),
            "{key}: {paths}"
        );
    }
    assert_eq!(paths["sha256"].as_object().unwrap().len(), 7);
    for (name, sha) in paths["sha256"].as_object().unwrap() {
        assert_eq!(sha.as_str().unwrap().len(), 64);
        assert!(root.0.join(name).exists());
    }
    root.read("workflow.demo.json")
}
#[test]
fn native_schema_model_build_verify_and_audit() {
    for module in MODULES {
        let r = Root::new();
        let w = export(&r, module);
        let schema = r.read("workflow.schema.json");
        assert_eq!(schema["schemaId"], "techne-loom.workflow-instance");
        assert_eq!(schema["schemaVersion"], "3");
        assert_eq!(
            schema["allowedValues"]["concurrencyStrategy"],
            json!([
                "firstPass",
                "whenAnyResponse",
                "whenAnyPass",
                "whenAllPass",
                "whenExpression"
            ])
        );
        for key in [
            "passExpression",
            "joinTargetStateId",
            "noPassTargetStateId",
            "errorHandlingTargetStateId",
        ] {
            assert!(
                schema["transitionGroupFields"]
                    .as_array()
                    .unwrap()
                    .contains(&json!(key))
            );
        }
        let fields = schema["nodeFields"]["command"].as_array().unwrap();
        for key in ["passExpression", "maxRetries", "plan"] {
            assert!(fields.contains(&json!(key)))
        }
        for key in ["succeedExpression", "maxRetry"] {
            assert!(!fields.contains(&json!(key)))
        }
        assert!(
            schema["allowedValues"]["workflowStepKind"]
                .as_array()
                .unwrap()
                .contains(&json!("plan"))
        );
        assert!(
            schema["requiredNodeFields"]["state"]
                .as_array()
                .unwrap()
                .contains(&json!("workflowPhase"))
        );
        assert_eq!(
            w["runtimeBinding"],
            if module == "agent" {
                "rust-ao"
            } else {
                "rust-so"
            }
        );
        assert_eq!(w["contractBinding"]["path"], "contract.json");
        assert_eq!(w["contractBinding"]["assetRootPath"], json!(r.0));
        let nodes = &w["nodes"];
        assert_eq!(nodes["state.start"]["workflowPhase"], "01 Intake");
        assert_eq!(nodes["state.done"]["workflowPhase"], "10 Complete");
        assert!(nodes.as_object().unwrap().len() >= 20);
        for step in [
            "memoryRead",
            "stateUpdate",
            "memoryWrite",
            "modelThink",
            "waitResume",
            "artifactEmit",
        ] {
            assert!(
                nodes
                    .as_object()
                    .unwrap()
                    .values()
                    .any(|n| n["stepKind"] == step),
                "{step}"
            );
        }
        assert_eq!(nodes["transition.memory_read"]["$kind"], "command");
        assert!(nodes["transition.memory_read"]["guardExpression"].is_object());
        assert!(
            nodes["transition.model_think"]["command"]["parameters"]["resumeOutputKey"].is_string()
        );
        assert!(
            fs::read_to_string(r.0.join("workflow.model.lua"))
                .unwrap()
                .contains("CommandParameterContracts")
        );
        r.run(
            module,
            &[
                "--workflow-script",
                "--mode",
                "build",
                "--script-file",
                "workflow.demo.lua",
                "--input-file",
                "workflow.input.json",
                "--output-file",
                "built.json",
                "--verify-script",
                "workflow.demo.verify.lua",
                "--reference-workflow-file",
                "workflow.demo.json",
                "--verification-output-file",
                "report.json",
                "--audit-output",
                "audit",
            ],
            0,
        );
        assert_eq!(r.read("built.json"), w);
        let report = r.read("report.json");
        assert_eq!(report["passed"], true);
        assert!(
            report["testCases"]
                .as_array()
                .unwrap()
                .iter()
                .all(|t| t["passed"] == true || t["skipped"] == true)
        );
        assert!(report["totalChecks"].as_u64().unwrap() > 0);
        assert_eq!(report["failedChecks"], 0);
        assert_eq!(
            report["passedChecks"].as_u64().unwrap() + report["skippedChecks"].as_u64().unwrap(),
            report["totalChecks"].as_u64().unwrap()
        );
        assert_eq!(report["runtimeEvidenceObserved"], false);
        let compiled = r.run(
            module,
            &[
                "compile",
                "--workflow-file",
                "workflow.demo.json",
                "--audit-output",
                "audit",
            ],
            0,
        );
        assert!(String::from_utf8_lossy(&compiled.stderr).contains("Validation artifacts:"));
        let result: V = serde_json::from_slice(&compiled.stdout).unwrap();
        assert!(
            r.0.join(result["compile_audit_path"].as_str().unwrap())
                .join("workflow.json")
                .is_file()
        );
        let help = r.run(module, &["--help"], 0);
        let help = String::from_utf8_lossy(&help.stdout);
        assert!(help.contains("compile --workflow-file <path>"));
        assert!(help.contains("--schema-demo-output <directory>"));
    }
}
fn start(r: &Root, module: &str, w: &V, scope: V) -> String {
    r.write(TEMPLATE, w);
    r.write("scope.json", &scope);
    let status = r.ok(
        module,
        &[
            "fragment-design",
            "start",
            "--workflow-file",
            TEMPLATE,
            "--scope-file",
            "scope.json",
        ],
    );
    assert_eq!(status["generation"], 0);
    status["session_dir"].as_str().unwrap().to_owned()
}
fn snapshot(session: &str) -> V {
    let dir = std::path::Path::new(session);
    let head = fs::read_to_string(dir.join("head")).unwrap();
    serde_json::from_slice(&fs::read(dir.join(format!("{head}.json"))).unwrap()).unwrap()
}
fn edit(r: &Root, module: &str, session: &str, generation: usize, patch: V, exit: i32) -> Output {
    r.write("edit.json",&json!({"expectedGeneration":generation,"reason":"Test validated fragment changes","edit":patch}));
    r.run(
        module,
        &[
            "fragment-design",
            "edit",
            "--session-dir",
            session,
            "--edit-file",
            "edit.json",
        ],
        exit,
    )
}
fn description(text: &str) -> V {
    json!({"kind":"state-description","stateId":"state.start","description":text})
}
#[test]
fn fragment_prompt_edit_compose_and_cross_host_isolation() {
    for module in MODULES {
        for owned in [true, false] {
            let r = Root::new();
            let mut w = export(&r, module);
            if owned {
                w["ownerSkillSlug"] = json!("sample-skill")
            }
            let scope = json!([{"kind":"state","owner":"state.start"}]);
            let session = start(&r, module, &w, scope.clone());
            let old = fs::read(r.0.join(TEMPLATE)).unwrap();
            let foreign = if module == "agent" { "skill" } else { "agent" };
            r.run(
                foreign,
                &[
                    "fragment-design",
                    "start",
                    "--workflow-file",
                    TEMPLATE,
                    "--scope-file",
                    "scope.json",
                ],
                2,
            );
            r.run(
                foreign,
                &["fragment-design", "status", "--session-dir", &session],
                2,
            );
            r.write(
                "objective.txt",
                &json!("Keep fixture objective content private"),
            );
            let prompt = || {
                r.ok(
                    module,
                    &[
                        "fragment-design",
                        "prompt",
                        "--session-dir",
                        &session,
                        "--objective-file",
                        "objective.txt",
                    ],
                )
            };
            let first = prompt();
            assert_eq!(first["mode"], "edit");
            assert_eq!(first["expected_generation"], 0);
            assert_eq!(first["authorized_fragments"], scope);
            assert!(!first.to_string().contains("Keep fixture objective content"));
            fs::write(r.0.join("edit.json"),r#"{"expectedGeneration":5,"expectedGeneration":0,"reason":"ambiguous","edit":{"kind":"state-description","stateId":"state.start","description":"no"}}"#).unwrap();
            let failed = r.run(
                module,
                &[
                    "fragment-design",
                    "edit",
                    "--session-dir",
                    &session,
                    "--edit-file",
                    "edit.json",
                ],
                2,
            );
            assert!(String::from_utf8_lossy(&failed.stdout).contains("/expectedGeneration"));
            let patch = description("Design fixture update.");
            edit(
                &r,
                module,
                &session,
                0,
                json!({"kind":"state-description","stateId":"state.done","description":"unauthorized"}),
                2,
            );
            let result = edit(&r, module, &session, 0, patch.clone(), 0);
            let doc: V = serde_json::from_slice(&result.stdout).unwrap();
            assert_eq!(doc["generation"], 1);
            let next = prompt();
            assert_eq!(next["session_dir"], session);
            assert_eq!(next["expected_generation"], 1);
            assert_ne!(next["handoff_file"], first["handoff_file"]);
            let handoff = r.read(next["handoff_file"].as_str().unwrap());
            assert_eq!(handoff["generation"], 1);
            assert_eq!(handoff["authorizedFragments"], scope);
            w["nodes"]["state.start"]["description"] = json!("Design fixture update.");
            assert_eq!(handoff["workflow"], w);
            edit(&r, module, &session, 0, patch.clone(), 2);
            let before = snapshot(&session);
            edit(&r, module, &session, 1, patch, 0);
            assert_eq!(snapshot(&session), before);
            let out = r.run(
                module,
                &[
                    "fragment-design",
                    "compose",
                    "--session-dir",
                    &session,
                    "--audit-output",
                    "audit",
                ],
                0,
            );
            assert!(String::from_utf8_lossy(&out.stderr).contains("Validation artifacts:"));
            let response: V = serde_json::from_slice(&out.stdout).unwrap();
            let path = std::path::Path::new(response["candidate_file"].as_str().unwrap());
            let name = path.file_name().unwrap().to_str().unwrap();
            assert!(name.starts_with(if owned {
                "sample-skill--candidate-"
            } else {
                "candidate-"
            }));
            assert!(name.ends_with(".json"));
            assert!(
                r.0.join(response["compile_audit_path"].as_str().unwrap())
                    .is_dir()
            );
            assert_eq!(r.read(path.to_str().unwrap()), w);
            assert_eq!(old, fs::read(r.0.join(TEMPLATE)).unwrap());
        }
    }
}

#[test]
fn persisted_fragment_revisions_are_atomic_under_competition() {
    let r = Root::new();
    let w = export(&r, "skill");
    let session = start(
        &r,
        "skill",
        &w,
        json!([{"kind":"state","owner":"state.start"}]),
    );
    let dir = std::path::Path::new(&session);
    let baseline = fs::read(r.0.join(TEMPLATE)).unwrap();
    fs::write(dir.join("ignored.staging"), "incomplete").unwrap();
    for generation in 0..2 {
        let mut writers = Vec::new();
        for i in 0..2 {
            let input = format!("edit-{generation}-{i}.json");
            r.write(&input,&json!({"expectedGeneration":generation,"reason":"concurrent edit","edit":description(&input)}));
            writers.push(
                r.command(
                    "skill",
                    &[
                        "fragment-design",
                        "edit",
                        "--session-dir",
                        &session,
                        "--edit-file",
                        &input,
                    ],
                )
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap(),
            );
        }
        let mut exits = writers
            .into_iter()
            .map(|mut p| p.wait().unwrap().code().unwrap())
            .collect::<Vec<_>>();
        exits.sort();
        assert_eq!(exits, [0, 2]);
        let reopened = r.ok(
            "skill",
            &["fragment-design", "status", "--session-dir", &session],
        );
        assert_eq!(reopened["generation"], generation + 1);
        let data = snapshot(&session);
        assert_eq!(data["generation"], generation + 1);
        assert_eq!(
            data["fragments"]["state|state.start|"]["contentRevision"],
            generation + 1
        );
        assert_eq!(data["fragments"]["state|state.done|"]["contentRevision"], 0);
        assert_eq!(data["fragments"]["state|state.start|"]["frozen"], true);
        assert_eq!(data["fragments"]["state|state.done|"]["frozen"], true);
        let events = data["lockEvents"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["generation"] == generation + 1)
            .collect::<Vec<_>>();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0]["action"], "unfreeze");
        assert_eq!(events[1]["action"], "freeze");
        assert_eq!(
            fs::read_dir(dir)
                .unwrap()
                .filter_map(|f| f.ok())
                .filter(|f| f.path().extension().is_some_and(|e| e == "json"))
                .count(),
            generation + 2
        );
        assert_eq!(fs::read(r.0.join(TEMPLATE)).unwrap(), baseline);
    }
}
#[test]
fn fragment_reopen_rejects_source_catalog_snapshot_and_runtime_drift() {
    let r = Root::new();
    let mut w = export(&r, "skill");
    let session = start(
        &r,
        "skill",
        &w,
        json!([{"kind":"state","owner":"state.start"}]),
    );
    let path = std::path::Path::new(&session);
    let snapshot = path.join(format!(
        "{}.json",
        fs::read_to_string(path.join("head")).unwrap()
    ));
    for (file, expected) in [
        (r.0.join(TEMPLATE), "source workflow changed"),
        (r.0.join("contract.json"), "context catalog changed"),
        (snapshot, "checksum"),
    ] {
        let text = fs::read_to_string(&file).unwrap();
        fs::write(&file, format!("{text} ")).unwrap();
        let out = r.run(
            "skill",
            &["fragment-design", "status", "--session-dir", &session],
            2,
        );
        assert!(
            String::from_utf8_lossy(&out.stdout).contains(expected),
            "{out:?}"
        );
        fs::write(&file, text).unwrap();
    }
    let count = fs::read_dir(&r.0).unwrap().count();
    w["runtimeVersion"] = json!("old-runtime");
    r.write(TEMPLATE, &w);
    r.run(
        "skill",
        &[
            "fragment-design",
            "start",
            "--workflow-file",
            TEMPLATE,
            "--scope-file",
            "scope.json",
        ],
        2,
    );
    assert_eq!(fs::read_dir(&r.0).unwrap().count(), count);
}
#[test]
fn typed_edits_preserve_other_json_and_reuse_only_pinned_validation() {
    let r = Root::new();
    let mut w = export(&r, "skill");
    // Bind the required gate to the actual writer in this edited demo.
    w["nodes"]["transition.artifact_emit"]["outputPath"] = json!("completion_manifest");
    w["nodes"]["transition.artifact_emit"]["satisfiesGateIds"] = json!(["gate.final"]);
    w["nodes"]["state.start"]["annotations"] = json!({"preserved":42});
    w["validation"]["gates"]["gate.final"]["requiredOutputFamilies"] =
        json!(["completion_manifest"]);
    w["validation"]["gates"]["gate.final"]["passExpression"]["source"] =
        json!("return (ctx:has('completion_manifest')) == true");
    let session = start(
        &r,
        "skill",
        &w,
        json!([
        {"kind":"state","owner":"state.start"},{"kind":"transition","owner":"transition.reset_rework"},
        {"kind":"group","owner":"state.review","slot":"group.condition"},{"kind":"gate","owner":"gate.final"}]),
    );
    let before = snapshot(&session);
    assert_eq!(before["owningValidationCount"], 1);
    for source in [
        "return (true) == true",
        "return (false) == false",
        "return (ctx:has('draft')) == true",
        "return (ctx:has('prepared')) == true",
    ] {
        let fail = edit(
            &r,
            "skill",
            &session,
            0,
            json!({"kind":"gate-predicate","gateId":"gate.final","source":source}),
            2,
        );
        assert!(
            String::from_utf8_lossy(&fail.stdout)
                .contains("does not reference required output family")
        );
        assert_eq!(snapshot(&session), before);
    }
    edit(&r, "skill", &session, 0, description("Pinned"), 0);
    w["nodes"]["state.start"]["description"] = json!("Pinned");
    let changed = snapshot(&session);
    assert_eq!(changed["owningValidationCount"], 1);
    assert!(
        changed["lockEvents"].as_array().unwrap().last().unwrap()["reason"]
            .as_str()
            .unwrap()
            .contains("pinned owning validation")
    );
    let updated: V = serde_json::from_str(changed["workflowJson"].as_str().unwrap()).unwrap();
    assert_eq!(updated, w);
    edit(
        &r,
        "skill",
        &session,
        1,
        json!({"kind":"transition-target","transitionId":"transition.reset_rework","targetStateId":"state.artifact"}),
        0,
    );
    w["nodes"]["transition.reset_rework"]["targetNodeId"] = json!("state.artifact");
    assert_eq!(snapshot(&session)["owningValidationCount"], 2);
    let ordered = json!(["transition.rework", "transition.approve"]);
    edit(
        &r,
        "skill",
        &session,
        2,
        json!({"kind":"group-links","stateId":"state.review","groupId":"group.condition","transitionIds":ordered}),
        0,
    );
    w["nodes"]["state.review"]["groups"][0]["transitionIds"] = ordered;
    let source = "return (ctx:has('completion_manifest') and ctx:has('draft')) == true";
    edit(
        &r,
        "skill",
        &session,
        3,
        json!({"kind":"gate-predicate","gateId":"gate.final","source":source}),
        0,
    );
    w["validation"]["gates"]["gate.final"]["passExpression"]["source"] = json!(source);
    let current = snapshot(&session);
    let actual: V = serde_json::from_str(current["workflowJson"].as_str().unwrap()).unwrap();
    assert_eq!(actual, w);
    assert_eq!(current["generation"], 4);
    edit(
        &r,
        "skill",
        &session,
        4,
        json!({"kind":"gate-predicate","gateId":"gate.final","source":"return (ctx:get('completion_manifest')) == true"}),
        2,
    );
    assert_eq!(snapshot(&session), current);
}
fn blueprint(r: &Root, w: &V) -> V {
    let mut design = json!({"schema":"loom.workflow-fragment-blueprint.v1","instanceId":w["instanceId"],"states":[],"transitions":[],"groups":[],"gates":[],"routes":[]});
    for k in [
        "startNodeId",
        "endNodeId",
        "templateKind",
        "ownerSkillSlug",
        "context",
        "contractBinding",
        "expressionBinding",
    ] {
        design[k] = w[k].clone()
    }
    for k in ["declaredUserOwnedFields", "reservedRuntimeOwnedFields"] {
        design[k] = w["validation"][k].clone()
    }
    let mut i = 0;
    let mut add = |kind: &str, v: &V| {
        i += 1;
        let file = format!("part-{i}.json");
        r.write(&file, v);
        design[kind].as_array_mut().unwrap().push(json!(file));
    };
    for (id, node) in w["nodes"].as_object().unwrap() {
        if node["$kind"] == "state" {
            let mut state = node.clone();
            for g in node["groups"].as_array().unwrap() {
                add("groups", &json!({"stateId":id,"group":g}))
            }
            state["groups"] = json!([]);
            add("states", &state);
        } else {
            add("transitions", node)
        }
    }
    for kind in ["gate", "route"] {
        let family = format!("{kind}s");
        for (id, data) in w["validation"][&family].as_object().unwrap() {
            add(&family, &json!({"id":id,(kind):data}))
        }
    }
    design
}
#[test]
fn isolated_blueprint_check_cache_and_compile() {
    for module in MODULES {
        for owned in [true, false] {
            let r = Root::new();
            let mut w = export(&r, module);
            if owned {
                w["ownerSkillSlug"] = json!("sample-skill")
            }
            r.write("design.json",&json!({"schema":"loom.workflow-fragment-blueprint.v1","instanceId":"wf","states":[],"transitions":[],"gates":[],"routes":[],"groups":[]}));
            assert_eq!(
                r.ok(
                    module,
                    &[
                        "fragment-design",
                        "prompt",
                        "--objective-file",
                        "design.json"
                    ]
                )["mode"],
                "new"
            );
            let check = ["fragment-design", "check", "--design-file", "design.json"];
            let early = r.ok(module, &check);
            assert_eq!(early["status"], "incomplete");
            r.run(
                module,
                &["fragment-design", "build", "--design-file", "design.json"],
                2,
            );
            let design = blueprint(&r, &w);
            let probe = design
                .to_string()
                .replace(r#""context":{}"#, r#""context":{"precisionProbe":1e0}"#);
            fs::write(r.0.join("design.json"), probe).unwrap();
            assert!(
                String::from_utf8_lossy(&r.run(module, &check, 2).stdout)
                    .contains("/context/precisionProbe")
            );
            r.write("design.json", &design);
            let cache = early["cache_dir"].as_str().unwrap();
            let cached = || {
                r.ok(
                    module,
                    &[
                        "fragment-design",
                        "check",
                        "--design-file",
                        "design.json",
                        "--cache-dir",
                        cache,
                    ],
                )
            };
            let cold = cached();
            let count = cold["checked_expression_count"].as_u64().unwrap();
            assert!(count > 0);
            let warm = cached();
            assert_eq!(warm["checked_expression_count"], 0);
            assert_eq!(warm["reused_expression_count"], count);
            assert_eq!(warm["status"], cold["status"]);
            let item = fs::read_dir(cache).unwrap().next().unwrap().unwrap().path();
            for bad in ["corrupt", "null", "{}", "[]"] {
                fs::write(&item, bad).unwrap();
                let repaired = cached();
                assert_eq!(repaired["checked_expression_count"], 1);
                assert_eq!(repaired["reused_expression_count"], count - 1);
            }
            let gate = design["gates"][0].as_str().unwrap();
            let good = r.read(gate);
            let mut bad = good.clone();
            bad["gate"]["passExpression"]["source"] = json!("1");
            r.write(gate, &bad);
            let invalid = cached();
            assert_eq!(invalid["status"], "invalid");
            assert!(invalid["error_count"].as_u64().unwrap() > 0);
            assert_eq!(invalid["checked_expression_count"], 1);
            r.write(gate, &good);
            let out = r.ok(
                module,
                &[
                    "fragment-design",
                    "build",
                    "--design-file",
                    "design.json",
                    "--audit-output",
                    "audit",
                ],
            );
            let path = std::path::Path::new(out["candidate_file"].as_str().unwrap());
            assert_eq!(
                path.file_name().unwrap(),
                if owned {
                    "sample-skill--candidate.json"
                } else {
                    "candidate.json"
                }
            );
            assert_eq!(r.read(path.to_str().unwrap()), w);
        }
    }
}

#[test]
fn fragment_start_refuses_an_unproduced_gate_before_caching() {
    for variant in ["orphan", "missing", "wrong-path", "expr"] {
        let r = Root::new();
        let mut w = export(&r, "skill");
        w["validation"]["gates"]["gate.final"]["requiredOutputFamilies"] =
            json!(["completion_manifest"]);
        let tid = if variant == "expr" {
            "transition.check"
        } else {
            "transition.artifact_emit"
        };
        if variant != "orphan" {
            w["nodes"][tid]["satisfiesGateIds"] = json!(["gate.final"]);
        }
        if variant == "wrong-path" {
            w["nodes"][tid]["outputPath"] = json!("objective");
        }
        if variant == "expr" {
            w["nodes"][tid]["command"] = json!({"name":"echo","parameters":{"outputBindings":{"completion_manifest":"yes"}}});
        }
        r.write(TEMPLATE, &w);
        r.write("scope.json", &json!([{"kind":"gate","owner":"gate.final"}]));
        let out = r.run(
            "skill",
            &[
                "fragment-design",
                "start",
                "--workflow-file",
                TEMPLATE,
                "--scope-file",
                "scope.json",
            ],
            2,
        );
        let message = String::from_utf8_lossy(&out.stdout);
        assert!(
            message.contains("Dataflow validation failed")
                && message.contains("completion_manifest"),
            "{variant}: {message}"
        );
        assert_eq!(r.read(TEMPLATE), w);
    }
}
