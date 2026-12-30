use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::{SystemTime, UNIX_EPOCH};

struct TempRoot(PathBuf);

impl TempRoot {
    fn new(label: &str) -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system clock")
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "loom-plan-cli-{label}-{}-{nonce}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).expect("create isolated test directory");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn hosts() -> Vec<(&'static str, PathBuf)> {
    let rust = std::env::var_os("LOOM_RUST_APPHOST")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_loom")));
    assert!(rust.is_file(), "Rust apphost is missing: {rust:?}");
    let mut result = vec![("rust-ao", rust.clone())];
    if let Some(dotnet) = std::env::var_os("LOOM_DOTNET_APPHOST").map(PathBuf::from) {
        assert!(
            dotnet.is_file(),
            "LOOM_DOTNET_APPHOST is missing: {dotnet:?}"
        );
        result.push(("dotnet-ao", dotnet));
    }
    result
}

fn run(app: &Path, args: &[&str]) -> Output {
    Command::new(app)
        .args(args)
        .output()
        .unwrap_or_else(|error| panic!("cannot run {app:?} {args:?}: {error}"))
}

fn assert_exit(output: &Output, code: i32, label: &str) {
    assert_eq!(
        output.status.code(),
        Some(code),
        "{label} failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn status_payload(output: &Output) -> Value {
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line.trim()).ok())
        .filter_map(|frame| frame.get("payload").cloned())
        .find(|payload| payload.get("status").is_some())
        .unwrap_or_else(|| {
            panic!(
                "CLI output did not contain a status payload:\n{}",
                String::from_utf8_lossy(&output.stdout)
            )
        })
}

fn exercise_host(runtime: &str, app: &Path, root: &Path) {
    let version_output = run(app, &["--version"]);
    assert_exit(&version_output, 0, "version probe");
    let version: Value = serde_json::from_slice(&version_output.stdout).expect("version JSON");
    let version = version["version"].as_str().expect("runtime version");

    let workflow = root.join("plan-workflow.json");
    let result = root.join("result.json");
    let (language, language_version, guard, pass) = if runtime == "rust-ao" {
        (
            "lua",
            "5.4",
            "return (true) == true",
            r#"return (ctx:get("plan.answer") == "approved") == true"#,
        )
    } else {
        (
            "csharp",
            "12",
            "true",
            r#"context.Get<string>("plan.answer") == "approved""#,
        )
    };
    let contract = json!({"name":"plan-approval","inputs":{},"outputs":{},"default_assumptions":{},"context_fields":{"schemaVersion":"loom.context-fields.v1","fields":[
        {"path":"objective","type":"string","owner":"caller","nullable":false,"description":"Plan objective"},
        {"path":"plan.answer","type":"string","owner":"agent","nullable":false,"description":"Plan answer"},
        {"path":"plan.consumed_result_ids","type":"array","itemType":"string","owner":"runtime","nullable":false,"description":"Applied plan result IDs"}
    ]}});
    std::fs::write(root.join("contract.json"), contract.to_string()).unwrap();
    let graph = json!({
        "instanceId":"plan.cli.integration","runtimeBinding":runtime,"runtimeVersion":version,
        "expressionBinding":{"language":language,"languageVersion":language_version,"contractId":format!("loom.expression.{language}"),"contractVersion":"1","requiredExpressionCapabilities":[],"compileFeedbackContract":"detailedCompileFeedbackV1"},
        "contractBinding":{"assetRootPath":root,"path":"contract.json","format":"json"},
        "startNodeId":"state.start","currentNodeId":"state.start","endNodeId":"state.done","status":"readyToStart","version":0,
        "context":{"objective":"approve the plan"},"history":[],"activeWaitGroups":[],"fanoutCancellationSignals":[],
        "nodes":{
            "state.start":{"$kind":"state","id":"state.start","name":"Start","workflowPhase":"01 Plan","groups":[{"id":"group.plan","strategy":"firstPass","transitionIds":["transition.plan"]}]},
            "transition.plan":{"$kind":"command","id":"transition.plan","name":"Plan","workflowPhase":"01 Plan","stepKind":"plan","targetNodeId":"state.middle","outputPath":"plan.answer",
                "plan":{"inputPaths":["objective"],"resultFile":"plan.result.json","requiredEvidence":["answer"],"applyMode":"atomic","weaveBackTargetNodeId":"state.done"},
                "guardExpression":{"source":guard,"resultType":"bool","kind":"predicate"},"passExpression":{"source":pass,"resultType":"bool","kind":"predicate"},
                "command":{"kind":"tool","name":"noop","parameters":{"resumeOutputKey":"answer"}}},
            "state.middle":{"$kind":"state","id":"state.middle","name":"Middle","workflowPhase":"02 Return","groups":[]},
            "state.done":{"$kind":"state","id":"state.done","name":"Done","workflowPhase":"02 Return","groups":[]}
        }
    });
    std::fs::write(&workflow, graph.to_string()).unwrap();

    let run_output = Command::new(app)
        .args(["agent", "run", "--workflow-file"])
        .arg(&workflow)
        .output()
        .expect("run workflow");
    assert_exit(&run_output, 3, "initial Plan run");
    let blocked = status_payload(&run_output);
    assert_eq!(blocked["status"], "blocked");
    assert_eq!(blocked["result_file"], "plan.result.json");
    assert_eq!(blocked["required_inputs"], json!(["objective"]));
    let wait_id = blocked["wait_id"]
        .as_str()
        .filter(|value| !value.is_empty())
        .expect("blocked CLI payload must provide its Plan wait_id");

    std::fs::write(
        &result,
        json!({
            "transition_id":"transition.plan",
            "wait_id":wait_id,
            "result_id":"ao-plan-result-1",
            "correlation_key":null,
            "payload":{"answer":"approved"}
        })
        .to_string(),
    )
    .expect("write Plan result");

    let resume = Command::new(app)
        .args(["agent", "resume", "--workflow-file"])
        .arg(&workflow)
        .arg("--result-file")
        .arg(&result)
        .output()
        .expect("resume Plan wait");
    assert_exit(&resume, 0, "Plan resume");
    let completed = status_payload(&resume);
    assert!(
        matches!(
            completed["status"].as_str(),
            Some("completed" | "succeeded")
        ),
        "unexpected completed status payload: {completed}"
    );
    let after_resume: Value =
        serde_json::from_slice(&std::fs::read(&workflow).expect("read resumed workflow"))
            .expect("resumed workflow JSON");
    assert_eq!(after_resume["currentNodeId"], "state.done");
    assert_eq!(after_resume["context"]["plan"]["answer"], "approved");
    assert_eq!(
        after_resume["context"]["plan.consumed_result_ids"],
        json!(["ao-plan-result-1"])
    );

    let version_before_duplicate = after_resume["version"].clone();
    let history_before_duplicate = after_resume["history"].clone();
    let duplicate = Command::new(app)
        .args(["agent", "resume", "--workflow-file"])
        .arg(&workflow)
        .arg("--result-file")
        .arg(&result)
        .output()
        .expect("replay Plan result");
    assert_exit(&duplicate, 0, "duplicate Plan result");
    let after_duplicate: Value =
        serde_json::from_slice(&std::fs::read(&workflow).expect("read replayed workflow"))
            .expect("replayed workflow JSON");
    assert_eq!(after_duplicate["version"], version_before_duplicate);
    assert_eq!(after_duplicate["history"], history_before_duplicate);
}

#[test]
fn ao_plan_cli_run_resume_and_duplicate_result() {
    let hosts = hosts();

    for (index, (runtime, app)) in hosts.into_iter().enumerate() {
        let root = TempRoot::new(&format!("{runtime}-{index}"));
        exercise_host(runtime, &app, root.path());
    }
}
