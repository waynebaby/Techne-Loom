mod support;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

struct TempRoot(PathBuf);
impl TempRoot {
    fn new(label: &str) -> Self {
        let path = support::isolated_dir(&format!("native-{label}"));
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

fn check_bound_stdio(config: &Value) {
    use std::io::Write;
    use std::process::Stdio;
    let server = config["servers"]
        .as_object()
        .unwrap()
        .values()
        .next()
        .unwrap();
    let mut cmd = Command::new(server["command"].as_str().unwrap());
    cmd.args(
        server["args"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap()),
    )
    .env("PATH", "")
    .envs(
        server["env"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(k, v)| (k, v.as_str().unwrap())),
    )
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());
    let mut child = cmd.spawn().unwrap();
    let input = concat!(
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-06-18\",\"capabilities\":{},\"clientInfo\":{\"name\":\"test\",\"version\":\"1\"}}}\n",
        "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/list\",\"params\":{}}\n"
    );
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{output:?}");
    let frames = json_lines(&output);
    assert!(
        frames.last().unwrap()["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["name"] == "so_run_workflow")
    );
    let stale = cmd
        .env("TECHNE_LOOM_MCP_BINDING_VERSION", "invalid")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(stale.status.code(), Some(2));
}

fn hosts() -> Vec<(&'static str, PathBuf)> {
    let rust = std::env::var_os("LOOM_RUST_APPHOST")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_loom")));
    let mut result = vec![("rust", rust)];
    if let Some(dotnet) = std::env::var_os("LOOM_DOTNET_APPHOST").map(PathBuf::from) {
        assert!(
            dotnet.is_file(),
            "LOOM_DOTNET_APPHOST must point to an apphost file"
        );
        result.push(("dotnet", dotnet));
    }
    result
}

fn run(app: &Path, args: &[&str]) -> Output {
    Command::new(app)
        .env("LOOM_NO_COMPAT_HINT", "1")
        .args(args)
        .env("PATH", "")
        .output()
        .unwrap_or_else(|error| panic!("{app:?} {args:?}: {error}"))
}

fn json_lines(output: &Output) -> Vec<Value> {
    let text = String::from_utf8_lossy(&output.stdout);
    text.lines()
        .filter_map(|line| serde_json::from_str::<Value>(line.trim()).ok())
        .collect()
}

fn property_payload(output: &Output) -> Value {
    let payloads = json_lines(output)
        .into_iter()
        .filter_map(|line| line.get("payload").cloned())
        .collect::<Vec<_>>();
    payloads
        .iter()
        .find(|payload| payload.get("audit_artifacts").is_some())
        .cloned()
        .or_else(|| payloads.into_iter().next())
        .expect("CLI property payload")
}

#[test]
fn native_capabilities_and_file_commands_work_without_path() {
    for (host, app) in hosts() {
        let root = TempRoot::new(host);
        let capabilities = run(&app, &["--capabilities"]);
        assert_eq!(
            capabilities.status.code(),
            Some(0),
            "{host}: {}",
            String::from_utf8_lossy(&capabilities.stderr)
        );
        let document = json_lines(&capabilities)
            .into_iter()
            .next()
            .expect("capability JSON");
        assert_eq!(document["implementation"], host);
        if host == "rust" {
            let root_commands = document["capabilities"]["root"].as_array().unwrap();
            assert!(root_commands.contains(&serde_json::json!("runtime resolve")));
            let selected = run(&app, &["runtime", "resolve", "--describe"]);
            assert!(selected.status.success());
            let selection = json_lines(&selected).into_iter().next().unwrap();
            assert_eq!(selection["implementation"], "rust");
            assert_eq!(selection["version"], document["version"]);
            let bad = run(
                &app,
                &[
                    "runtime",
                    "resolve",
                    "--implementation",
                    "dotnet",
                    "--describe",
                ],
            );
            assert_eq!(bad.status.code(), Some(2));
            assert!(bad.stdout.is_empty());
        }
        assert_eq!(document["capabilities"]["requiresPython"], false, "{host}");
        assert!(document["version"].as_str().is_some(), "{host}");
        for module in ["agent", "skill"] {
            let commands = document["capabilities"][module]
                .as_array()
                .expect("module capabilities");
            for command in [
                "--patch",
                "--schema-demo-output",
                "inspect-workflow-fragment",
                "inspect-contract-fragment",
            ] {
                assert!(
                    commands.iter().any(|item| item.as_str() == Some(command)),
                    "{host}: missing {module} {command}"
                );
            }
        }

        let target = root.path().join("target.txt");
        let patch = root.path().join("replacement.txt");
        std::fs::write(&target, "one\ntwo\nthree\n").unwrap();
        std::fs::write(&patch, "replacement\n").unwrap();
        let patched = run(
            &app,
            &[
                "skill",
                "--patch",
                "--patch-target",
                target.to_str().unwrap(),
                "--patch-content-file",
                patch.to_str().unwrap(),
                "--from-line",
                "2",
                "--to-line",
                "2",
            ],
        );
        assert_eq!(patched.status.code(), Some(0), "{host}: {:?}", patched);
        assert_eq!(
            std::fs::read_to_string(&target).unwrap(),
            "one\nreplacement\nthree\n"
        );

        let demo = root.path().join("demo");
        let demo_result = run(
            &app,
            &["skill", "--schema-demo-output", demo.to_str().unwrap()],
        );
        assert_eq!(
            demo_result.status.code(),
            Some(0),
            "{host}: {:?}",
            demo_result
        );
        let workflow = root.path().join("inspect-workflow.json");
        let large_value = "x".repeat(512);
        let inspection_fixture = serde_json::json!({
            "instanceId":"inspect-fixture", "currentNodeId":"state.start", "status":"readyToStart",
            "nodes":{"state.start":{"$kind":"state","groups":[{"transitionIds":[]}]}},
            "context":{"items":[1,2,3],"large":large_value}, "history":[], "activeWaitGroups":[], "fanoutCancellationSignals":[]
        });
        std::fs::write(
            &workflow,
            serde_json::to_vec_pretty(&inspection_fixture).unwrap(),
        )
        .unwrap();

        let fragment = run(
            &app,
            &[
                "skill",
                "inspect-workflow-fragment",
                "--workflow-file",
                workflow.to_str().unwrap(),
                "--json-pointer",
                "/context/items",
                "--max-array-items",
                "2",
            ],
        );
        assert_eq!(fragment.status.code(), Some(0), "{host}: {:?}", fragment);
        let fragment = json_lines(&fragment)
            .into_iter()
            .next()
            .expect("fragment JSON");
        assert_eq!(fragment["truncated"], true, "{host}");
        assert_eq!(fragment["truncationReason"], "max_array_items", "{host}");

        let oversized = run(
            &app,
            &[
                "skill",
                "inspect-workflow-fragment",
                "--workflow-file",
                workflow.to_str().unwrap(),
                "--json-pointer",
                "/context",
                "--max-bytes",
                "128",
            ],
        );
        assert_eq!(oversized.status.code(), Some(0), "{host}: {:?}", oversized);
        assert_eq!(
            json_lines(&oversized)[0]["truncationReason"],
            "max_bytes",
            "{host}"
        );
        let invalid = run(
            &app,
            &[
                "skill",
                "inspect-workflow-fragment",
                "--workflow-file",
                workflow.to_str().unwrap(),
                "--json-pointer",
                "/missing",
            ],
        );
        assert_eq!(invalid.status.code(), Some(2), "{host}: {:?}", invalid);

        let contract_file = demo.join("contract.json");
        let contract = run(
            &app,
            &[
                "skill",
                "inspect-contract-fragment",
                "--contract-file",
                contract_file.to_str().unwrap(),
                "--json-pointer",
                "/context_fields/fields",
            ],
        );
        assert_eq!(contract.status.code(), Some(0), "{host}: {:?}", contract);
        assert!(
            json_lines(&contract)
                .iter()
                .any(|value| value["fragments"]["/context_fields/fields"].is_array()),
            "{host}"
        );
    }
}

fn app_version(app: &Path) -> String {
    let output = run(app, &["--version"]);
    assert_eq!(output.status.code(), Some(0), "version output");
    json_lines(&output)[0]["version"]
        .as_str()
        .expect("app version")
        .to_owned()
}

fn small_workflow(runtime_binding: &str, version: &str) -> Value {
    serde_json::json!({
        "instanceId":"native-small-workflow",
        "templateKind":"schema-demo",
        "runtimeBinding":runtime_binding,
        "runtimeVersion":version,
        "expressionBinding":{"language":"csharp","languageVersion":"12","contractId":"loom.expression.csharp","contractVersion":"1"},
        "startNodeId":"state.start","currentNodeId":"state.start","endNodeId":"state.done",
        "status":"readyToStart","version":0,"context":{},"history":[],"activeWaitGroups":[],"fanoutCancellationSignals":[],
        "nodes":{
            "state.start":{"$kind":"state","id":"state.start","name":"Start","workflowPhase":"01 Check","groups":[{"id":"group.check","strategy":"firstPass","transitionIds":["transition.check"]}]},
            "transition.check":{"$kind":"expr","id":"transition.check","name":"Validate","targetNodeId":"state.done","stepKind":"conditionBranch","guardExpression":{"source":"true"},"passExpression":{"source":"true"}},
            "state.done":{"$kind":"state","id":"state.done","name":"Done","workflowPhase":"01 Check","groups":[]}
        }
    })
}

#[test]
fn schema_demo_build_verify_compile_run_and_audit_reuse_work_without_path() {
    for (host, app) in hosts() {
        let root = TempRoot::new(host);
        let demo = root.path().join("demo");
        let generated = run(
            &app,
            &["skill", "--schema-demo-output", demo.to_str().unwrap()],
        );
        assert_eq!(generated.status.code(), Some(0), "{host}: {:?}", generated);
        let compile_workflow = root.path().join("small-workflow.json");
        if host == "rust" {
            let input = demo.join("workflow.input.json");
            let script = demo.join("workflow.demo.lua");
            let built = root.path().join("built.json");
            let verify = root.path().join("verification.json");
            let build = run(
                &app,
                &[
                    "skill",
                    "--workflow-script",
                    "--mode",
                    "build",
                    "--input-file",
                    input.to_str().unwrap(),
                    "--script-file",
                    script.to_str().unwrap(),
                    "--output-file",
                    built.to_str().unwrap(),
                    "--verify-script",
                    demo.join("workflow.demo.verify.lua").to_str().unwrap(),
                    "--reference-workflow-file",
                    demo.join("workflow.demo.json").to_str().unwrap(),
                    "--verification-output-file",
                    verify.to_str().unwrap(),
                ],
            );
            assert_eq!(
                build.status.code(),
                Some(0),
                "{host}: {}",
                String::from_utf8_lossy(&build.stdout)
            );
            assert!(verify.is_file(), "{host}: verification output");
            std::fs::copy(&built, &compile_workflow).unwrap();
        } else {
            let mut workflow = small_workflow("dotnet-so", &app_version(&app));
            workflow["contractBinding"] =
                serde_json::json!({"assetRootPath":demo,"format":"json","path":"contract.json"});
            std::fs::write(
                &compile_workflow,
                serde_json::to_vec_pretty(&workflow).unwrap(),
            )
            .unwrap();
        }

        let compiled = run(
            &app,
            &[
                "skill",
                "compile",
                "--workflow-file",
                compile_workflow.to_str().unwrap(),
            ],
        );
        assert_eq!(
            compiled.status.code(),
            Some(0),
            "{host}: {}",
            String::from_utf8_lossy(&compiled.stdout)
        );
        let compile_result = json_lines(&compiled)
            .into_iter()
            .next()
            .expect("compile JSON");
        let compiled_file = compile_result["workflow_json_file"]
            .as_str()
            .expect("compiled workflow path");
        assert!(Path::new(compiled_file).is_file(), "{host}");

        let run_workflow = root.path().join("run-workflow.json");
        let compact_workflow = root.path().join("compact-workflow.json");
        std::fs::copy(&compile_workflow, &run_workflow).unwrap();
        std::fs::copy(&compile_workflow, &compact_workflow).unwrap();
        let audit = root.path().join("audit");
        let run_result = run(
            &app,
            &[
                "skill",
                "run",
                "--workflow-file",
                run_workflow.to_str().unwrap(),
                "--audit-output",
                audit.to_str().unwrap(),
            ],
        );
        assert_eq!(
            run_result.status.code(),
            Some(0),
            "{host}: {}",
            String::from_utf8_lossy(&run_result.stdout)
        );
        let default_payload = property_payload(&run_result);
        assert_eq!(default_payload["status"], "completed", "{host}");
        let artifacts = default_payload["audit_artifacts"].clone();
        assert!(
            artifacts.get("step_directory").is_some(),
            "{host}: default audit output must remain full"
        );

        let compact_audit = root.path().join("compact-audit");
        let compact = run(
            &app,
            &[
                "skill",
                "run",
                "--workflow-file",
                compact_workflow.to_str().unwrap(),
                "--audit-output",
                compact_audit.to_str().unwrap(),
                "--model-view",
            ],
        );
        assert_eq!(compact.status.code(), Some(0), "{host}: {:?}", compact);
        let compact_payload = property_payload(&compact);
        let compact_artifacts = compact_payload["audit_artifacts"]
            .as_object()
            .expect("compact audit object");
        assert_eq!(compact_artifacts.len(), 3, "{host}");
        assert!(
            compact_artifacts.contains_key("workflow_id")
                && compact_artifacts.contains_key("action")
                && compact_artifacts.contains_key("sequence"),
            "{host}"
        );
        if host == "rust" {
            let source_step = artifacts["step_directory"]
                .as_str()
                .expect("source audit step");
            let sequence = artifacts["sequence"]
                .as_u64()
                .expect("audit sequence")
                .to_string();
            let copied_root = root.path().join("copied-audit");
            let copied = run(
                &app,
                &[
                    "skill",
                    "copy-audit-step",
                    "--source-step",
                    source_step,
                    "--workflow-id",
                    "native-test",
                    "--sequence",
                    &sequence,
                    "--action",
                    "compiled-copy",
                    "--audit-output",
                    copied_root.to_str().unwrap(),
                    "--reason",
                    "native command integration",
                    "--verified-by",
                    "native_commands.rs",
                ],
            );
            assert_eq!(copied.status.code(), Some(0), "{host}: {:?}", copied);
            assert!(copied_root.join("wf-native-test").is_dir(), "{host}");
        }
    }
}

#[test]
fn prompt_and_mcp_config_commands_keep_outputs_in_temp_root() {
    for (host, app) in hosts() {
        let root = TempRoot::new(host);
        let objective = root.path().join("objective.txt");
        std::fs::write(&objective, "Build a small test workflow.").unwrap();
        let prompt = run(
            &app,
            &[
                "agent",
                "prompt-plan",
                "--objective-file",
                objective.to_str().unwrap(),
            ],
        );
        assert_eq!(prompt.status.code(), Some(0), "{host}: {:?}", prompt);
        let payload = property_payload(&prompt);
        assert_eq!(payload["command"], "prompt-plan", "{host}");
        assert!(
            payload["prompt"]
                .as_str()
                .is_some_and(|text| text.contains("Build a small test workflow.")),
            "{host}"
        );

        let config = root.path().join("mcp.json");
        let generated = run(
            &app,
            &[
                "skill",
                "mcp",
                "generate-config",
                "--format",
                "vscode",
                "--output-file",
                config.to_str().unwrap(),
            ],
        );
        assert_eq!(generated.status.code(), Some(0), "{host}: {:?}", generated);
        let doc: Value = serde_json::from_slice(&std::fs::read(&config).unwrap()).unwrap();
        assert!(
            doc["servers"]
                .as_object()
                .is_some_and(|servers| !servers.is_empty()),
            "{host}"
        );

        if host == "rust" {
            check_bound_stdio(&doc);
        }

        let listing = run(&app, &["skill", "ls", root.path().to_str().unwrap()]);
        assert_eq!(listing.status.code(), Some(0), "{host}: {:?}", listing);
        let listing_text = String::from_utf8_lossy(&listing.stdout);
        assert!(
            listing_text.contains("objective.txt"),
            "{host}: {listing_text}"
        );
    }
}

#[test]
fn locked_skill_start_and_preflight_do_not_require_an_interpreter() {
    use serde_json::json;
    use std::fs;
    let temp = TempRoot::new("locked-skill");
    let app = Path::new(env!("CARGO_BIN_EXE_loom"));
    let version = json_lines(&run(app, &["--version"]))[0]["version"].clone();
    let root = temp.path().join("demo-skill");
    let assets = root.join("assets/so-workflow");
    fs::create_dir_all(&assets).unwrap();
    fs::write(root.join("SKILL.md"), "# Demo").unwrap();
    let lock = assets.join("so-package-lock.json");
    let mut manifest = json!({"resolved_version":"0.0.0-wrong","runtime_implementation_selection":{"new_beta_so_workflow":{"template":"assets/so-workflow/demo-skill--so-template.lua.json","runtime_binding":"rust-so"}}});
    fs::write(&lock, manifest.to_string()).unwrap();
    let demo = temp.path().join("demo");
    assert!(
        run(
            app,
            &["skill", "--schema-demo-output", demo.to_str().unwrap()]
        )
        .status
        .success()
    );
    let mut w: Value =
        serde_json::from_slice(&fs::read(demo.join("workflow.demo.json")).unwrap()).unwrap();
    w["ownerSkillSlug"] = json!("demo-skill");
    w["contractBinding"] = json!({"path":"assets/so-workflow/contract.json","assetRootInput":"target_skill_path","format":"json"});
    let tr = &mut w["nodes"]["transition.check"];
    tr["$kind"] = json!("command");
    tr["stepKind"] = json!("subagentCall");
    tr["outputPath"] = json!("answer");
    tr["command"] = json!({"kind":"tool","name":"review","parameters":{"resumeOutputKey":"answer.review","requiredInputs":["answer"],"outputBindings":{"copy":"$context:answer"}}});
    let fields=[("target_skill_path","string","caller"),("answer","boolean","agent"),("copy","boolean","agent")].map(|(path,kind,owner)|json!({"path":path,"type":kind,"owner":owner,"nullable":false,"description":path}));
    fs::write(assets.join("contract.json"),json!({"name":"review","inputs":{},"outputs":{},"default_assumptions":{},"context_fields":{"schemaVersion":"loom.context-fields.v1","fields":fields}}).to_string()).unwrap();
    let template = assets.join("demo-skill--so-template.lua.json");
    fs::write(&template, w.to_string()).unwrap();
    let file = temp.path().join("demo-skill--check.json");
    let file_name = file.to_str().unwrap();
    let start = [
        "skill",
        "start",
        "--skill-root",
        root.to_str().unwrap(),
        "--workflow-file",
        file_name,
    ];
    assert_eq!(run(app, &start).status.code(), Some(2));
    assert!(!file.exists());
    manifest["resolved_version"] = version;
    for (key, value) in [
        ("contract", json!("assets/so-workflow/other.json")),
        ("expression_language", json!("csharp")),
        ("expression_language_version", json!("5.3")),
        ("expression_language", json!(null)),
    ] {
        let mut invalid = manifest.clone();
        invalid["runtime_implementation_selection"]["new_beta_so_workflow"][key] = value;
        fs::write(&lock, invalid.to_string()).unwrap();
        assert_eq!(run(app, &start).status.code(), Some(2), "{key}");
        assert!(!file.exists());
    }
    let mut invalid = manifest.clone();
    let selection = &mut invalid["runtime_implementation_selection"];
    selection["beta_new_cli_and_mcp"] = json!("rust-only");
    selection["rust_absence_fallback"] = json!("dotnet");
    fs::write(&lock, invalid.to_string()).unwrap();
    assert_eq!(run(app, &start).status.code(), Some(2));
    assert!(!file.exists());
    // Older locks without the optional pins still start on their own host.
    fs::write(lock, manifest.to_string()).unwrap();
    let result = run(app, &start);
    assert_eq!(
        result.status.code(),
        Some(3),
        "{}",
        String::from_utf8_lossy(&result.stdout)
    );
    let boundary = property_payload(&result);
    let pair = &boundary["pending_waits"][0];
    assert_eq!(pair["transition_id"], "transition.check");
    assert!(pair["wait_id"].is_string());
    assert_eq!(boundary["wait_id"], pair["wait_id"]);
    let before = fs::read(&file).unwrap();
    assert_eq!(run(app, &start).status.code(), Some(2));
    let result = temp.path().join("result.json");
    let mut check = [
        "skill",
        "preflight",
        "--workflow-file",
        file_name,
        "--result-file",
        result.to_str().unwrap(),
    ];
    let mut envelope = pair.clone();
    for (review, expected) in [
        (json!({}), 2),
        (json!({"review":null}), 2),
        (json!({"review":false}), 0),
    ] {
        envelope["payload"] = json!({"answer":review});
        fs::write(&result, envelope.to_string()).unwrap();
        let pre = run(app, &check);
        assert_eq!(
            pre.status.code(),
            Some(expected),
            "{}",
            String::from_utf8_lossy(&pre.stdout)
        );
        assert_eq!(fs::read(&file).unwrap(), before);
    }
    check[1] = "resume";
    let done = run(app, &check);
    assert!(
        done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stdout)
    );
    let bytes = fs::read(&file).unwrap();
    let state: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(state["context"]["answer"], false);
    assert_eq!(state["context"]["copy"], false);
    assert_eq!(run(app, &check).status.code(), Some(2));
    assert_eq!(fs::read(&file).unwrap(), bytes);
    assert_eq!(fs::read_to_string(template).unwrap(), w.to_string());
}
