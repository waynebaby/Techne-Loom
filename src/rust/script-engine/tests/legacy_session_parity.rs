//! Native AO session boundary, audit and planning contract checks.
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

struct Session {
    root: PathBuf,
    id: String,
    initial: Value,
}
impl Drop for Session {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
fn read(p: impl AsRef<Path>) -> Value {
    serde_json::from_slice(&fs::read(p).unwrap()).unwrap()
}
fn write(p: impl AsRef<Path>, v: &Value) {
    fs::write(p, serde_json::to_vec(v).unwrap()).unwrap()
}
fn object_text<'a>(v: &'a Value, k: &str) -> &'a str {
    v[k].as_str().unwrap_or_else(|| panic!("missing {k}"))
}
fn frame(out: std::process::Output, status: i32) -> Value {
    let stdout = String::from_utf8(out.stdout).unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();
    let frame = stdout
        .lines()
        .rev()
        .find(|s| s.starts_with('{'))
        .map(|s| serde_json::from_str::<Value>(s).unwrap())
        .unwrap_or_else(|| panic!("missing response {stderr}"));
    assert_eq!(
        out.status.code(),
        Some(status),
        "{stderr}, message {}",
        frame["payload"]["message"]
    );
    if frame["type"].is_string() {
        assert!(stdout.contains("<ao_property>"));
        if frame["payload"]["session_id"].is_string() && status == 3 {
            let progress: Value =
                serde_json::from_str(stdout.lines().find(|line| line.starts_with('{')).unwrap())
                    .unwrap();
            assert_eq!(progress["type"], "progress");
            assert_eq!(
                progress["payload"]["workflow_instance_file"],
                frame["payload"]["workflow_instance_file"]
            );
            assert!(progress["payload"]["must_show_to_user_files"].is_array());
            assert!(progress["payload"].get("workflowInstanceFile").is_none());
        }
        if status == 2 {
            assert_eq!(frame["type"], "error");
        }
        if status == 3 {
            assert_eq!(frame["type"], "boundary");
        }
        if status == 0 {
            assert!(matches!(frame["type"].as_str(), Some("result" | "prompt")));
        }
        frame["payload"].clone()
    } else {
        frame
    }
}
impl Session {
    fn new() -> Self {
        static SEQUENCE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "loom-legacy-{}-{}-{}",
            SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let root = root.canonicalize().unwrap();
        fs::write(root.join("objective.md"), "Plan AO implementation route.").unwrap();
        fs::create_dir_all(root.join("docs/en/guides")).unwrap();
        fs::write(
            root.join("docs/en/guides/so-guide.md"),
            "evidence\n".repeat(18),
        )
        .unwrap();
        Self {
            root,
            id: String::new(),
            initial: Value::Null,
        }
    }
    fn cmd(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_loom"));
        c.env("LOOM_NO_COMPAT_HINT", "1");
        c.current_dir(&self.root)
            .env("PATH", "")
            .arg("agent")
            .args(args);
        c
    }
    fn cli(&self, args: &[&str], exit: i32) -> Value {
        frame(self.cmd(args).output().unwrap(), exit)
    }
    fn start(&mut self, context: Value, authored: bool) {
        write(self.root.join("context.json"), &context);
        let mut args = vec![
            "run",
            "--objective-file",
            "objective.md",
            "--context-file",
            "context.json",
            "--session-dir",
            "sessions",
            "--audit-output",
            "audit",
        ];
        if authored {
            args.extend(["--instance-file", "instance.json"]);
        }
        let p = self.cli(&args, 3);
        assert_eq!(p["status"], "blocked");
        self.id = object_text(&p, "session_id").to_owned();
        self.initial = p;
    }
    fn file(&self, suffix: &str) -> PathBuf {
        self.root
            .join(format!("sessions/session_{}_{}", self.id, suffix))
    }
    fn snapshot(&self) -> Value {
        read(self.file("workflow.json"))
    }
    fn events(&self) -> Vec<Value> {
        fs::read_to_string(self.file("events.jsonl"))
            .unwrap()
            .lines()
            .map(|row| serde_json::from_str(row).unwrap())
            .collect()
    }
    fn files(&self) -> Vec<Option<Vec<u8>>> {
        [
            "workflow.json",
            "runtime.workflow.json",
            "runtime.workflow.pointer.json",
            "events.jsonl",
        ]
        .map(|s| fs::read(self.file(s)).ok())
        .into_iter()
        .chain([
            fs::read(self.root.join("instance.json")).ok(),
            fs::read(self.root.join("owned.json")).ok(),
        ])
        .collect()
    }
    fn resume_cmd(&self) -> Command {
        self.cmd(&[
            "resume",
            "--session-dir",
            "sessions",
            "--session-id",
            &self.id,
            "--result-file",
            "result.json",
            "--audit-output",
            "audit",
        ])
    }
    fn send(&self, v: &Value, exit: i32) -> Value {
        write(self.root.join("result.json"), v);
        frame(self.resume_cmd().output().unwrap(), exit)
    }
    fn resume(&self, payload: Value, exit: i32) -> Value {
        self.send(
            &json!({"transition_id":self.snapshot()["last_transition_id"],"payload":payload}),
            exit,
        )
    }
    fn instance(&self) -> Value {
        let version: Value = serde_json::from_slice(
            &Command::new(env!("CARGO_BIN_EXE_loom"))
                .env("LOOM_NO_COMPAT_HINT", "1")
                .arg("--version")
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap();
        let cmd = |id: &str| json!({"$kind":"command","id":id,"name":"Refine","stepKind":"modelThink","command":{"kind":"tool","name":"review","parameters":{"requiredInputs":["review"]}},"targetNodeId":"state.end","outputPath":"review","guardExpression":{"source":"return (true) == true"},"passExpression":{"source":"return (true) == true"}});
        json!({"instanceId":"review","runtimeBinding":"rust-ao","runtimeVersion":version["version"],"expressionBinding":{"language":"lua","languageVersion":"5.4","contractId":"loom.expression.lua","contractVersion":"1"},"startNodeId":"state.review","currentNodeId":"state.review","endNodeId":"state.end","status":"readyToStart","version":0,"activeWaitGroups":[],"context":{},"history":[],"nodes":{
            "state.review":{"id":"state.review","$kind":"state","groups":[{"id":"g","strategy":"firstPass","transitionIds":["transition.main_tbr","transition.remaining_tbr"]}]},
            "transition.main_tbr":cmd("transition.main_tbr"),
            "transition.remaining_tbr":cmd("transition.remaining_tbr"),
            "state.end":{"id":"state.end","$kind":"state","groups":[]}
        }})
    }
    fn prompt(&self, exit: i32) -> Value {
        self.cli(
            &[
                "prompt-replan",
                "--session-dir",
                "sessions",
                "--session-id",
                &self.id,
                "--instance-file",
                "instance.json",
                "--tbr-id",
                "transition.main_tbr",
            ],
            exit,
        )
    }
}
fn citation() -> Value {
    json!({"path":"docs/en/guides/so-guide.md","start_line":1,"end_line":5,"role":"guide-contract"})
}
fn completion() -> Value {
    json!({"mark_completed":true,"confirmed_scope":true,"terminal_evidence":{"status":"verified","reference":"local-test"}})
}

#[test]
fn completion_requires_evidence_and_rejected_replay_preserves_events() {
    let mut s = Session::new();
    s.start(json!({}), false);
    assert_eq!(s.initial["boundary_reason"], "clarification_required");
    assert_eq!(s.snapshot()["last_transition_id"], "transition.clarify");
    assert!(!s.events().is_empty());
    for v in [
        json!({"mark_completed":true}),
        json!({"mark_completed":true,"terminal_evidence":null}),
        json!({"completed":true,"terminal_evidence":[]}),
        json!({"is_completed":true,"terminal_evidence":{}}),
    ] {
        let p = s.resume(v, 3);
        assert_eq!(p["status"], "blocked");
        assert_eq!(s.snapshot()["status"], "blocked");
    }
    let count = s.events().len();
    assert_eq!(s.resume(completion(), 0)["status"], "completed");
    assert!(s.events().len() > count);
    assert_eq!(s.snapshot()["status"], "completed");
    let before = s.files();
    let error = s.send(
        &json!({"transition_id":"transition.clarify","payload":completion()}),
        2,
    );
    assert!(object_text(&error, "message").contains("not in a resumable state"));
    assert!(object_text(&error, "message").contains("completed"));
    assert_eq!(before, s.files());
}

#[test]
fn confirmed_scope_false_and_forced_boundaries_select_the_expected_route() {
    for (inputs, reason) in [
        (json!({"confirmed_scope":true}), "tool_probe_required"),
        (json!({"confirmed_scope":false}), "clarification_required"),
        (
            json!({"confirmed_scope":true,"force_boundary_reason":"clarification_required"}),
            "clarification_required",
        ),
        (json!({"confirmed_scope":"false"}), "clarification_required"),
        (
            json!({"confirmed_scope":"Inspect logs"}),
            "tool_probe_required",
        ),
    ] {
        let mut s = Session::new();
        s.start(json!({}), false);
        assert_eq!(s.initial["boundary_reason"], "clarification_required");
        assert_eq!(s.resume(inputs, 3)["boundary_reason"], reason);
        assert_eq!(s.snapshot()["last_boundary_reason"], reason);
    }
}

#[test]
fn blocker_history_is_append_only_and_routes_verified_replans() {
    let mut s = Session::new();
    s.start(json!({}), false);
    let p=s.resume(json!({"blocker_report":{"reason":"blocked"},"attempted_action":"probe","evidence_references":["audit/summary.json"]}),3);
    assert_eq!(p["boundary_reason"], "replan_required");
    assert_eq!(p["current_node_id"], "state.replan_strategy");
    let history = &p["replan_history"];
    assert_eq!(history.as_array().unwrap().len(), 1);
    assert_eq!(history[0]["current_node_id"], "boundary.clarification");
    for replacement in [json!([]), Value::Null, json!({"bad":true})] {
        let resumed=s.resume(json!({"replan_history":replacement,"replan_strategy":"continue_from_current","replan_anchor":"boundary.clarification","candidate_terminal_path":["state.replan_current","state.done"],"replan_evidence_references":[citation()]}),3);
        assert_eq!(resumed["current_node_id"], "state.replan_current");
        assert_eq!(resumed["boundary_reason"], "replan_required");
        assert_eq!(&resumed["replan_history"], history);
    }
    let p=s.resume(json!({"replan_strategy":"full_redesign","replan_evidence_references":["missing/file.json"]}),3);
    assert_eq!(p["current_node_id"], "state.replan_strategy");
    assert_eq!(&p["replan_history"], history);
}

#[test]
fn weave_out_mixed_evidence_rejects_every_invalid_row_atomically() {
    let mut s = Session::new();
    s.start(json!({"force_boundary_reason":"weave_out_required","confirmed_scope":true,"evidence_references":[citation()]}),false);
    let request = &s.initial["weave_out_request"];
    assert_eq!(
        request["objective"],
        "compare candidate execution frontiers"
    );
    assert_eq!(
        request["artifacts"],
        json!(["frontier-a.json", "frontier-b.json"])
    );
    for (path, end, role) in [
        (r"C:\absolute.md", 2, "invalid"),
        ("docs/en/guides/so-guide.md", 2, "   "),
        ("docs/en/guides/so-guide.md", 19, "past-end"),
        ("", 2, "missing-path"),
    ] {
        let mut d = Session::new();
        d.start(json!({"force_boundary_reason":"weave_out_required","confirmed_scope":true,"evidence_references":[citation(),{"path":path,"start_line":1,"end_line":end,"role":role}]}),false);
        let p = &d.initial;
        assert_eq!(p["current_node_id"], "boundary.weave_out");
        assert_eq!(p["boundary_reason"], "weave_out_required");
        assert_eq!(p["weave_out_request"], Value::Null);
        assert_eq!(
            p["pending_requirements"],
            json!(["weave_back_result", "evidence_references"])
        );
    }
}

#[test]
fn malformed_missing_and_stale_resumes_preserve_the_session() {
    let mut s = Session::new();
    s.start(json!({}), false);
    for (input, key) in [
        (json!({}), "transition_id"),
        (json!({"transition_id":"transition.clarify"}), "payload"),
        (
            json!({"transition_id":"transition.clarify","payload":[]}),
            "payload",
        ),
        (
            json!({"transition_id":"wrong","payload":{}}),
            "does not match the current workflow boundary",
        ),
    ] {
        let before = s.files();
        let error = s.send(&input, 2);
        assert!(object_text(&error, "message").contains(key));
        assert_eq!(error["workflow_file"], json!(s.file("workflow.json")));
        assert_eq!(error["event_log_file"], json!(s.file("events.jsonl")));
        assert_eq!(error["result_file"], json!(s.root.join("result.json")));
        assert!(object_text(&error, "workflow_location_summary").contains("resume"));
        for suffix in ["_workflow.json", "_events.jsonl", "result.json"] {
            assert!(
                error["must_show_to_user_files"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|url| url
                        .as_str()
                        .is_some_and(|s| s.starts_with("file:///") && s.ends_with(suffix)))
            );
        }
        assert_eq!(before, s.files());
    }
    let advanced = s.resume(json!({"force_boundary_reason":"weave_out_required"}), 3);
    assert_eq!(advanced["boundary_reason"], "weave_out_required");
    assert_eq!(s.snapshot()["last_transition_id"], "transition.weave_out");
    let before = s.files();
    let replay = s.send(
        &json!({"transition_id":"transition.clarify","payload":{}}),
        2,
    );
    assert!(
        object_text(&replay, "message").contains("does not match the current workflow boundary")
    );
    assert_eq!(before, s.files());
    fs::rename(s.file("events.jsonl"), s.root.join("events.bak")).unwrap();
    let error = s.resume(json!({}), 2);
    assert!(object_text(&error, "message").contains("missing its event log file"));
}

#[test]
fn concurrent_processes_compete_for_one_terminal_transition() {
    let mut s = Session::new();
    s.start(json!({}), false);
    write(
        s.root.join("result.json"),
        &json!({"transition_id":"transition.clarify","payload":completion()}),
    );
    let workers = [s.resume_cmd(), s.resume_cmd()]
        .map(|mut cmd| std::thread::spawn(move || cmd.output().unwrap()));

    let mut completed = workers.map(|w| w.join().unwrap());
    completed.sort_by_key(|r| r.status.code());
    let [ok, rejected] = completed;
    assert_eq!(frame(ok, 0)["status"], "completed");
    let rejected = frame(rejected, 2);
    assert!(
        object_text(&rejected, "message").contains("not in a resumable state"),
        "{rejected}"
    );
    assert_eq!(s.snapshot()["status"], "completed");
    assert_eq!(
        s.events()
            .iter()
            .filter(|e| e["event_type"] == "status_change" && e["status"] == "completed")
            .count(),
        1
    );
}

#[test]
fn legacy_session_errors_precede_any_creation_under_skill_roots() {
    for rel in [
        "skill/sessions",
        "skill/nested/session",
        ".agents/skills/new/session",
    ] {
        let s = Session::new();
        fs::create_dir(s.root.join("skill")).unwrap();
        fs::write(s.root.join("skill/SKILL.md"), "Test fixture").unwrap();
        let err = s.cli(
            &[
                "run",
                "--session-dir",
                rel,
                "--objective-file",
                "objective.md",
            ],
            2,
        );
        assert!(object_text(&err, "message").contains("skill-owned directory"));
        assert!(object_text(&err, "message").contains("--session-dir"));
        assert!(!s.root.join(rel).exists());
    }
}

#[test]
fn legacy_owned_instances_are_refused_before_session_creation_and_pointer_registration() {
    for (field, value) in [
        ("ownerSkillSlug", "example"),
        ("templateKind", "so-governed-target-skill"),
        ("workflowKind", "target_skill_business"),
        ("runtimeBinding", "rust-so"),
    ] {
        let mut s = Session::new();
        let mut instance = s.instance();
        instance[field] = json!(value);
        write(s.root.join("instance.json"), &instance);
        let e = s.cli(
            &[
                "run",
                "--session-dir",
                "sessions",
                "--objective-file",
                "objective.md",
                "--instance-file",
                "instance.json",
            ],
            2,
        );
        assert!(object_text(&e, "message").contains("--workflow-file"));
        assert!(!s.root.join("sessions").exists());
        assert_eq!(read(s.root.join("instance.json")), instance);
        s.start(json!({}), false);
        let before = s.files();
        let e = s.prompt(2);
        assert!(object_text(&e, "message").contains("--workflow-file"));
        assert_eq!(s.files(), before);
        assert!(!s.file("runtime.workflow.pointer.json").exists());
    }
}

#[test]
fn existing_owned_sidecar_and_external_pointer_are_immutable_on_resume_or_replan() {
    for sidecar in [true, false] {
        for (key, marker) in [
            ("ownerSkillSlug", "owner-skill"),
            ("templateKind", "so-governed-target-skill"),
            ("workflowKind", "so_self_bootstrap"),
            ("workflowKind", "target_skill_enhancement"),
        ] {
            let mut s = Session::new();
            s.start(json!({}), false);
            let mut owned = s.instance();
            write(s.root.join("instance.json"), &owned);
            owned[key] = json!(marker);
            if sidecar {
                write(s.file("runtime.workflow.json"), &owned);
            } else {
                let path = s.root.join("owned.json");
                write(&path, &owned);
                write(
                    s.file("runtime.workflow.pointer.json"),
                    &json!({"workflow_instance_file":path}),
                );
            }
            let before = s.files();
            let rejected = s.resume(json!({"confirmed_scope":true}), 2);
            assert!(object_text(&rejected, "message").contains("--workflow-file"));
            assert_eq!(before, s.files());
            let rejected = s.prompt(2);
            assert!(object_text(&rejected, "message").contains("--workflow-file"));
            assert_eq!(before, s.files());
        }
    }
}

#[test]
fn audit_and_events_capture_the_blocked_sidecar_frontier() {
    let mut s = Session::new();
    s.start(json!({}), false);
    let p = &s.initial;
    let a = &p["audit_artifacts"];
    let step = Path::new(object_text(a, "step_directory"));
    let diagram = fs::read_to_string(step.join("workflow.mermaid.md")).unwrap();
    let html = fs::read_to_string(step.join("workflow.html")).unwrap();
    for t in [
        "mode: minimal-sidecar-only",
        "boundary: clarification_required",
        "pending: confirmed_scope",
        "frontier: confirm_target_scope | continue_with_confirmed_plan",
    ] {
        assert!(diagram.contains(t), "missing {t}");
    }
    for t in [
        "Audit Summary",
        "minimal-sidecar-only",
        "clarification_required",
        "confirmed_scope",
        "confirm_target_scope, continue_with_confirmed_plan",
    ] {
        assert!(html.contains(t), "missing {t}");
    }
    assert!(object_text(p, "workflow_location_summary").contains("AO workflow is blocked"));
    for suffix in ["workflow.mermaid.md", "workflow.html", "summary.json"] {
        assert!(
            p["must_show_to_user_files"]
                .as_array()
                .unwrap()
                .iter()
                .any(|url| url
                    .as_str()
                    .is_some_and(|u| u.starts_with("file:///") && u.ends_with(suffix)))
        );
        assert!(step.join(suffix).is_file());
    }
    let summary = read(object_text(a, "summary_file"));
    assert_eq!(
        summary["audit_artifacts"]["summary_file"],
        a["summary_file"]
    );
    assert_eq!(summary["status"], "blocked");
    assert_eq!(summary["workflow_file"], json!(s.file("workflow.json")));
    let event = s.events().pop().unwrap();
    for row in [&event, &summary] {
        assert_eq!(row["boundary_reason"], "clarification_required");
        assert_eq!(row["pending_requirements"][0], "confirmed_scope");
        assert_eq!(row["next_frontier"][0], "confirm_target_scope");
    }
    assert_eq!(
        event["workflow_instance_file"],
        json!(s.file("runtime.workflow.json"))
    );
    assert_eq!(event["step_sequence"], 1);
    assert!(
        object_text(&event, "step_directory").contains("step-0001-blocked-clarification_required")
    );
    assert_eq!(event["summary_file"], a["summary_file"]);
}

#[test]
fn authored_instance_seeds_first_audit_and_missing_external_target_falls_back_to_sidecar() {
    let mut s = Session::new();
    let path = s.root.join("instance.json");
    write(&path, &s.instance());
    s.start(json!({}), true);
    assert_eq!(s.initial["workflow_instance_file"], json!(path));
    let graph = read(object_text(
        &s.initial["audit_artifacts"],
        "workflow_backup_file",
    ));
    for tid in ["transition.main_tbr", "transition.remaining_tbr"] {
        assert!(graph["nodes"][tid].is_object());
    }
    let sidecar = s.file("runtime.workflow.json");
    assert!(sidecar.is_file());
    assert_eq!(
        read(s.file("runtime.workflow.pointer.json"))["workflow_instance_file"],
        json!(path)
    );
    fs::rename(&path, s.root.join("relocated.json")).unwrap();
    let p = s.resume(json!({"confirmed_scope":true}), 3);
    assert_eq!(p["workflow_instance_file"], json!(sidecar));
    assert_eq!(
        read(s.file("runtime.workflow.pointer.json"))["workflow_instance_file"],
        json!(sidecar)
    );
}

fn block<'a>(payload: &'a Value, id: &str) -> &'a Value {
    payload["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["block_id"] == id)
        .unwrap()
}

#[test]
fn native_plan_prompt_contract_and_normalized_snapshot() {
    let s = Session::new();
    let context = json!({"confirmed_scope":"ao-implementation"});
    write(s.root.join("context.json"), &context);
    let p = s.cli(
        &[
            "prompt-plan",
            "--objective-file",
            "objective.md",
            "--context-file",
            "context.json",
        ],
        0,
    );
    assert_eq!(p["command"], "prompt-plan");
    assert_eq!(p["prompt_kind"], "plan");
    assert_eq!(p["requires_terminal_tbr_path"], true);
    assert!(p.get("sections").is_none());
    assert_eq!(p["allowed_node_kinds"], json!(["state", "command", "expr"]));
    assert_eq!(p["allowed_command_kinds"], json!(["tool"]));
    let manifests = p["blocks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| json!([b["block_id"], b["block_kind"], b["consumption_requirement"]]))
        .collect::<Vec<_>>();
    assert_eq!(
        json!(manifests),
        json!([
            ["workflow.instructions", "guide-contract", "required"],
            ["workflow.output-schema", "guide-contract", "required"],
            ["prompt.plan.runtime-context", "guide-template", "required"],
            ["workflow.objective", "guide-template", "required"],
            [
                "workflow.command-transition-example",
                "guide-example",
                "optional"
            ],
            ["workflow.example-projection", "guide-example", "optional"]
        ])
    );
    assert_eq!(block(&p, "prompt.plan.runtime-context")["content"], context);
    let prompt = object_text(&p, "prompt");
    for phrase in [
        "Plan AO implementation route.",
        "local function Build(input)",
        "Lua 5.4",
        "```guide-contract",
        "block_id: workflow.output-schema",
        "block_id: workflow.example-projection",
        "consumption_requirement: required",
        "When the host supports concurrent dispatch and branches are independent, strongly prefer a fan-out group.",
    ] {
        assert!(prompt.contains(phrase), "{phrase}");
    }
    assert!(!prompt.contains("C# workflow script"));
}

#[test]
fn replan_prompt_carries_runtime_facts_and_external_edits_into_next_audit() {
    let mut s = Session::new();
    let context = json!({"confirmed_scope":true,"probe_report":{"summary":"repo structure inspected"},"plan_meta":{"selected_frontier_action":"probe_repo_structure","next_step_prompt":"Carry probe facts back into the seam."}});
    s.start(context.clone(), false);
    let path = s.root.join("instance.json");
    let mut workflow = s.instance();
    write(&path, &workflow);
    let p = s.prompt(0);
    assert_eq!(p["command"], "prompt-replan");
    assert_eq!(p["prompt_kind"], "replan");
    assert_eq!(p["selected_frontier_action"], "probe_repo_structure");
    assert_eq!(p["selected_tbr_id"], "transition.main_tbr");
    assert_eq!(p["selected_tbr_target_node_id"], "state.end");
    assert_eq!(
        p["selected_tbr_predecessor_state_ids"],
        json!(["state.review"])
    );
    assert_eq!(p["remaining_tbr_ids"], json!(["transition.remaining_tbr"]));
    assert_eq!(
        block(&p, "prompt.replan.runtime-context")["content"],
        context
    );
    assert_eq!(
        block(&p, "prompt.replan.current-workflow-instance")["content"],
        workflow
    );
    for (suffix, kind) in [
        ("runtime-context", "guide-template"),
        ("blocked-boundary-context", "guide-template"),
        ("current-workflow-projection", "guide-example"),
        ("selected-tbr-projection", "guide-example"),
        ("current-workflow-instance", "guide-example"),
    ] {
        let id = format!("prompt.replan.{suffix}");
        assert_eq!(block(&p, &id)["block_kind"], kind);
        assert!(object_text(&p, "prompt").contains(&id));
    }
    for phrase in [
        "local function Edit(workflow,input)",
        "separate candidate JSON file",
        "repo structure inspected",
        "next_step_prompt",
        "probe_repo_structure",
        "Refine only transition",
        "Carry those decisions forward",
    ] {
        assert!(object_text(&p, "prompt").contains(phrase), "{phrase}");
    }
    let renamed = "transition.route_confirmed_scope";
    let mut tr = workflow["nodes"]
        .as_object_mut()
        .unwrap()
        .remove("transition.main_tbr")
        .unwrap();
    tr["id"] = json!(renamed);
    workflow["nodes"][renamed] = tr;
    workflow["nodes"]["state.review"]["groups"][0]["transitionIds"][0] = json!(renamed);
    write(&path, &workflow);
    let resumed = s.resume(json!({"confirmed_scope":true}), 3);
    let sidecar = s.file("runtime.workflow.json");
    assert_eq!(resumed["workflow_instance_file"], json!(sidecar));
    assert_eq!(
        read(s.file("runtime.workflow.pointer.json"))["workflow_instance_file"],
        json!(sidecar)
    );
    let graph = read(object_text(
        &resumed["audit_artifacts"],
        "workflow_backup_file",
    ));
    assert!(graph["nodes"][renamed].is_object());
    assert!(graph["nodes"].get("transition.main_tbr").is_none());
}

#[test]
fn sessionless_replan_keeps_the_graph_and_directory_unchanged() {
    let s = Session::new();
    let path = s.root.join("instance.json");
    write(&path, &s.instance());
    let before = fs::read(&path).unwrap();
    let p = s.cli(
        &[
            "prompt-replan",
            "--workflow-file",
            "instance.json",
            "--tbr-id",
            "transition.main_tbr",
        ],
        0,
    );
    assert_eq!(p["command"], "prompt-replan");
    assert_eq!(p["workflow_file"], json!(path));
    assert_eq!(p["workflow_instance_file"], json!(path));
    assert_eq!(p.get("session_id"), Some(&Value::Null));
    assert_eq!(p["selected_tbr_id"], "transition.main_tbr");
    assert_eq!(before, fs::read(&path).unwrap());
    assert!(!fs::read_dir(&s.root).unwrap().any(|e| {
        let name = e.unwrap().file_name();
        let name = name.to_string_lossy();
        name.contains("session_") || name.ends_with(".pointer.json")
    }));
}

#[test]
fn invalid_target_instance_and_plan_contracts_never_register_a_pointer() {
    let mut s = Session::new();
    s.start(json!({}), false);
    for value in [Value::Null, json!(""), json!("  "), json!(3)] {
        let mut w = s.instance();
        w["nodes"]["transition.main_tbr"]["targetNodeId"] = value;
        write(s.root.join("instance.json"), &w);
        let err = s.prompt(2);
        assert!(object_text(&err, "message").contains("without a targetNodeId"));
        assert!(!s.file("runtime.workflow.pointer.json").exists());
    }
    for key in [
        "runtimeVersion",
        "runtimeBinding",
        "startNodeId",
        "endNodeId",
    ] {
        let mut w = s.instance();
        w[key] = json!("wrong");
        write(s.root.join("instance.json"), &w);
        s.prompt(2);
        assert!(!s.file("runtime.workflow.pointer.json").exists());
    }
    let mut w = s.instance();
    w["nodes"]["transition.remaining_tbr"]["stepKind"] = json!("plan");
    for input in [
        json!([]),
        json!([" "]),
        json!(["x", null]),
        json!("x"),
        Value::Null,
    ] {
        w["nodes"]["transition.remaining_tbr"]["plan"] = json!({"inputPaths":input});
        write(s.root.join("instance.json"), &w);
        assert!(object_text(&s.prompt(2), "message").contains("plan/inputPaths"));
        assert!(!s.file("runtime.workflow.pointer.json").exists());
    }
}

#[test]
fn compile_does_not_redraft_or_inline_large_existing_graphs() {
    let s = Session::new();
    let mut w = s.instance();
    w["status"] = json!("drafting");
    w["nodes"]["state.review"]["description"] = json!("h".repeat(70 * 1024));
    compile_large_draft(&s, w);
}

#[test]
fn legacy_large_draft_with_pending_questions_preserves_boundary_and_legend() {
    for (id, pending) in [
        ("currentNodeId", "pendingRequirements"),
        ("current_node_id", "pending_requirements"),
    ] {
        let s = Session::new();
        let w = json!({
            "objective":"Validate an existing AO workflow snapshot.",
            "context":{},"status":"drafting",id:"boundary.clarification",
            "lastTransitionId":"transition.clarify","lastBoundaryReason":"clarification_required",
            "updatedAt":"2026-01-01T00:00:00Z",pending:["scope"],"nextFrontier":["ask_user"],
            "humanOrAgentHint":"h".repeat(64*1024),"weaveOutRequest":null,"auditStepSequence":0
        });
        let mermaid = compile_large_draft(&s, w).replace("\r\n", "\n");
        assert!(mermaid.starts_with("\x60\x60\x60mermaid\n\n"));
        assert!(mermaid.ends_with("\n\n\x60\x60\x60\n\n"), "{mermaid}");
        for expected in [
            "style state_start fill:#e0f2fe,stroke:#0284c7,stroke-width:1px",
            "legend_intake[\"🧭 Intake / navigation\"]",
            "boundary_clarification[\"🚧 boundary.clarification\"]",
            "fill:#fee2e2,stroke:#ea580c,stroke-width:9px,stroke-dasharray:1 12,stroke-linecap:round",
        ] {
            assert!(
                mermaid.contains(expected),
                "{expected} not found in {mermaid}"
            );
        }
    }
}

fn compile_large_draft(s: &Session, w: Value) -> String {
    let file = s.root.join("workflow.json");
    write(&file, &w);
    let before = fs::read(&file).unwrap();
    let out = s
        .cmd(&[
            "compile",
            "--workflow-file",
            "workflow.json",
            "--audit-output",
            "audit",
        ])
        .output()
        .unwrap();
    assert!(out.stdout.len() < 4096);
    assert!(!String::from_utf8_lossy(&out.stdout).contains(&"h".repeat(1024)));
    assert!(String::from_utf8_lossy(&out.stderr).contains("Validation artifacts:"));
    let p = frame(out, 0);
    assert_eq!(p["status"], "succeeded");
    let path = Path::new(object_text(&p, "workflow_json_file"));
    assert!(path.is_absolute());
    assert_eq!(p["workflow_json_bytes"], fs::metadata(path).unwrap().len());
    assert!(p["workflow_json_bytes"].as_u64().unwrap() > 65536);
    let step = path.parent().unwrap();
    assert_eq!(read(path), w);
    assert_eq!(fs::read(file).unwrap(), before);
    let feedback = read(step.join("workflow.compile-feedback.json"));
    assert_eq!(feedback["status"], "succeeded");
    assert_eq!(feedback["schema_version"], "workflow.compile-feedback.v1");
    assert_eq!(feedback["diagnostics"], json!([]));
    assert!(step.join("workflow.html").is_file());
    assert_eq!(path, step.join("workflow.json"));
    assert!(
        fs::read_to_string(step.join("workflow.compile-feedback.json"))
            .unwrap()
            .lines()
            .count()
            > 1
    );
    fs::read_to_string(step.join("workflow.mermaid.md")).unwrap()
}

#[test]
fn compile_rejects_a_context_bearing_legacy_snapshot_with_migration_guidance() {
    let s = Session::new();
    let state = json!({"objective":"legacy","context":{"topic":"unbound"},"status":"drafting","currentNodeId":"boundary.clarification"});
    let file = s.root.join("workflow.json");
    write(&file, &state);
    let error = s.cli(
        &[
            "compile",
            "--workflow-file",
            "workflow.json",
            "--audit-output",
            "audit",
        ],
        2,
    );
    assert!(object_text(&error, "message").contains("AO_CONTEXT_FIELDS_REQUIRED"));
    assert!(object_text(&error, "message").contains("WorkflowInstance"));
    assert_eq!(read(file), state);
}

fn pending_terminal_session() -> Session {
    let mut s = Session::new();
    s.start(json!({}), false);
    write(
        s.root.join("result.json"),
        &json!({"transition_id":"transition.clarify","payload":completion()}),
    );
    s
}

#[test]
fn competing_resume_waits_past_legacy_pid_deadline_and_reads_the_committed_snapshot() {
    let s = pending_terminal_session();
    let guard = fs::File::create(s.file("workflow.json.lock.guard")).unwrap();
    guard.lock().unwrap();
    let marker = s.file("workflow.json.lock");
    fs::write(&marker, std::process::id().to_string()).unwrap();
    let mut cmd = s.resume_cmd();
    let worker = std::thread::spawn(move || cmd.output().unwrap());
    // Model a slow owner, including the interval beyond the five second
    // marker timeout. The waiting command must observe the committed status.
    std::thread::sleep(std::time::Duration::from_millis(5250));
    let mut snapshot = s.snapshot();
    snapshot["status"] = json!("completed");
    write(s.file("workflow.json"), &snapshot);
    let saved = s.files();
    fs::remove_file(marker).unwrap();
    drop(guard);
    let rejected = frame(worker.join().unwrap(), 2);
    assert!(
        object_text(&rejected, "message").contains("not in a resumable state"),
        "{rejected}"
    );
    assert_eq!(saved, s.files());
}

#[test]
fn parallel_resumes_preserve_one_completion_event_and_clear_the_pid_marker() {
    let s = pending_terminal_session();
    let workers: Vec<_> = (0..4)
        .map(|_| {
            let mut cmd = s.resume_cmd();
            std::thread::spawn(move || cmd.output().unwrap())
        })
        .collect();
    let mut wins = 0;
    for worker in workers {
        let out = worker.join().unwrap();
        if out.status.success() {
            assert_eq!(frame(out, 0)["status"], "completed");
            wins += 1;
        } else {
            let rejected = frame(out, 2);
            assert!(
                object_text(&rejected, "message").contains("not in a resumable state"),
                "{rejected}"
            );
        }
    }
    assert_eq!(wins, 1);
    assert_eq!(
        s.events()
            .iter()
            .filter(|e| e["event_type"] == "status_change" && e["status"] == "completed")
            .count(),
        1
    );
    assert!(!s.file("workflow.json.lock").exists());
}

#[test]
fn resume_error_releases_both_locks_without_affecting_another_session() {
    let s = pending_terminal_session();
    let other = pending_terminal_session();
    let before = s.files();
    assert_eq!(
        s.send(&json!({"transition_id":"wrong","payload":{}}), 2)["status"],
        "failed"
    );
    assert_eq!(before, s.files());
    assert!(!s.file("workflow.json.lock").exists());
    let guard = fs::OpenOptions::new()
        .write(true)
        .open(s.file("workflow.json.lock.guard"))
        .unwrap();
    guard.try_lock().unwrap();
    assert_eq!(
        frame(other.resume_cmd().output().unwrap(), 0)["status"],
        "completed"
    );
    drop(guard);
    assert_eq!(s.resume(completion(), 0)["status"], "completed");
}

#[cfg(target_os = "linux")]
#[test]
fn legacy_orphan_marker_is_reclaimed_under_the_native_guard() {
    let s = pending_terminal_session();
    let marker = s.file("workflow.json.lock");
    fs::write(&marker, u32::MAX.to_string()).unwrap();
    assert_eq!(
        frame(s.resume_cmd().output().unwrap(), 0)["status"],
        "completed"
    );
    assert!(!marker.exists());
}
