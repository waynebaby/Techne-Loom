use serde_json::{Value as V, json};
use std::{env, fs, io::Write, path::Path, process::ExitCode};
use techne_loom_script_engine::{
    ContextCatalog, EvalLimits, compile_source, eval_authoring_json, eval_bool_with_context,
};
mod ask;
mod events;
mod mcp;
mod offline;
mod progress;
mod workflow;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const VERSION: &str = match option_env!("LOOM_PACKAGE_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};
fn read(path: &str) -> Result<V> {
    Ok(serde_json::from_reader(fs::File::open(path)?)?)
}
fn read_context_delta(path: &str) -> Result<serde_json::Map<String, V>> {
    let value = read(path)?;
    value.as_object().cloned().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "context_file must contain a JSON object",
        )
        .into()
    })
}
fn field<'a>(v: &'a V, key: &str) -> Result<&'a str> {
    v[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("missing or invalid {key}").into())
}
fn save(path: &Path, v: &V, new: bool) -> Result<()> {
    replace(path, new, |file| {
        serde_json::to_writer_pretty(&mut *file, v)?;
        file.write_all(b"\n")?;
        Ok(())
    })
}

fn replace(path: &Path, new: bool, write: impl FnOnce(&mut fs::File) -> Result<()>) -> Result<()> {
    let mut name = path.as_os_str().to_owned();
    name.push(format!(".loom-{}.tmp", std::process::id()));
    let temp = Path::new(&name);
    let mut file = fs::File::create_new(temp)?;
    let result = (|| -> Result<()> {
        write(&mut file)?;
        file.sync_all()?;
        drop(file);
        if new {
            fs::hard_link(temp, path)?;
        } else {
            ask::replace_file(temp, path)?;
        }
        Ok(())
    })();
    let _ = fs::remove_file(temp);
    result
}
fn compile_feedback_response(
    workflow_file: &Path,
    binding: &str,
    operation_id: &str,
    audit_output: Option<&str>,
    status: &str,
    diagnostics: Vec<V>,
) -> Result<V> {
    if !operation_id
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err("invalid compile operation id".into());
    }
    let feedback = json!({
        "product": if binding == "rust-ao" { "agent-orchestrator" } else { "skill-orchestrator" },
        "runtime": binding,
        "status": status,
        "workflowPath": workflow_file,
        "diagnostics": diagnostics
    });
    let feedback_file = if let Some(directory) = audit_output.filter(|path| !path.trim().is_empty())
    {
        fs::create_dir_all(directory)?;
        let output_directory = Path::new(directory).canonicalize()?;
        let feedback_path = output_directory.join(format!("{operation_id}.compile-feedback.json"));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&feedback_path)?;
        serde_json::to_writer_pretty(&mut file, &feedback)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        Some(feedback_path)
    } else {
        None
    };
    Ok(json!({
        "operation_id": operation_id,
        "status": if status == "succeeded" { "completed" } else { "failed" },
        "workflow_file": workflow_file,
        "compile_feedback": feedback,
        "artifact_manifest": {"compile_feedback_file": feedback_file}
    }))
}
fn run(args: &[String]) -> Result<V> {
    if args.first().is_some_and(|v| v == "ask") {
        return ask::run(&args[1..]);
    }
    let root = env::current_exe()?.parent().unwrap().to_owned();
    if args == ["--version"] {
        return Ok(json!({"implementation":"rust","version":VERSION,"lua":"5.4","abi":1}));
    }
    if args == ["--guide"] {
        let guide = root.join("docs/en/loom-guide.md");
        fs::read_to_string(&guide)?;
        return Ok(
            json!({"version":VERSION,"implementation":"rust","docs_root":guide.parent(),"guide_path":guide}),
        );
    }
    let [module, cmd, rest @ ..] = args else {
        return Err("expected agent or skill command".into());
    };
    let binding = match module.as_str() {
        "agent" => "rust-ao",
        "skill" => "rust-so",
        _ => return Err("unsupported module".into()),
    };
    let mut options = std::collections::BTreeMap::new();
    for pair in rest.chunks(2) {
        let [key, value] = pair else {
            return Err("missing option value".into());
        };
        let supported = match cmd.as_str() {
            "--workflow-script" => matches!(
                key.as_str(),
                "--mode"
                    | "--input-file"
                    | "--output-file"
                    | "--script-file"
                    | "--base-workflow-file"
                    | "--verify-script"
                    | "--reference-workflow-file"
                    | "--verification-output-file"
            ),
            "resume" => matches!(
                key.as_str(),
                "--workflow-file"
                    | "--offline-submission-file"
                    | "--ask-id"
                    | "--wait-for-ask"
                    | "--wait-timeout-seconds"
                    | "--audit-output"
                    | "--result-file"
                    | "--operation-id"
            ),
            "run" => matches!(
                key.as_str(),
                "--workflow-file" | "--operation-id" | "--context-file" | "--audit-output"
            ),
            "compile" => matches!(
                key.as_str(),
                "--workflow-file" | "--operation-id" | "--audit-output"
            ),
            _ => key == "--workflow-file",
        };
        if !supported || options.insert(key.as_str(), value.as_str()).is_some() {
            return Err(format!("unexpected option {key}").into());
        }
    }
    let get = |key: &str| {
        options
            .get(key)
            .copied()
            .ok_or_else(|| format!("missing {key}"))
    };
    if cmd == "--workflow-script" {
        let mut input = read(get("--input-file")?)?;
        let b = &input["scriptBinding"];
        if b["language"] != "lua"
            || b["languageVersion"] != "5.4"
            || b.get("contractId")
                .is_some_and(|x| x != "loom.workflow-script")
            || b.get("contractVersion").is_some_and(|x| x != "1")
        {
            return Err("LOOM.SCRIPT.BINDING.UNSUPPORTED".into());
        }
        for (key, value) in [("runtimeBinding", binding), ("runtimeVersion", VERSION)] {
            if input.get(key).is_some_and(|v| v != value) {
                return Err(format!("incompatible {key}").into());
            }
            input[key] = json!(value);
        }
        let (call, params) = match get("--mode")? {
            "build" if !options.contains_key("--base-workflow-file") => {
                ("Build(input)", json!({"input":input}))
            }
            "edit" => {
                let base = read(get("--base-workflow-file")?)?;
                workflow::validate(&base, binding)?;
                if !matches!(base["status"].as_str(), Some("drafting" | "readyToStart")) {
                    return Err("cannot edit active workflow".into());
                }
                (
                    "Edit(workflow,input)",
                    json!({"workflow":base,"input":input}),
                )
            }
            _ => return Err("unsupported authoring mode".into()),
        };
        let execute = |path: &str, call: &str, params: V| -> Result<V> {
            let source = format!("{}\nreturn {call}", fs::read_to_string(path)?);
            Ok(serde_json::from_str(&eval_authoring_json(
                &source,
                &params.to_string(),
                EvalLimits::default(),
            )?)?)
        };
        let w = execute(get("--script-file")?, call, params)?;
        workflow::validate(&w, binding)?;
        if !matches!(field(&w, "status")?, "readyToStart" | "drafting")
            || w["currentNodeId"] != w["startNodeId"]
            || ["history", "activeWaitGroups", "fanoutCancellationSignals"]
                .iter()
                .any(|k| {
                    w.get(k)
                        .is_some_and(|v| v.as_array().is_none_or(|a| !a.is_empty()))
                })
            || w.get("operationLedger").is_some()
        {
            return Err("authoring cannot supply execution state".into());
        }
        let output = get("--output-file")?;
        if options.contains_key("--verify-script")
            || options.contains_key("--reference-workflow-file")
            || options.contains_key("--verification-output-file")
        {
            let reference = read(get("--reference-workflow-file")?)?;
            workflow::validate(&reference, binding)?;
            let report = execute(
                get("--verify-script")?,
                "Verify(actual,reference,model)",
                json!({"actual":w,"reference":reference,"model":{"runtimeBinding":binding,"runtimeVersion":VERSION}}),
            )?;
            let passed = w == reference
                && report["passed"] == true
                && report
                    .get("failures")
                    .is_none_or(|x| x.as_array().is_some_and(Vec::is_empty))
                && report.get("testCases").is_some_and(|x| {
                    x.as_array().is_some_and(|a| {
                        a.iter()
                            .any(|t| t["skipped"] != true && t["passed"] == true)
                            && a.iter()
                                .all(|t| t["passed"] == true || t["skipped"] == true)
                    })
                });
            let verification = get("--verification-output-file")?;
            if output == verification {
                return Err("verification and workflow paths overlap".into());
            }
            save(
                Path::new(verification),
                &json!({"passed":passed,"modelMatched":w==reference,"testCases":report["testCases"],"runtimeEvidenceObserved":false}),
                true,
            )?;
            if !passed {
                return Err("verification failed".into());
            }
        }
        save(Path::new(output), &w, true)?;
        return Ok(json!({"workflow_file":output,"status":w["status"]}));
    }
    if options.contains_key("--audit-output") && !options.contains_key("--operation-id") {
        return Err("audit output requires --operation-id".into());
    }
    let path = Path::new(get("--workflow-file")?);
    if cmd == "resume"
        && ["--result-file", "--ask-id", "--offline-submission-file"]
            .iter()
            .filter(|k| options.contains_key(**k))
            .count()
            != 1
    {
        return Err("resume requires exactly one input".into());
    }
    if options.contains_key("--wait-for-ask") || options.contains_key("--wait-timeout-seconds") {
        let id = get("--ask-id")?;
        let wait = get("--wait-for-ask")?.parse::<bool>()?;
        if options.contains_key("--result-file")
            || (!wait && options.contains_key("--wait-timeout-seconds"))
        {
            return Err("invalid Ask wait arguments".into());
        }
        if wait {
            let seconds = options
                .get("--wait-timeout-seconds")
                .copied()
                .unwrap_or("300")
                .parse::<u64>()?;
            let snapshot = read(get("--workflow-file")?)?;
            workflow::validate(&snapshot, binding)?;
            if options
                .get("--operation-id")
                .is_none_or(|op| snapshot["operationLedger"].get(*op).is_none())
            {
                ask::wait_workflow(&snapshot, path, id, seconds)?;
            }
        }
    }
    // Lock the current generation before reading. A second writer opening the
    // replacement file sees the completed generation, never a partial write.
    let writer = if matches!(cmd.as_str(), "run" | "resume") {
        let file = fs::OpenOptions::new().read(true).write(true).open(path)?;
        file.try_lock()?;
        Some(file)
    } else {
        None
    };
    let mut w = match &writer {
        Some(file) => serde_json::from_reader(file)?,
        None => read(get("--workflow-file")?)?,
    };
    let before = w.clone();
    let context_delta = if cmd == "run" {
        options
            .get("--context-file")
            .map(|path| read_context_delta(path))
            .transpose()?
    } else {
        None
    };
    if let Some(delta) = &context_delta {
        let context = w["context"]
            .as_object_mut()
            .ok_or("workflow context must be a JSON object")?;
        for (key, value) in delta {
            context.insert(key.clone(), value.clone());
        }
    }
    let catalog = match workflow::validate(&w, binding) {
        Ok(catalog) => catalog,
        Err(error) if cmd == "compile" && options.contains_key("--operation-id") => {
            let operation_id = options.get("--operation-id").copied().unwrap();
            if operation_id.trim().is_empty() || operation_id.len() > 128 {
                return Err("invalid operation id".into());
            }
            let diagnostic = json!({
                "ruleId": "LOOM.COMPILE.VALIDATION",
                "code": "LOOM.COMPILE.VALIDATION",
                "category": "validation",
                "severity": "error",
                "message": error.to_string(),
                "location": path,
                "suggestedFix": "Correct the workflow definition and run compile again.",
                "phase": "validate"
            });
            return compile_feedback_response(
                path,
                binding,
                operation_id,
                options.get("--audit-output").copied(),
                "failed",
                vec![diagnostic],
            );
        }
        Err(error) => return Err(error),
    };
    let mut endpoint = None;
    let summary = |w: &V| json!({"status":w["status"],"currentNodeId":w["currentNodeId"],"activeWaitGroups":w["activeWaitGroups"],"workflow_file":path});
    match cmd.as_str() {
        "compile" => {
            if let Some(operation_id) = options.get("--operation-id").copied() {
                if operation_id.trim().is_empty() || operation_id.len() > 128 {
                    return Err("invalid operation id".into());
                }
                return compile_feedback_response(
                    path,
                    binding,
                    operation_id,
                    options.get("--audit-output").copied(),
                    "succeeded",
                    Vec::new(),
                );
            }
        }
        "status" => {}
        "run" | "resume" => {
            let ask_id = options.get("--ask-id").copied();
            let offline_input = options
                .get("--offline-submission-file")
                .map(|path| read(path))
                .transpose()?;
            let mut result = if cmd == "resume" && ask_id.is_none() && offline_input.is_none() {
                Some(read(get("--result-file")?)?)
            } else {
                None
            };
            let operation = options.get("--operation-id").copied();
            let audit = options
                .get("--audit-output")
                .map(|directory| events::audit_path(directory, operation.unwrap_or_default()))
                .transpose()?;
            let request = json!({"command":cmd,"result":result,"context":context_delta,"askId":ask_id,"offline":offline_input});
            if let Some(id) = operation {
                if id.trim().is_empty() || id.len() > 128 {
                    return Err("invalid operation id".into());
                }
                if let Some(prior) = w["operationLedger"].get(id) {
                    if prior["request"] != request {
                        return Err("operation id used for different input".into());
                    }
                    events::project(path, &w)?;
                    if let Some(output) = &audit {
                        let event = w["executionEvents"]
                            .as_array()
                            .and_then(|events| {
                                events.iter().find(|event| event["operation_id"] == id)
                            })
                            .ok_or("operation predates execution audits")?;
                        events::audit(output, event)?;
                    }
                    return Ok(prior["response"].clone());
                }
            }
            if audit.as_ref().is_some_and(|p| p.exists()) {
                return Err("operation audit already exists".into());
            }
            if let Some(id) = ask_id {
                result = Some(ask::workflow_result(&w, path, id)?);
            } else if let Some(input) = offline_input {
                result = Some(offline::resume(&w, path, &input)?);
            } else if cmd == "resume" && ask::pending(&w).is_some() {
                return Err("askUser requires a verified owner receipt".into());
            }
            workflow::advance(&mut w, catalog, result)?;
            if ask::pending(&w).is_some()
                && w["activeWaitGroups"][0]["entries"][0]["askId"].is_null()
            {
                let session = ask::start_workflow(&w, path)?;
                w["activeWaitGroups"][0]["entries"][0]["askId"] = session["askId"].clone();
                endpoint = Some(session);
            }
            if before != w {
                if let Some(id) = operation {
                    let entry = json!({"request":request,"response":summary(&w)});
                    if w.get("operationLedger").is_none() {
                        w["operationLedger"] = json!({})
                    }
                    w["operationLedger"]
                        .as_object_mut()
                        .ok_or("invalid operation ledger")?
                        .insert(id.to_string(), entry);
                }
                workflow::validate(&w, binding)?;
                #[cfg(not(windows))]
                if read(get("--workflow-file")?)? != before {
                    return Err("workflow changed".into());
                }
                events::append(&mut w, &before, path, operation)?;
                save(path, &w, false)?;
                events::project(path, &w)?;
                if let Some(output) = &audit {
                    let event = w["executionEvents"]
                        .as_array()
                        .and_then(|events| events.last())
                        .ok_or("missing execution audit")?;
                    events::audit(output, event)?;
                }
            }
        }
        _ => return Err("unsupported command".into()),
    }
    let mut response = summary(&w);
    if let Some(session) = endpoint {
        response["ask"] = session;
    }
    Ok(response)
}
const USAGE: &str =
    "Usage: loom --guide | --help | ask <start|result|wait> [options] | progress append [options]
       loom agent <Agent Orchestrator command> [options]
       loom skill <Skill Orchestrator command> [options]

Ask is the single workflow-independent question entry point. Agent and skill
workflow commands are available under their respective subcommands.";
const ASK_USAGE: &str = "Usage: loom ask <start|result|wait> [options]
  start --contract-file <path>
  result --ask-id <id>
  wait --ask-id <id> [--wait-timeout-seconds <seconds>]";
const PROGRESS_USAGE: &str = "Usage: loom progress append --entry-file <path> --output-root <path>
Appends a validated UTF-8 entry to <output-root>/progress-report.md.";
fn main() -> ExitCode {
    let args = env::args().skip(1).collect::<Vec<_>>();
    let (route, rest) = args
        .split_first()
        .map_or(("--help", &[][..]), |(a, b)| (a.as_str(), b));
    let help = rest.is_empty() || rest.iter().any(|s| matches!(s.as_str(), "--help" | "-h"));
    let sub = rest.first().map_or("", String::as_str);
    match route {
        "--ask-user-worker" if rest.is_empty() => {
            return match ask::serve_worker() {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    eprintln!("{e}");
                    ExitCode::FAILURE
                }
            };
        }
        "help" | "--help" | "-h" => println!("{USAGE}"),
        "ask" if help || sub == "help" => println!("{ASK_USAGE}"),
        "ask" if !matches!(sub, "start" | "result" | "wait") => {
            eprintln!("Unknown ask command '{sub}'.\n{ASK_USAGE}");
            return ExitCode::from(2);
        }
        "progress" if help || sub == "help" => println!("{PROGRESS_USAGE}"),
        "progress" if sub != "append" => {
            eprintln!("Unknown progress command '{sub}'.\n{PROGRESS_USAGE}");
            return ExitCode::from(2);
        }
        "agent" | "skill" if sub == "ask" => {
            eprintln!(
                "Standalone questions are available only through the top-level 'loom ask' command."
            );
            return ExitCode::from(2);
        }
        "agent" | "skill" if sub == "--guide" => {
            eprintln!("Use the unified top-level 'loom --guide' command.");
            return ExitCode::from(2);
        }
        "progress" => match progress::append(rest) {
            Ok(uri) => println!("{uri}"),
            Err(e) => {
                eprintln!("loom progress append: {e}");
                return ExitCode::FAILURE;
            }
        },
        "agent" | "skill" if help => println!(
            "Usage: loom {route} --help | mcp stdio | --workflow-script --mode build|edit --input-file <path> --output-file <path> --script-file <path> [--base-workflow-file <path>] | compile --workflow-file <path> | run --workflow-file <path> [--context-file <path>] | resume --workflow-file <path> (--result-file <path> | --ask-id <id> | --offline-submission-file <path>) [--wait-for-ask true|false] [--wait-timeout-seconds <seconds>] | status --workflow-file <path>
compile, run and resume accept [--operation-id <id> [--audit-output <path>]]."
        ),
        "agent" | "skill" | "--version" | "--guide" | "ask" => return dispatch(&args),
        _ => {
            eprintln!("Unknown command '{route}'.\n{USAGE}");
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}
fn dispatch(args: &[String]) -> ExitCode {
    if let [module, command, transport] = args
        && matches!(module.as_str(), "agent" | "skill")
        && command == "mcp"
        && transport == "stdio"
    {
        return match mcp::serve(module) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::from(2)
            }
        };
    }
    match run(args) {
        Ok(v) => {
            println!("{v}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{}", json!({"error":e.to_string()}));
            ExitCode::from(2)
        }
    }
}

#[test]
fn interrupted_write_preserves_previous_generation() {
    let path = env::temp_dir().join(format!("loom-interruption-{}.json", std::process::id()));
    save(&path, &json!({"version":1}), true).unwrap();
    let failure = replace(&path, false, |file| {
        file.write_all(b"{")?;
        file.sync_all()?;
        Err("simulated interruption".into())
    });
    assert!(failure.is_err());
    assert_eq!(read(path.to_str().unwrap()).unwrap(), json!({"version":1}));
    save(&path, &json!({"version":2}), false).unwrap();
    fs::remove_file(path).unwrap();
}
