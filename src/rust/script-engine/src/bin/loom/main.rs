#![recursion_limit = "256"]
use serde_json::{Value as V, json};
use std::{env, fs, io::Write, path::Path, process::ExitCode};
use techne_loom_script_engine::{
    ContextCatalog, EvalLimits, compile_source, eval_authoring_json, eval_bool_with_context,
    journal,
};
mod ask;
mod cli;
mod events;
mod feedback;
mod fragment;
mod handoff;
mod http;
mod local;
mod mcp;
mod memory;
mod native;
mod offline;
#[cfg(test)]
mod output_tests;
mod phase;
mod plan;
mod process;
mod progress;
mod render;
mod reuse;
mod session;
mod snapshot;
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
    if !journal::valid_operation(operation_id) {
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
#[derive(Clone, Copy, PartialEq)]
enum Surface {
    Cli,
    Mcp,
    Legacy,
}

fn run(args: &[String]) -> Result<V> {
    execute_command(args, Surface::Mcp)
}

fn execute_command(args: &[String], surface: Surface) -> Result<V> {
    if args.first().is_some_and(|v| v == "ask") {
        return ask::run(&args[1..]);
    }
    let root = env::current_exe()?.parent().unwrap().to_owned();
    if args == ["--capabilities"] {
        let mut capabilities: V =
            serde_json::from_str(include_str!("../../../../../loom-capabilities.json"))?;
        capabilities["skill"]
            .as_array_mut()
            .unwrap()
            .push(json!("start"));
        for module in ["agent", "skill"] {
            capabilities[module]
                .as_array_mut()
                .unwrap()
                .extend([json!("preflight"), json!("migrate-workflow")]);
        }
        return Ok(json!({"implementation":"rust","version":VERSION,"capabilities":capabilities}));
    }
    if args == ["--version"] {
        return Ok(json!({"implementation":"rust","version":VERSION,"lua":"5.4","abi":1}));
    }
    if args == ["--guide"] {
        let docs = root.join("docs").join("en");
        let guide = docs.join("loom-guide.md");
        let contracts = docs.join("contracts");
        let index = contracts.join("index.md");
        let builder = contracts.join("workflow-builder.lua");
        for file in [&guide, &index, &builder] {
            if fs::read_to_string(file)?.trim().is_empty() {
                return Err("missing guide content".into());
            }
        }
        return Ok(
            json!({"version":VERSION,"implementation":"rust","docs_root":guide.parent(),"guide_path":guide,
                "contract_docs_root":contracts,"contract_index_path":index,"builder_template_path":builder}),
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
    const REUSE: [&str; 3] = [
        "--reuse-audit-step",
        "--reuse-audit-reason",
        "--reuse-audit-verified-by",
    ];
    let mut options = std::collections::BTreeMap::new();
    for pair in rest.chunks(2) {
        let [key, value] = pair else {
            return Err("missing option value".into());
        };
        let supported = (module == "skill"
            && surface == Surface::Cli
            && matches!(cmd.as_str(), "run" | "resume")
            && REUSE.contains(&key.as_str()))
            || match cmd.as_str() {
                "--workflow-script" => matches!(
                    key.as_str(),
                    "--mode"
                        | "--input-file"
                        | "--output-file"
                        | "--audit-output"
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
                _ => {
                    key == "--workflow-file" || (surface == Surface::Mcp && key == "--operation-id")
                }
            };
        if !supported || options.insert(key.as_str(), value.as_str()).is_some() {
            return Err(format!("unexpected option {key}").into());
        }
    }
    let reuse_requested = REUSE.iter().any(|key| options.contains_key(key));
    if reuse_requested
        && REUSE
            .iter()
            .any(|key| options.get(key).is_none_or(|value| value.trim().is_empty()))
    {
        return Err("audit reuse requires a step, reason, and verifier".into());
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
        workflow::validate_file(&w, Path::new(output))?;
        let mut verification_report = V::Null;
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
            verification_report = json!({"passed":passed,"modelMatched":w==reference,"testCases":report["testCases"],"runtimeEvidenceObserved":false});
            if output == verification {
                return Err("verification and workflow paths overlap".into());
            }
            save(Path::new(verification), &verification_report, true)?;
            if !passed {
                return Err("verification failed".into());
            }
        }
        if surface == Surface::Cli {
            let mode = get("--mode")?;
            let output = std::path::absolute(output)?;
            let action = match (module.as_str(), mode) {
                ("agent", _) => "compiled",
                (_, "edit") => "script-edited",
                _ => "script-built",
            };
            let audit = render::write(
                &w,
                module,
                action,
                &output,
                options.get("--audit-output").map(Path::new),
            )?;
            let response = json!({"status":"succeeded","mode":mode,"base_workflow_file":options.get("--base-workflow-file").map(std::path::absolute).transpose()?,
                "entry_point":if mode=="edit" {"Edit"}else{"Build"},"runtime_binding":binding,
                "script_file":std::path::absolute(get("--script-file")?)?,"input_file":std::path::absolute(get("--input-file")?)?,
                "output_file":output,"model_validation":"passed","compile_validation":"passed",
                "compile_audit_path":audit["audit_artifacts"]["step_directory"],"audit_artifacts":audit["audit_artifacts"],"verification":verification_report});
            save(&output, &w, true)?;
            return Ok(response);
        }
        save(Path::new(output), &w, true)?;
        return Ok(json!({"workflow_file":output,"status":w["status"]}));
    }
    if surface != Surface::Cli
        && options.contains_key("--audit-output")
        && !options.contains_key("--operation-id")
    {
        return Err("audit output requires --operation-id".into());
    }
    let path = Path::new(get("--workflow-file")?);
    if surface == Surface::Cli {
        for key in [
            "--workflow-file",
            "--context-file",
            "--result-file",
            "--offline-submission-file",
        ] {
            if let Some(value) = options.get(key) {
                cli::require_file(key, value)?;
            }
        }
    }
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
    // The sidecar lock survives atomic generation replacement. Hold it until
    // the event projection and any operation audit have also been persisted.
    let _generation_lock = if matches!(cmd.as_str(), "run" | "resume") {
        let mut name = path.as_os_str().to_owned();
        name.push(".lock");
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(name)?;
        file.try_lock()?;
        Some(file)
    } else {
        None
    };
    let writer = if _generation_lock.is_some() {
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
    let catalog = match workflow::validate(&w, binding).and_then(|catalog| {
        workflow::validate_file(&w, path)?;
        Ok(catalog)
    }) {
        Ok(catalog) => catalog,
        Err(error)
            if surface != Surface::Cli
                && cmd == "compile"
                && options.contains_key("--operation-id") =>
        {
            let operation_id = options.get("--operation-id").copied().unwrap();
            if !journal::valid_operation(operation_id) {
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
    let operation = options.get("--operation-id").copied();
    let audit_root = options.get("--audit-output").map(Path::new);
    let response = |w: &V| -> Result<V> {
        match surface {
            Surface::Mcp => mcp::execution_result(
                module,
                w,
                get("--workflow-file")?,
                operation.unwrap_or_default(),
            ),
            Surface::Cli => cli::output(w, module, cmd, path, audit_root),
            Surface::Legacy => Ok(summary(w)),
        }
    };
    match cmd.as_str() {
        "compile" => {
            if surface == Surface::Cli {
                return cli::compile(&w, module, path, audit_root);
            }
            if let Some(operation_id) = options.get("--operation-id").copied() {
                if !journal::valid_operation(operation_id) {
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
            let audit = options
                .get("--audit-output")
                .zip(operation)
                .map(|(directory, id)| events::audit_path(directory, id))
                .transpose()?;
            let mut request = json!({"command":cmd,"result":result,"context":context_delta,"askId":ask_id,"offline":offline_input});
            if reuse_requested {
                request["auditReuse"] = json!(REUSE.map(|key| options[key]));
            }
            if surface != Surface::Legacy {
                request["protocol"] = json!(if surface == Surface::Cli {
                    "cli"
                } else {
                    "mcp"
                });
            }
            if let Some(id) = operation {
                if !journal::valid_operation(id) {
                    return Err("invalid operation id".into());
                }
                if let Some(prior) = w["operationLedger"].get(id) {
                    match journal::replay(
                        prior["request"] == request,
                        false,
                        true,
                        prior["response"].is_object(),
                    ) {
                        journal::Replay::Reuse => {}
                        journal::Replay::Conflict => {
                            return Err("operation id used for different input".into());
                        }
                        _ => return Err("operation result is missing or invalid".into()),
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
            let mut progress = Vec::new();
            workflow::advance(
                &mut w,
                catalog,
                result.clone(),
                surface == Surface::Cli && module == "skill",
                &mut |tick| {
                    if surface == Surface::Cli {
                        progress.push(cli::active(tick, path, audit_root)?);
                    }
                    Ok(())
                },
            )?;

            if ask::pending(&w).is_some()
                && w["activeWaitGroups"][0]["entries"][0]["askId"].is_null()
            {
                let session = ask::start_workflow(&w, path)?;
                w["activeWaitGroups"][0]["entries"][0]["askId"] = session["askId"].clone();
                endpoint = Some(session);
            }
            let changed = before != w;
            if changed {
                workflow::validate(&w, binding)?;
                #[cfg(not(windows))]
                if read(get("--workflow-file")?)? != before {
                    return Err("workflow changed".into());
                }
                w["lastActivityUtc"] = json!(ask::utc_text(ask::now_seconds()));
                events::append(&mut w, &before, path, operation)?;
            }
            let mut output = response(&w)?;
            if !progress.is_empty() {
                progress.append(output["frames"].as_array_mut().ok_or("missing boundary")?);
                output["frames"] = V::Array(progress);
            }
            if reuse_requested {
                reuse::apply(args, &mut output)?;
            }
            if changed {
                if let Some(id) = operation {
                    let entry = json!({"request":request,"response":output});
                    if w.get("operationLedger").is_none() {
                        w["operationLedger"] = json!({})
                    }
                    w["operationLedger"]
                        .as_object_mut()
                        .ok_or("invalid operation ledger")?
                        .insert(id.to_string(), entry);
                }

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
            // A one-use pairing secret belongs only to the initiating response.
            if let Some(session) = endpoint {
                match surface {
                    Surface::Cli => cli::attach_ask(&mut output, module, session),
                    Surface::Mcp => output["ask_user_endpoints"] = json!([session]),
                    Surface::Legacy => output["ask"] = session,
                }
            }
            return Ok(output);
        }
        _ => return Err("unsupported command".into()),
    }
    response(&w)
}
const USAGE: &str =
    "Usage: loom --guide | --help | ask <start|result|wait> [options] | progress append [options]
       loom --capabilities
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
        "help" | "--help" | "-h" => println!("{USAGE}\nUse loom --version to identify the runtime and Lua ABI."),
        "--version" | "--guide" | "--capabilities" if !rest.is_empty() => {
            eprintln!("The {route} command accepts no additional arguments.");
            return ExitCode::from(2);
        }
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
compile, run and resume accept [--operation-id <id> [--audit-output <path>]].
Use loom --capabilities for all module commands, including fragment-design, --patch, --schema-demo-output, inspect-workflow-fragment, inspect-contract-fragment, preflight, skeleton-check, phase-compile, merge and impact. Use --model-view for compact audit references.
For an unstarted .NET source graph use migrate-workflow --input-file SOURCE --auto --output-file NEW.
For exact reviewed translations replace --auto with --bindings-file REVIEW.
Workflow output follows the module contract (exit 3 on wait, 2 on error). Use --output-format rust-v1 only for legacy consumers."
        ),
        "agent" | "skill" | "--version" | "--guide" | "--capabilities" | "ask" => return dispatch(&args),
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
        && matches!(command.as_str(), "mcp" | "--mcp")
        && transport == "stdio"
    {
        return match native::verify_mcp(module).and_then(|_| mcp::serve(module)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::from(2)
            }
        };
    }
    if let [module, cmd, rest @ ..] = args
        && module == "agent"
        && matches!(cmd.as_str(), "run" | "resume")
        && rest.iter().any(|s| s == "--session-dir")
        && !rest.iter().any(|s| s == "--workflow-file")
    {
        return session::dispatch(cmd, rest).unwrap_or_else(|e| cli::failure(args, e.as_ref()));
    }
    if let [module, cmd, rest @ ..] = args
        && matches!(module.as_str(), "agent" | "skill")
        && native::handles(cmd, rest)
    {
        return native::dispatch(module, cmd, rest)
            .unwrap_or_else(|e| cli::failure(args, e.as_ref()));
    }
    let workflow = matches!(args, [module,cmd,..] if matches!(module.as_str(),"agent"|"skill") && matches!(cmd.as_str(),"--workflow-script"|"compile"|"run"|"resume"|"status"));
    let mut command = args.to_owned();
    let mut model_view = false;
    let mut workspace = None;
    if workflow {
        let mut i = 2;
        while i < command.len() {
            match command[i].as_str() {
                "--model-view" if !model_view => {
                    command.remove(i);
                    model_view = true;
                    continue;
                }
                "--workspace-root" if workspace.is_none() && i + 1 < command.len() => {
                    let path = std::path::PathBuf::from(&command[i + 1]);
                    if let Err(e) = native::outside(&path) {
                        return cli::failure(args, e.as_ref());
                    }
                    workspace = Some(path);
                    command.drain(i..i + 2);
                    continue;
                }
                "--wait-for-ask" if command.get(i + 1).is_none_or(|s| s.starts_with("--")) => {
                    command.insert(i + 1, "true".into());
                }
                _ => {}
            }
            i += 2;
        }
        if args[1] == "--workflow-script" && !command.iter().any(|s| s == "--mode") {
            command.extend(["--mode".into(), "build".into()]);
        }
    }
    let mut surface = if workflow {
        Surface::Cli
    } else {
        Surface::Legacy
    };
    if workflow
        && let Some(i) = command[2..]
            .chunks(2)
            .position(|a| a == ["--output-format", "rust-v1"])
    {
        command.drain((2 + i * 2)..(4 + i * 2));
        surface = Surface::Legacy;
    }
    if args.first().is_some_and(|v| v == "ask") {
        return cli::print(
            "agent",
            &cli::standalone_ask(execute_command(&command, surface)),
        );
    }
    match execute_command(&command, surface) {
        Ok(v) if args == ["--guide"] => cli::print("guide", &v),
        Ok(mut v) if surface == Surface::Cli => {
            if let Some(root) = workspace
                && let Err(e) = native::mirror(&mut v, &root)
            {
                return cli::failure(args, e.as_ref());
            }
            if model_view {
                cli::model_view(&mut v);
            }
            cli::print(&args[0], &v)
        }
        Err(e) if surface == Surface::Cli => cli::failure(args, e.as_ref()),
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
