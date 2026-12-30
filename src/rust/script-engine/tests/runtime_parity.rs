//! Native apphost regression cases for workflow persistence and admission.
//! Every case owns its output root, including event and audit projections.
use serde_json::{Value as V, json};
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Run(PathBuf);
impl Drop for Run {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Run {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "loom-execution-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn write(&self, name: &str, value: &V) {
        fs::write(self.0.join(name), value.to_string()).unwrap()
    }
    fn read(&self, name: &str) -> V {
        serde_json::from_slice(&fs::read(self.0.join(name)).unwrap()).unwrap()
    }
    fn cmd(&self, module: &str, cmd: &str) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_loom"));
        c.env("LOOM_NO_COMPAT_HINT", "1");
        c.current_dir(&self.0)
            .env("TMPDIR", &self.0)
            .env("TEMP", &self.0)
            .env("TMP", &self.0)
            .args([module, cmd, "--workflow-file"])
            .arg(self.0.join("w.json"));
        c
    }
    fn graph(&self, external: bool) -> V {
        let version: V = serde_json::from_slice(
            &Command::new(env!("CARGO_BIN_EXE_loom"))
                .env("LOOM_NO_COMPAT_HINT", "1")
                .arg("--version")
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap();
        let mut t = json!({"id":"transition.noop","name":"Advance","$kind":"expr","guardExpression":{"source":"return (true) == true"},"passExpression":{"source":"return (true) == true"},"targetNodeId":"done"});
        if external {
            t["$kind"] = json!("command");
            t["stepKind"] = json!("waitResume");
            t["outputPath"] = json!("topic");
            t["command"] = json!({"kind":"tool","name":"external","parameters":{"resumeOutputKey":"result","projectionMode":"canonical"}});
        }
        json!({"instanceId":"original","runtimeBinding":"rust-so","runtimeVersion":version["version"],
   "caseId":"execution","runId":"run-1","version":0,"status":"readyToStart","startNodeId":"state.start","currentNodeId":"state.start","endNodeId":"done",
   "expressionBinding":{"language":"lua","languageVersion":"5.4","contractId":"loom.expression.lua","contractVersion":"1"},
   "context":{},"history":[],"activeWaitGroups":[],"fanoutCancellationSignals":[],
   "nodes":{"state.start":{"$kind":"state","name":"Start","id":"state.start","groups":[{"id":"group","strategy":"firstPass","transitionIds":["transition.noop"]}]},
            "transition.noop":t,"done":{"$kind":"state","name":"Finished","id":"done","groups":[]}}})
    }
    fn failed(&self) -> V {
        let mut w = self.graph(false);
        w["status"] = json!("failed");
        w["history"] =
            json!([{"nodeType":"transition","nodeId":"transition.noop","status":"failed"}]);
        w
    }
    fn attach(&self, w: &mut V) {
        self.write("contract.json",&json!({"context_fields":{"schemaVersion":"loom.context-fields.v1","fields":[
    {"path":"topic","type":"string","nullable":false,"owner":"caller","description":"Topic"},
    {"path":"review","type":"object","nullable":false,"owner":"caller","description":"Review"},
    {"path":"review.approved","type":"boolean","nullable":false,"owner":"caller","description":"Approval"}
  ]}}));
        w["contractBinding"] =
            json!({"assetRootPath":self.0,"path":"contract.json","format":"json"});
    }
    fn resume(&self) -> Command {
        let mut c = self.cmd("skill", "resume");
        c.arg("--result-file").arg(self.0.join("r.json"));
        c
    }
}
fn payload(out: Output, code: i32) -> V {
    let stdout = String::from_utf8(out.stdout).unwrap();
    assert_eq!(
        out.status.code(),
        Some(code),
        "{stdout} {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let line = stdout
        .lines()
        .rev()
        .find(|s| s.starts_with('{'))
        .unwrap_or_else(|| panic!("{stdout}"));
    let frame: V = serde_json::from_str(line).unwrap();
    frame["payload"].clone()
}
fn flags(p: &V, resume: bool, fresh: bool) {
    assert_eq!(p["can_resume"], resume, "{p}");
    assert_eq!(p["fresh_instance_required"], fresh, "{p}");
}
#[test]
fn concurrent_failure_recovery_commits_exactly_once() {
    let run = Run::new();
    run.write("w.json", &run.failed());
    run.write(
        "r.json",
        &json!({"transition_id":"transition.noop","payload":{}}),
    );
    flags(
        &payload(run.cmd("skill", "status").output().unwrap(), 0),
        true,
        false,
    );
    let mut exits = std::thread::scope(|s| {
        let run = &run;
        let a = s.spawn(move || run.resume().output().unwrap().status.code().unwrap());
        let b = s.spawn(move || run.resume().output().unwrap().status.code().unwrap());
        [a.join().unwrap(), b.join().unwrap()]
    });
    exits.sort();
    assert_eq!(exits, [0, 2]);
    let w = run.read("w.json");
    assert_eq!(w["status"], "succeeded");
    let history = w["history"].as_array().unwrap();
    assert_eq!(
        history.iter().filter(|e| e["status"] == "failed").count(),
        1
    );
    assert_eq!(
        history
            .iter()
            .filter(|e| e["nodeId"] == "state.start"
                && e["message"]
                    .as_str()
                    .is_some_and(|m| m.contains("Recovered from failed transition")))
            .count(),
        1
    );
    let lines = fs::read_to_string(run.0.join("w.json.events.jsonl")).unwrap();
    assert_eq!(lines.matches("Recovered from failed transition").count(), 1);
    assert!(
        lines.contains("\"nodeId\":\"transition.noop\"") && lines.contains("\"status\":\"failed\"")
    );
    flags(
        &payload(run.cmd("skill", "status").output().unwrap(), 0),
        false,
        true,
    );
}
#[test]
fn failed_status_and_resume_use_the_same_ownership_check() {
    for invalid in ["history", "owner", "transition", "requested"] {
        let run = Run::new();
        let mut w = run.failed();
        match invalid {
            "history" => w["history"] = json!([]),
            "owner" => w["currentNodeId"] = json!("done"),
            "transition" => w["history"][0]["nodeId"] = json!("group"),
            _ => {}
        }
        run.write("w.json", &w);
        run.write("r.json", &json!({"transition_id":"wrong","payload":{}}));
        let recoverable = invalid == "requested";
        flags(
            &payload(run.cmd("skill", "status").output().unwrap(), 0),
            recoverable,
            !recoverable,
        );
        flags(
            &payload(run.resume().output().unwrap(), 2),
            recoverable,
            !recoverable,
        );
        assert_eq!(run.read("w.json"), w);
        assert!(!run.0.join("w.json.events.jsonl").exists());
    }
}
#[test]
fn run_replaces_sidecar_identity_and_repairs_tampered_records() {
    let run = Run::new();
    run.write("w.json", &run.graph(true));
    payload(run.cmd("skill", "run").output().unwrap(), 3);
    let meta = "w.json.events.jsonl.meta.json";
    let side = run.0.join("w.json.events.jsonl");
    assert_eq!(run.read(meta)["instance_id"], "original");
    let original = fs::read(&side).unwrap();
    for injected in ["{\"tampered\":true}\n", "[]\n", "{", ""] {
        fs::write(&side, injected).unwrap();
        payload(run.cmd("skill", "run").output().unwrap(), 3);
        assert_eq!(fs::read(&side).unwrap(), original);
    }
    let mut w = run.read("w.json");
    w["instanceId"] = json!("replacement");
    run.write("w.json", &w);
    payload(run.cmd("skill", "run").output().unwrap(), 3);
    assert_eq!(run.read(meta)["instance_id"], "replacement");
}
#[test]
fn status_and_run_preserve_terminal_lifecycle_and_ao_sessionless_mode() {
    let run = Run::new();
    let w = run.graph(false);
    let failure = payload(run.cmd("agent", "status").output().unwrap(), 2);
    assert_eq!(failure["status"], "failed");
    for module in ["skill", "agent"] {
        let mut current = w.clone();
        current["runtimeBinding"] = json!(if module == "agent" {
            "rust-ao"
        } else {
            "rust-so"
        });
        run.write("w.json", &current);
        let terminal = payload(run.cmd(module, "run").output().unwrap(), 0);
        if module == "skill" {
            flags(&terminal, false, true);
            flags(
                &payload(run.cmd(module, "status").output().unwrap(), 0),
                false,
                true,
            );
        } else {
            assert!(terminal["session_id"].is_null());
        }
        let saved = run.read("w.json");
        assert_eq!(saved["status"], "succeeded");
        assert_eq!(saved["currentNodeId"], "done");
    }
}
#[test]
fn invalid_context_deltas_are_rejected_before_workflow_or_event_mutation() {
    for delta in [
        json!({"unknown":true}),
        json!({"topic":1}),
        json!({"review":{"extra":true}}),
        json!({"review.approved":"yes"}),
        json!({"review.approved":false,"review":{"approved":true}}),
    ] {
        let run = Run::new();
        let mut w = run.graph(true);
        run.attach(&mut w);
        run.write("w.json", &w);
        run.write("delta.json", &delta);
        let original = fs::read(run.0.join("w.json")).unwrap();
        payload(
            run.cmd("skill", "run")
                .arg("--context-file")
                .arg(run.0.join("delta.json"))
                .output()
                .unwrap(),
            2,
        );
        assert_eq!(fs::read(run.0.join("w.json")).unwrap(), original);
        assert!(!run.0.join("w.json.events.jsonl").exists());
    }
}
#[test]
fn projection_admission_preserves_wait_on_bad_result_and_accepts_new_process() {
    let run = Run::new();
    let mut w = run.graph(true);
    run.attach(&mut w);
    run.write("w.json", &w);
    let boundary = payload(run.cmd("skill", "run").output().unwrap(), 3);
    flags(&boundary, true, false);
    assert_eq!(boundary["instance_id"], "original");
    assert!(
        boundary["context_fields"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f["path"] == "topic" && f["type"] == "string")
    );
    let before = run.read("w.json");
    let events = fs::read(run.0.join("w.json.events.jsonl")).unwrap();
    for r in [
        json!({"transition_id":"wrong","payload":{"result":"x"}}),
        json!({"transition_id":"transition.noop","payload":{"result":false}}),
        json!({"transition_id":"transition.noop","payload":{"result":"ok","review":{"approved":1}}}),
    ] {
        run.write("r.json", &r);
        let p = payload(run.resume().output().unwrap(), 2);
        flags(&p, true, false);
        assert_eq!(run.read("w.json"), before);
        assert_eq!(fs::read(run.0.join("w.json.events.jsonl")).unwrap(), events);
    }
    run.write("r.json",&json!({"transition_id":"transition.noop","payload":{"result":"approved","unexpected":"filtered"}}));
    let done = payload(run.resume().output().unwrap(), 0);
    flags(&done, false, true);
    assert_eq!(run.read("w.json")["context"], json!({"topic":"approved"}));
    assert_eq!(
        done["context_field_warnings"],
        json!(["Filtered undeclared resume payload field 'unexpected'."])
    );
}

#[test]
fn ao_and_so_report_each_invalid_strategy_route_and_legacy_marker() {
    for module in ["agent", "skill"] {
        let run = Run::new();
        let mut base = run.graph(true);
        if module == "agent" {
            base["runtimeBinding"] = json!("rust-ao");
        }
        for (case, expected) in [
            (
                "foreign-join",
                vec!["non-aggregation strategy", "joinTargetStateId"],
            ),
            ("whenAllPass", vec!["requires joinTargetStateId"]),
            ("whenExpression", vec!["requires joinTargetStateId"]),
            (
                "legacy",
                vec![
                    "firstResponse",
                    "whenAnyResponse",
                    "succeedExpression",
                    "passExpression",
                ],
            ),
            ("mixed", vec!["legacy succeedExpression", "passExpression"]),
            ("bad-expression", vec!["group passExpression", "maxRetries"]),
            ("bad-route", vec!["noPassTargetStateId", "maxRetries"]),
            ("pointer", vec!["invalid JSON Pointer escape", "~2~0value"]),
            ("fallback", vec!["timeoutTargetStateId", "missing"]),
            ("userInput", vec!["userInput/version"]),
        ] {
            let mut w = base.clone();
            let mut g = w["nodes"]["state.start"]["groups"][0].clone();
            let tr = &mut w["nodes"]["transition.noop"];
            match case {
                "foreign-join" => g["joinTargetStateId"] = json!("done"),
                "whenAllPass" | "whenExpression" => g["strategy"] = json!(case),
                "legacy" | "mixed" => {
                    tr["succeedExpression"] = tr["passExpression"].clone();
                    if case == "legacy" {
                        g["strategy"] = json!("firstResponse");
                        tr.as_object_mut().unwrap().remove("passExpression");
                    }
                }
                "bad-expression" => {
                    g["strategy"] = json!("whenExpression");
                    g["joinTargetStateId"] = json!("done");
                    g["passExpression"] = json!({"source":"return (true and"});
                    tr["maxRetries"] = json!(-1);
                }
                "bad-route" => {
                    g["noPassTargetStateId"] = json!("missing");
                    tr["maxRetries"] = json!(-1);
                }
                "pointer" => tr["contractRefs"] = json!(["/rules/~2~0value"]),
                "fallback" => {
                    g["strategy"] = json!("whenAnyResponse");
                    g["timeoutTransition"] = json!({"targetNodeId":"missing"});
                }
                _ => {
                    tr["stepKind"] = json!("askUser");
                    tr["userInput"] = json!({"version":2});
                }
            }
            w["nodes"]["state.start"]["groups"][0] = g;
            run.write("w.json", &w);
            let p = payload(run.cmd(module, "compile").output().unwrap(), 2);
            let message = p.to_string();
            for term in expected {
                assert!(
                    message.contains(term),
                    "{module} {case} missing {term}: {}",
                    p["message"]
                );
            }
            assert_eq!(run.read("w.json"), w);
        }
    }
}
#[test]
fn context_field_metadata_and_filter_warnings_reach_both_hosts() {
    for module in ["skill", "agent"] {
        let run = Run::new();
        let mut w = run.graph(true);
        run.attach(&mut w);
        if module == "agent" {
            w["runtimeBinding"] = json!("rust-ao");
        }
        w["nodes"]["transition.noop"]["passExpression"] =
            json!({"source":"return (ctx:get('topic') == 'approved') == true"});
        run.write("w.json", &w);
        let boundary = payload(run.cmd(module, "run").output().unwrap(), 3);
        let topic = &boundary["context_fields"][0];
        assert_eq!(topic["path"], "topic");
        assert_eq!(topic["consumer_expressions"][0]["read_as"], "string");
        assert_eq!(
            topic["consumer_expressions"][0]["location"],
            "transition:transition.noop/succeedExpression"
        );
        let r = json!({"transition_id":"transition.noop","wait_id":boundary["wait_id"],"payload":{"result":"approved","unlisted":"secret"}});
        run.write("r.json", &r);
        let p = payload(
            run.cmd(module, "resume")
                .arg("--result-file")
                .arg(run.0.join("r.json"))
                .output()
                .unwrap(),
            0,
        );
        assert_eq!(
            p["context_field_warnings"][0],
            "Filtered undeclared resume payload field 'unlisted'."
        );
        assert_eq!(run.read("w.json")["context"], json!({"topic":"approved"}));
    }
}
#[test]
fn invalid_catalog_reads_and_projection_literals_fail_before_mutation() {
    for module in ["agent", "skill"] {
        let run = Run::new();
        let mut w = run.graph(true);
        run.attach(&mut w);
        if module == "agent" {
            w["runtimeBinding"] = json!("rust-ao");
        }
        for entry in ["guardExpression", "passExpression", "context", "literal"] {
            let mut broken = w.clone();
            let tr = &mut broken["nodes"]["transition.noop"];
            match entry {
                "context" => broken["context"]["topic"] = json!(false),
                "literal" => tr["command"]["parameters"]["outputBindings"] = json!({"topic":true}),
                _ => tr[entry] = json!({"source":"return (ctx:get('topic') == true) == true"}),
            }
            run.write("w.json", &broken);
            for cmd in ["compile", "run"] {
                let p = payload(run.cmd(module, cmd).output().unwrap(), 2);
                let t = p.to_string();
                assert!(
                    t.contains("topic") || t.contains("TYPE_MISMATCH"),
                    "{module} {entry} {cmd} {}",
                    p["message"]
                );
                assert_eq!(run.read("w.json"), broken);
                assert!(!run.0.join("w.json.events.jsonl").exists());
            }
        }
        run.write("w.json", &w);
        payload(run.cmd(module, "run").output().unwrap(), 3);
        let mut before = run.read("w.json");
        before["nodes"]["transition.noop"]["passExpression"] =
            json!({"source":"return (ctx:get('topic') == true) == true"});
        run.write("w.json", &before);
        run.write(
            "r.json",
            &json!({"transition_id":"transition.noop","payload":{"result":"ok"}}),
        );
        payload(
            run.cmd(module, "resume")
                .arg("--result-file")
                .arg(run.0.join("r.json"))
                .output()
                .unwrap(),
            2,
        );
        assert_eq!(run.read("w.json"), before);
    }
}
#[test]
fn skill_ls_reports_the_requested_directory() {
    let run = Run::new();
    fs::write(run.0.join("expected.txt"), "directory fixture").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_loom"))
        .env("LOOM_NO_COMPAT_HINT", "1")
        .args(["skill", "ls"])
        .arg(&run.0)
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(String::from_utf8_lossy(&out.stdout).contains("expected.txt"));
}

#[test]
fn persisted_fanouts_reject_overlap_and_preserve_branch_isolation() {
    for module in ["agent", "skill"] {
        for strategy in [
            "whenAnyResponse",
            "whenAnyPass",
            "whenAllPass",
            "whenExpression",
        ] {
            let run = Run::new();
            let mut w = run.graph(true);
            if module == "agent" {
                w["runtimeBinding"] = json!("rust-ao");
            }
            let mut g = json!({"id":"fanout","strategy":strategy,"transitionIds":["transition.noop","second"],"errorHandlingTargetStateId":"done"});
            if matches!(strategy, "whenExpression" | "whenAllPass") {
                g["joinTargetStateId"] = json!("done");
            }
            if strategy != "whenAnyResponse" {
                g["noPassTargetStateId"] = json!("done");
            }
            if strategy == "whenExpression" {
                g["passExpression"] = json!({"source":"return (true) == true"});
            }
            w["nodes"]["state.start"]["groups"][0] = g;
            w["nodes"]["transition.noop"]["maxRetries"] = json!(0);
            w["nodes"]["second"] = w["nodes"]["transition.noop"].clone();
            w["nodes"]["second"]["id"] = json!("second");
            if strategy != "whenAnyResponse" {
                run.write("w.json", &w);
                let p = payload(run.cmd(module, "compile").output().unwrap(), 2);
                assert!(p.to_string().contains("overlapping output projections"));
                assert_eq!(run.read("w.json"), w);
                w["nodes"]["second"]["outputPath"] = json!("winning");
            }
            for invalid in ["refs", "synchronous"] {
                let mut invalid_w = w.clone();
                let tr = &mut invalid_w["nodes"]["second"];
                if invalid == "refs" {
                    tr["contractRefs"] = json!(["/rules"]);
                    run.attach(&mut invalid_w);
                } else {
                    tr["stepKind"] = json!("stateUpdate");
                    tr["command"] = json!({"kind":"nativeCode","name":"state.update","parameters":{"updates":{"ok":true}}});
                }
                run.write("w.json", &invalid_w);
                let p = payload(run.cmd(module, "compile").output().unwrap(), 2);
                assert!(p.to_string().contains("fan-out"), "{}", p["message"]);
                assert_eq!(run.read("w.json"), invalid_w);
            }
            if strategy == "whenAllPass" {
                w["nodes"]["transition.noop"]["passExpression"]["source"] =
                    json!("return (false) == true");
            }
            run.write("w.json", &w);
            let pending = payload(run.cmd(module, "run").output().unwrap(), 3);
            assert_eq!(pending["pending_waits"].as_array().unwrap().len(), 2);
            let mut first = json!({"transition_id":"transition.noop","wait_id":pending["pending_waits"][0]["wait_id"],"payload":{"result":"first"}});
            let second = json!({"transition_id":"second","wait_id":pending["pending_waits"][1]["wait_id"],"payload":{"result":"second"}});
            let send = |result: &V, exit| {
                run.write("r.json", result);
                payload(
                    run.cmd(module, "resume")
                        .arg("--result-file")
                        .arg(run.0.join("r.json"))
                        .output()
                        .unwrap(),
                    exit,
                )
            };
            if matches!(strategy, "whenAnyResponse" | "whenExpression") {
                let done = send(&second, 0);
                let signal = &done["fanout_cancellation_signals"][0];
                assert_eq!(signal["transitionId"], "transition.noop");
                assert_eq!(signal["reason"], "fanout_completed");
                let terminal = run.read("w.json");
                send(&first, 0);
                assert_eq!(run.read("w.json"), terminal);
            } else {
                if strategy == "whenAnyPass" {
                    first["execution_error"] = json!("first failed");
                    first["payload"] = V::Null;
                }
                send(&first, 3);
                assert_eq!(run.read("w.json")["context"], json!({}));
                send(&second, 0);
            }
            let final_state = run.read("w.json");
            assert_eq!(final_state["status"], "succeeded");
            assert_eq!(
                final_state["context"][if strategy == "whenAnyResponse" {
                    "topic"
                } else {
                    "winning"
                }],
                "second"
            );
        }
    }
}
#[test]
fn dispatch_loads_current_contract_and_rejects_unresolved_fragments_atomically() {
    for module in ["skill", "agent"] {
        let run = Run::new();
        let mut w = run.graph(true);
        run.attach(&mut w);
        if module == "agent" {
            w["runtimeBinding"] = json!("rust-ao");
        }
        let mut doc = run.read("contract.json");
        doc["name"] = json!("rules");
        doc["inputs"] = json!({});
        doc["outputs"] = json!({});
        doc["default_assumptions"] = json!({});
        doc["rules"] = json!({"required":true});
        run.write("contract.json", &doc);
        w["context"]["contract_context"] = json!({"old":"retain"});
        let tr = &mut w["nodes"]["transition.noop"];
        tr["contractRefs"] = json!(["/missing"]);
        run.write("w.json", &w);
        payload(run.cmd(module, "run").output().unwrap(), 2);
        assert_eq!(run.read("w.json"), w);
        w["nodes"]["transition.noop"]["contractRefs"] = json!(["/rules"]);
        run.write("w.json", &w);
        payload(run.cmd(module, "run").output().unwrap(), 3);
        let saved = run.read("w.json");
        let key = if module == "agent" {
            "ao_runtime.contract_read"
        } else {
            "loom_runtime.contract_read"
        };
        assert_eq!(
            saved["context"]["contract_context"]["fragments"]["/rules"]["required"],
            true
        );
        assert!(
            saved["context"][key]["path"]
                .as_str()
                .unwrap()
                .ends_with("contract.json")
        );
    }
}

fn assert_rendered(p: &V, status: &str) {
    assert!(
        p["workflow_location_summary"]
            .as_str()
            .unwrap()
            .contains(&format!("SO workflow is {status}"))
    );
    for name in [
        "workflow.mermaid.md",
        "workflow.html",
        "workflow.analysis.json",
    ] {
        assert!(
            p["must_show_to_user_files"]
                .as_array()
                .unwrap()
                .iter()
                .any(|u| u.as_str().unwrap().ends_with(name)),
            "{p}"
        );
    }
}
#[test]
fn skill_source_trees_reject_mutation_before_sidecars_and_allow_compilation() {
    for module in ["skill", "agent"] {
        let run = Run::new();
        let mut w = run.graph(true);
        if module == "agent" {
            w["runtimeBinding"] = json!("rust-ao");
        }
        let dir = run.0.join("owner/assets/so-workflow");
        fs::create_dir_all(&dir).unwrap();
        fs::write(run.0.join("owner/SKILL.md"), "Skill").unwrap();
        let file = dir.join("workflow.current.json");
        fs::write(&file, w.to_string()).unwrap();
        for op in ["run", "resume", "compile", "status"] {
            let mut c = Command::new(env!("CARGO_BIN_EXE_loom"));
            c.env("LOOM_NO_COMPAT_HINT", "1");
            c.current_dir(&run.0)
                .env("TMPDIR", &run.0)
                .env("TEMP", &run.0)
                .env("TMP", &run.0)
                .args([module, op, "--workflow-file"])
                .arg(&file);
            if op == "resume" {
                run.write("r.json", &json!({}));
                c.arg("--result-file").arg(run.0.join("r.json"));
            }
            if op == "compile" {
                c.arg("--audit-output").arg(run.0.join("compile"));
            }
            let out = c.output().unwrap();
            if matches!(op, "run" | "resume") {
                let p = payload(out, 2);
                let msg = p["message"].as_str().unwrap();
                assert!(
                    msg.contains("--workflow-file") && msg.contains("skill-owned directory"),
                    "{msg}"
                );
            } else {
                assert!(
                    out.status.success(),
                    "{}",
                    String::from_utf8_lossy(&out.stdout)
                );
            }
            assert_eq!(fs::read_to_string(&file).unwrap(), w.to_string());
            assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        }
    }
}
#[cfg(unix)]
#[test]
fn skill_source_tree_protection_checks_both_symlink_locations() {
    for source_inside in [true, false] {
        let run = Run::new();
        let skill = run.0.join("skill");
        fs::create_dir(&skill).unwrap();
        fs::write(skill.join("SKILL.md"), "Skill").unwrap();
        let external = run.0.join("outside.json");
        let inside = skill.join("source.json");
        let (source, target) = if source_inside {
            (&inside, &external)
        } else {
            (&external, &inside)
        };
        fs::write(source, run.graph(false).to_string()).unwrap();
        std::os::unix::fs::symlink(source, target).unwrap();
        let p = payload(
            Command::new(env!("CARGO_BIN_EXE_loom"))
                .env("LOOM_NO_COMPAT_HINT", "1")
                .current_dir(&run.0)
                .args(["skill", "run", "--workflow-file"])
                .arg(target)
                .output()
                .unwrap(),
            2,
        );
        assert!(
            p["message"]
                .as_str()
                .unwrap()
                .contains("skill-owned directory")
        );
        assert!(target.is_symlink());
        assert!(!target.with_extension("json.lock").exists());
    }
}
#[test]
fn no_eligible_transition_emits_only_a_blocked_boundary_with_rendered_paths() {
    let run = Run::new();
    let mut w = run.graph(false);
    w["nodes"]["transition.noop"]["guardExpression"]["source"] = json!("return (false) == true");
    run.write("w.json", &w);
    let out = run.cmd("skill", "run").output().unwrap();
    assert!(out.stderr.is_empty());
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        stdout.contains("<so_property>")
            && stdout.contains("\"type\":\"boundary\"")
            && !stdout.contains("\"type\":\"result\""),
        "{stdout}"
    );
    let p = payload(out, 3);
    assert_eq!(p["status"], "blocked");
    assert_rendered(&p, "blocked");
    assert_eq!(run.read("w.json")["status"], "blocked");
    let events = fs::read_to_string(run.0.join("w.json.events.jsonl")).unwrap();
    assert!(events.contains("state.start") && events.contains("Start"));
}
#[test]
fn missing_transition_in_result_preserves_the_two_source_urls_and_error_location() {
    let run = Run::new();
    let w = run.graph(true);
    run.write("w.json", &w);
    run.write(
        "r.json",
        &json!({"correlation_key":"abc","payload":{"review":{"approved":true}}}),
    );
    let out = run.resume().output().unwrap();
    assert!(String::from_utf8_lossy(&out.stdout).contains("\"type\":\"error\""));
    let p = payload(out, 2);
    assert_eq!(p["workflow_file"], json!(run.0.join("w.json")));
    assert_eq!(
        p["event_log_file"],
        json!(run.0.join("w.json.events.jsonl"))
    );
    assert_eq!(p["status"], "failed");
    assert!(
        p["workflow_location_summary"]
            .as_str()
            .unwrap()
            .contains("resume")
    );
    for name in ["w.json", "r.json"] {
        assert!(
            p["must_show_to_user_files"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(V::as_str)
                .any(|url| url.starts_with("file:") && url.ends_with(name)),
            "{p}"
        );
    }
    assert_eq!(run.read("w.json"), w);
}
#[test]
fn self_loop_fails_at_step_budget_without_persisting_partial_success() {
    let run = Run::new();
    let mut w = run.graph(false);
    w["nodes"]["transition.noop"]["targetNodeId"] = json!("state.start");
    run.write("w.json", &w);
    let p = payload(run.cmd("skill", "run").output().unwrap(), 2);
    assert!(
        p["message"]
            .as_str()
            .unwrap()
            .contains("Execution step budget exceeded."),
        "{p}"
    );
    assert_eq!(run.read("w.json"), w);
}
#[test]
fn blocked_boundary_without_memory_hints_omits_whole_context() {
    let run = Run::new();
    let w = run.graph(true);
    run.write("w.json", &w);
    run.write("delta.json",&json!({"request_kind":"apiToken-secret","mode":"largeBlob-secret","review":{"approved":true}}));
    let out = run
        .cmd("skill", "run")
        .arg("--context-file")
        .arg(run.0.join("delta.json"))
        .output()
        .unwrap();
    let body = String::from_utf8_lossy(&out.stdout);
    assert!(
        !body.contains("apiToken") && !body.contains("largeBlob"),
        "{body}"
    );
    let p = payload(out, 3);
    assert_eq!(p["memory_for_next_step"], json!({}));
    assert_eq!(
        run.read("w.json")["context"]["request_kind"],
        "apiToken-secret"
    );
}
#[test]
fn run_replaces_a_preexisting_foreign_event_log_on_first_tick() {
    let run = Run::new();
    run.write("w.json", &run.graph(true));
    let path = run.0.join("w.json.events.jsonl");
    fs::write(
        &path,
        "{\"nodeId\":\"stale-instance\",\"nodeType\":\"state\",\"status\":\"started\"}\n",
    )
    .unwrap();
    payload(run.cmd("skill", "run").output().unwrap(), 3);
    let log = fs::read_to_string(path).unwrap();
    assert!(!log.contains("stale-instance"));
    assert!(log.contains("state.start"));
}
#[test]
fn cancellation_wait_identity_and_late_policy_survive_cli_status() {
    let run = Run::new();
    let mut w = run.graph(true);
    w["fanoutCancellationSignals"] = json!([{"instanceId":"original","groupId":"group.parallel","transitionId":"transition.slow","waitId":"wait-cancelled","lateResultsIgnored":true,"reason":"fanout_completed"}]);
    run.write("w.json", &w);
    let p = payload(run.cmd("skill", "status").output().unwrap(), 0);
    assert_eq!(
        p["fanout_cancellation_signals"],
        w["fanoutCancellationSignals"]
    );
}

#[test]
fn nested_context_file_supplies_a_typed_dotted_predicate() {
    let run = Run::new();
    let mut w = run.graph(false);
    run.attach(&mut w);
    w["nodes"]["transition.noop"]["passExpression"]["source"] =
        json!(r#"return (ctx:get("review.approved")) == true"#);
    run.write("w.json", &w);
    run.write("delta.json", &json!({"review":{"approved":true}}));
    let out = run
        .cmd("skill", "run")
        .arg("--context-file")
        .arg(run.0.join("delta.json"))
        .output()
        .unwrap();
    let p = payload(out, 0);
    assert_eq!(p["status"], "completed");
    assert_eq!(run.read("w.json")["context"]["review"]["approved"], true);
}
#[test]
fn snake_case_nested_result_reaches_the_declared_consumer_with_filtered_warnings() {
    let run = Run::new();
    let mut w = run.graph(true);
    run.attach(&mut w);
    run.write("contract.json",&json!({"context_fields":{"fields":[{"path":"review.approved","type":"boolean","nullable":false,"owner":"user","description":"Choose","suggested_values":[{"value":true},{"value":false}]}]}}));
    let t = &mut w["nodes"]["transition.noop"];
    t["targetNodeId"] = json!("review");
    t["outputPath"] = json!("review.approved");
    t["command"]["parameters"] = json!({"projectionMode":"canonical","resumeOutputKey":"review.approved","requiredInputs":["review.approved"]});
    w["nodes"]["review"] = json!({"$kind":"state","id":"review","name":"Review","groups":[{"id":"check","strategy":"firstPass","transitionIds":["transition.check"]}]});
    w["nodes"]["transition.check"] = json!({"$kind":"expr","id":"transition.check","name":"Check","guardExpression":{"source":"return (true) == true"},"passExpression":{"source":r#"return (ctx:get("review.approved")) == true"#},"targetNodeId":"done"});
    run.write("w.json", &w);
    let blocked = payload(run.cmd("skill", "run").output().unwrap(), 3);
    let fields = blocked["context_fields"].as_array().unwrap();
    assert_eq!(fields.len(), 1);
    let f = &fields[0];
    assert_eq!(f["path"], "review.approved");
    assert_eq!(f["type"], "boolean");
    assert_eq!(f["owner"], "user");
    assert_eq!(f["suggested_values"].as_array().unwrap().len(), 2);
    assert!(
        f["consumer_expressions"]
            .to_string()
            .contains("transition.check"),
        "{f}"
    );
    assert!(
        f["host_decision_guidance"]
            .as_str()
            .unwrap()
            .to_lowercase()
            .contains("user")
    );
    run.write("r.json",&json!({"transition_id":"transition.noop","correlation_key":null,"payload":{"review":{"approved":true},"unexpected":"filtered"}}));
    let p = payload(run.resume().output().unwrap(), 0);
    assert_eq!(p["status"], "completed");
    assert_rendered(&p, "completed");
    assert_eq!(
        p["context_field_warnings"],
        json!(["Filtered undeclared resume payload field 'unexpected'."])
    );
    assert_eq!(
        run.read("w.json")["context"],
        json!({"review":{"approved":true}})
    );
}
#[test]
fn plan_cross_process_replay_preserves_history_version_and_sibling_runtime_fields() {
    let run = Run::new();
    let mut w = run.graph(true);
    run.attach(&mut w);
    run.write("contract.json",&json!({"context_fields":{"fields":[
 {"path":"plan","type":"object","owner":"runtime","nullable":false},
 {"path":"plan.stamp","type":"string","owner":"runtime","nullable":false},
 {"path":"plan.answer","type":"string","owner":"agent","nullable":false},
 {"path":"plan.consumed_result_ids","type":"array","itemType":"string","owner":"runtime","nullable":false},
 {"path":"objective","type":"string","owner":"caller","nullable":false}]}}));
    let t = &mut w["nodes"]["transition.noop"];
    t["stepKind"] = json!("plan");
    t.as_object_mut().unwrap().remove("outputPath");
    t["command"]["parameters"] = json!({});
    t["plan"] = json!({"inputPaths":["objective"],"resultFile":"plan.result.json","requiredEvidence":["plan.evidence"],"weaveBackTargetNodeId":"done"});
    t["passExpression"]["source"] =
        json!(r#"return (ctx:get("plan.answer") == "approved") == true"#);
    w["context"] = json!({"objective":"approve this plan","plan":{"stamp":"keep"}});
    run.write("w.json", &w);
    payload(
        run.cmd("skill", "run")
            .args(["--operation-id", "so-run-op-1"])
            .output()
            .unwrap(),
        3,
    );
    let before = run.read("w.json");
    let mut r = json!({"transition_id":"transition.noop","correlation_key":null,"result_id":"so-plan-result-1","payload":{}});
    for rejected in [
        json!({"stamp":"replace"}),
        json!({"consumed_result_ids":["fake"]}),
        json!({"unknown":true}),
        json!({"answer":false}),
    ] {
        r["payload"]["plan"] = rejected;
        run.write("r.json", &r);
        payload(run.resume().output().unwrap(), 2);
        assert_eq!(run.read("w.json"), before);
    }
    r["payload"]["plan"] = json!({"answer":"approved"});
    run.write("r.json", &r);
    let submit = || {
        payload(
            run.resume()
                .args(["--operation-id", "so-resume-op-1"])
                .output()
                .unwrap(),
            0,
        )
    };
    submit();
    let terminal = run.read("w.json");
    assert_eq!(terminal["status"], "succeeded");
    assert_eq!(
        terminal["context"]["plan"],
        json!({"answer":"approved","stamp":"keep"})
    );
    assert_eq!(
        terminal["context"]["plan.consumed_result_ids"],
        json!(["so-plan-result-1"])
    );
    assert!(terminal["operationLedger"]["so-resume-op-1"].is_object());
    let events = fs::read(run.0.join("w.json.events.jsonl")).unwrap();
    submit();
    assert_eq!(run.read("w.json"), terminal);
    assert_eq!(fs::read(run.0.join("w.json.events.jsonl")).unwrap(), events);
}
#[test]
fn local_state_and_artifact_history_contains_only_applied_evidence() {
    for kind in ["stateUpdate", "artifactEmit"] {
        let run = Run::new();
        let mut w = run.graph(true);
        let artifact = run.0.join("artifact.txt");
        let t = &mut w["nodes"]["transition.noop"];
        t["stepKind"] = json!(kind);
        let expected = if kind == "stateUpdate" {
            t["outputPath"] = json!("result");
            t["command"] = json!({"kind":"nativeCode","name":"state.update","parameters":{"updates":{"result":"updated"}}});
            json!({"result":"updated"})
        } else {
            t["outputPath"] = json!("artifact");
            t["command"] = json!({"kind":"tool","name":"write-file","parameters":{"path":artifact,"content":"artifact content"}});
            json!({"artifact":artifact,"artifact.content":"artifact content"})
        };
        run.write("w.json", &w);
        payload(run.cmd("skill", "run").output().unwrap(), 0);
        let saved = run.read("w.json");
        assert_eq!(saved["status"], "succeeded");
        let changes: Vec<_> = saved["history"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["nodeId"] == "transition.noop" && e["status"] == "succeeded")
            .map(|e| &e["contextChanges"])
            .collect();
        assert_eq!(changes, [&expected]);
        if kind == "stateUpdate" {
            assert_eq!(saved["context"]["result"], "updated");
        } else {
            assert_eq!(fs::read_to_string(artifact).unwrap(), "artifact content");
        }
    }
}

#[test]
fn required_input_reports_the_first_missing_leaf_and_keeps_the_wait() {
    let run = Run::new();
    let mut w = run.graph(true);
    let t = &mut w["nodes"]["transition.noop"];
    t.as_object_mut().unwrap().remove("outputPath");
    t["command"]["parameters"] = json!({"requiredInputs":["review.approved"]});
    run.write("w.json", &w);
    payload(run.cmd("skill", "run").output().unwrap(), 3);
    let waiting = run.read("w.json");
    for invalid in [
        json!({}),
        json!({"review":{}}),
        json!({"review":{"approved":null}}),
    ] {
        run.write(
            "r.json",
            &json!({"transition_id":"transition.noop","payload":invalid}),
        );
        let p = payload(run.resume().output().unwrap(), 2);
        assert!(
            p["message"]
                .as_str()
                .unwrap()
                .contains("missing required inputs")
        );
        assert_eq!(
            p["diagnostic"],
            json!({"code":"MISSING_REQUIRED_INPUT","field":"review.approved","expected":"present","actual":"missing"})
        );
        assert_eq!(run.read("w.json"), waiting);
    }
    run.write(
        "r.json",
        &json!({"transition_id":"transition.noop","payload":{"review":{"approved":false}}}),
    );
    payload(run.resume().output().unwrap(), 0);
}

#[test]
fn skill_start_preflights_reserved_workflow_identity_before_creating_the_instance() {
    let run = Run::new();
    let root = run.0.join("demo-skill");
    let assets = root.join("assets/so-workflow");
    fs::create_dir_all(&assets).unwrap();
    fs::write(root.join("SKILL.md"), "# Demo").unwrap();
    let mut w = run.graph(true);
    w["ownerSkillSlug"] = json!("demo-skill");
    w["validation"] = json!({"reservedRuntimeOwnedFields":["workflow_file","event_log_file"]});
    w["contractBinding"] = json!({"path":"assets/so-workflow/contract.json","assetRootInput":"target_skill_path","format":"json"});
    let fields = ["target_skill_path", "topic"].map(
        |p| json!({"path":p,"type":"string","owner":"caller","description":p,"nullable":false}),
    );
    fs::write(
        assets.join("contract.json"),
        json!({"context_fields":{"schemaVersion":"loom.context-fields.v1","fields":fields}})
            .to_string(),
    )
    .unwrap();
    fs::write(
        assets.join("demo-skill--so-template.lua.json"),
        w.to_string(),
    )
    .unwrap();
    fs::write(assets.join("so-package-lock.json"),json!({"resolved_version":w["runtimeVersion"],"runtime_implementation_selection":{"new_beta_so_workflow":{"template":"assets/so-workflow/demo-skill--so-template.lua.json","runtime_binding":"rust-so"}}}).to_string()).unwrap();
    let workflow = run.0.join("demo-skill--runtime.json");
    let start = || {
        Command::new(env!("CARGO_BIN_EXE_loom"))
            .env("LOOM_NO_COMPAT_HINT", "1")
            .current_dir(&run.0)
            .env("TMPDIR", &run.0)
            .env("TEMP", &run.0)
            .env("TMP", &run.0)
            .args(["skill", "start", "--skill-root"])
            .arg(&root)
            .arg("--workflow-file")
            .arg(&workflow)
            .arg("--context-file")
            .arg(run.0.join("delta.json"))
            .output()
            .unwrap()
    };
    // A valid second skill cannot replace the owner of an input-bound contract.
    let other = run.0.join("another-skill");
    fs::create_dir(&other).unwrap();
    fs::write(other.join("SKILL.md"), "# Another").unwrap();
    for invalid in [
        json!({"target_skill_path":other}),
        json!({"target_skill_path":null}),
        json!({"target_skill_path":"."}),
        json!({"workflow_file":run.0.join("other.json")}),
        json!({"workflow_file":null}),
        json!({"workflow_file":"demo-skill--runtime.json"}),
        json!({"event_log_file":"fake"}),
        json!({"unknown":true}),
        json!({"topic":false}),
    ] {
        run.write("delta.json", &invalid);
        let out = start();
        assert_eq!(out.status.code(), Some(2), "{invalid}");
        assert!(!workflow.exists(), "{invalid}");
        assert!(!workflow.with_extension("json.events.jsonl").exists());
    }
    run.write(
        "delta.json",
        &json!({"workflow_file":workflow,"topic":"safe","target_skill_path":root}),
    );
    payload(start(), 3);
    let saved = run.read("demo-skill--runtime.json");
    assert_eq!(saved["context"]["workflow_file"], json!(workflow));
    assert_eq!(saved["context"]["topic"], "safe");
}
#[test]
fn old_unversioned_metadata_is_opaque_and_does_not_admit_reserved_or_malformed_inputs() {
    for legacy in [false, true] {
        let run = Run::new();
        let mut w = run.graph(true);
        run.attach(&mut w);
        let mut doc = run.read("contract.json");
        if legacy {
            doc["context_fields"]
                .as_object_mut()
                .unwrap()
                .remove("schemaVersion");
        }
        doc["context_fields"]["fields"].as_array_mut().unwrap().push(json!({"path":"run_id","type":"string","owner":"runtime","description":"Identity","nullable":false}));
        run.write("contract.json", &doc);
        w["validation"] = json!({"reservedRuntimeOwnedFields":["audit_artifacts"]});
        run.write("w.json", &w);
        let submit = || {
            run.cmd("skill", "run")
                .arg("--context-file")
                .arg(run.0.join("delta.json"))
                .output()
                .unwrap()
        };
        for invalid in [
            json!({"run_id":"fake"}),
            json!({"audit_artifacts":{}}),
            json!({"topic":1}),
            json!({"review.extra":true}),
        ] {
            run.write("delta.json", &invalid);
            payload(submit(), 2);
            assert_eq!(run.read("w.json"), w);
        }
        let ctx = json!({"mode":"cli","request_kind":"single","target_language":"zh"});
        run.write("delta.json", &ctx);
        payload(submit(), if legacy { 3 } else { 2 });
        let stored = run.read("w.json");
        assert_eq!(stored["context"], if legacy { ctx } else { json!({}) });
    }
}
#[test]
fn output_path_without_resume_key_keeps_declared_children_in_both_catalog_generations() {
    for legacy in [false, true] {
        let run = Run::new();
        let mut w = run.graph(true);
        run.attach(&mut w);
        let mut doc = run.read("contract.json");
        if legacy {
            doc["context_fields"]
                .as_object_mut()
                .unwrap()
                .remove("schemaVersion");
        }
        run.write("contract.json", &doc);
        let t = &mut w["nodes"]["transition.noop"];
        t["command"]["parameters"] = json!({});
        t["outputPath"] = json!("review");
        run.write("w.json", &w);
        payload(run.cmd("skill", "run").output().unwrap(), 3);
        let waiting = run.read("w.json");
        for invalid in [
            json!({"extra":true}),
            json!({"approved":"yes"}),
            json!({"approved":null}),
        ] {
            run.write(
                "r.json",
                &json!({"transition_id":"transition.noop","payload":invalid}),
            );
            payload(run.resume().output().unwrap(), 2);
            assert_eq!(run.read("w.json"), waiting);
        }
        run.write("r.json",&json!({"transition_id":"transition.noop","payload":{"approved":false,"unknown":"ignored"}}));
        let result = payload(run.resume().output().unwrap(), 0);
        assert_eq!(
            run.read("w.json")["context"],
            json!({"review":{"approved":false}})
        );
        assert_eq!(
            result["context_field_warnings"],
            json!(["Filtered undeclared resume payload field 'unknown'."])
        );
    }
}
#[test]
fn blocked_snapshots_recheck_context_and_only_final_results_require_a_fresh_instance() {
    for already_blocked in [false, true] {
        let run = Run::new();
        let mut w = run.graph(false);
        run.attach(&mut w);
        w["context"] = json!({"review":{"approved":false}});
        w["nodes"]["transition.noop"]["guardExpression"] =
            json!({"source":r#"return (ctx:get("review.approved")) == true"#});
        if already_blocked {
            w["status"] = json!("blocked");
        }
        run.write("w.json", &w);
        let p = payload(run.cmd("skill", "run").output().unwrap(), 3);
        flags(&p, false, false);
        assert_eq!(run.read("w.json")["status"], "blocked");
        run.write("delta.json", &json!({"review":{"approved":true}}));
        let out = run
            .cmd("skill", "run")
            .arg("--context-file")
            .arg(run.0.join("delta.json"))
            .output()
            .unwrap();
        let frames: Vec<V> = String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter(|s| s.starts_with('{'))
            .map(|s| serde_json::from_str(s).unwrap())
            .collect();
        assert_eq!(frames.len(), 2, "{frames:?}");
        assert_eq!(frames[0]["type"], "progress");
        flags(&frames[0]["payload"], false, false);
        assert_eq!(frames[1]["type"], "result");
        flags(&frames[1]["payload"], false, true);
        assert_eq!(run.read("w.json")["status"], "succeeded");
    }
}

#[test]
fn cli_run_shows_additional_asks_without_selecting_or_consuming_them() {
    let run = Run::new();
    let mut w = run.graph(true);
    w["status"] = json!("waitingExternal");
    w["nodes"]["transition.noop"]["stepKind"] = json!("toolCall");
    w["nodes"]["transition.noop"]["command"] = json!({"kind":"tool","name":"noop","parameters":{}});
    w["nodes"]["transition.ask"] = json!({"id":"transition.ask","$kind":"command","stepKind":"askUser",
        "guardExpression":{"source":"return (true) == true"},"passExpression":{"source":"return (true) == true"},
        "targetNodeId":"done","command":{"kind":"tool","name":"external","parameters":{"skillHint":"Keep this additional instruction."}}});
    w["nodes"]["state.start"]["groups"][0]["transitionIds"] =
        json!(["transition.noop", "transition.ask"]);
    w["activeWaitGroups"] = json!([
        {"instanceId":"original","concurrencyGroupId":"group","entries":[{"waitId":"first","transitionId":"transition.noop","completed":false}]},
        {"instanceId":"original","concurrencyGroupId":"group","entries":[{"waitId":"second","transitionId":"transition.ask","completed":false}]}
    ]);
    run.write("w.json", &w);
    let p = payload(run.cmd("skill", "run").output().unwrap(), 3);
    assert_eq!(p["current_step_kind"], "ToolCall", "{p}");
    let hint = p["skill_hint"].as_str().unwrap();
    for s in [
        "Additional active AskUser transition 'transition.ask'",
        "Keep this additional instruction.",
        "do not call a blocking user-input tool",
    ] {
        assert!(hint.contains(s), "{hint}");
    }
    let saved = run.read("w.json");
    assert_eq!(saved["activeWaitGroups"], w["activeWaitGroups"]);
    run.write(
        "r.json",
        &json!({"transition_id":"transition.ask","wait_id":"second","payload":{}}),
    );
    payload(run.resume().output().unwrap(), 2);
    assert_eq!(saved, run.read("w.json"));
    for (pointer, value) in [
        ("/instanceId", "foreign"),
        ("/entries/0/transitionId", "transition.noop"),
        ("/entries/0/waitId", "first"),
        ("/concurrencyGroupId", "absent"),
    ] {
        let mut bad = w.clone();
        *bad["activeWaitGroups"][1].pointer_mut(pointer).unwrap() = json!(value);
        run.write("w.json", &bad);
        payload(run.cmd("skill", "run").output().unwrap(), 2);
        assert_eq!(bad, run.read("w.json"));
    }
}

#[test]
fn missing_named_result_precedes_empty_payload_without_consuming_the_boundary() {
    for (key, value, expected) in [
        (
            Some("shared_review_context"),
            json!({}),
            "shared_review_context",
        ),
        (Some("result.path"), json!({}), "result.path"),
        (Some("result.path"), json!({"result":{}}), "result.path"),
        (Some("answer"), json!({"unrelated":true}), "answer"),
        (None, json!({}), "payload"),
    ] {
        let run = Run::new();
        let mut w = run.graph(true);
        w["nodes"]["transition.noop"]["command"]["parameters"] = if let Some(key) = key {
            json!({"resumeOutputKey":key,"projectionMode":"canonical"})
        } else {
            json!({})
        };
        run.write("w.json", &w);
        payload(run.cmd("skill", "run").output().unwrap(), 3);
        let saved = run.read("w.json");
        run.write(
            "r.json",
            &json!({"transition_id":"transition.noop","payload":value}),
        );
        let p = payload(run.resume().output().unwrap(), 2);
        assert_eq!(
            p["diagnostic"],
            json!({"code":"MISSING_REQUIRED_INPUT","field":expected,"expected":"present","actual":"missing"}),
            "{p}"
        );
        assert_eq!(run.read("w.json"), saved);
    }
}

#[test]
fn compile_reports_both_invalid_catalog_data_and_wrong_skill_filename() {
    let run = Run::new();
    let mut w = run.graph(true);
    run.attach(&mut w);
    w["ownerSkillSlug"] = json!("sample-skill");
    for bad in [json!(true), json!(7), json!([]), json!({})] {
        w["context"]["topic"] = bad;
        run.write("w.json", &w);
        let p = payload(run.cmd("skill", "compile").output().unwrap(), 2);
        let message = p["message"].as_str().unwrap();
        assert!(
            message.contains("must begin with") && message.contains("sample-skill--"),
            "{message}"
        );
        assert!(message.contains("topic"), "{message}");
        assert_eq!(run.read("w.json"), w);
    }
}
