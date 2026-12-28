use serde_json::{Value as V, json};
use std::{env, fs, io::Write, path::Path, process::ExitCode};
use techne_loom_script_engine::{
    ContextCatalog, EvalLimits, compile_source, eval_authoring_json, eval_bool_with_context,
};
mod mcp;
mod workflow;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const VERSION: &str = match option_env!("LOOM_PACKAGE_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};
fn read(path: &str) -> Result<V> {
    Ok(serde_json::from_reader(fs::File::open(path)?)?)
}
fn field<'a>(v: &'a V, key: &str) -> Result<&'a str> {
    v[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("missing or invalid {key}").into())
}
fn save(path: &Path, v: &V, new: bool) -> Result<()> {
    let temp = path.with_extension(format!("loom-{}.tmp", std::process::id()));
    let mut file = fs::File::create_new(&temp)?;
    let result = (|| -> Result<()> {
        serde_json::to_writer_pretty(&mut file, v)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        drop(file);
        if new {
            fs::hard_link(&temp, path)?;
        } else {
            fs::rename(&temp, path)?;
        }
        Ok(())
    })();
    let _ = fs::remove_file(temp);
    result
}
fn run(args: &[String]) -> Result<V> {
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
                "--workflow-file" | "--result-file" | "--operation-id"
            ),
            "run" => matches!(key.as_str(), "--workflow-file" | "--operation-id"),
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
    let path = Path::new(get("--workflow-file")?);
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
    let catalog = workflow::validate(&w, binding)?;
    let summary = |w: &V| json!({"status":w["status"],"currentNodeId":w["currentNodeId"],"activeWaitGroups":w["activeWaitGroups"],"workflow_file":path});
    match cmd.as_str() {
        "compile" | "status" => {}
        "run" | "resume" => {
            let result = if cmd == "resume" {
                Some(read(get("--result-file")?)?)
            } else {
                None
            };
            let operation = options.get("--operation-id").copied();
            let request = json!({"command":cmd,"result":result});
            if let Some(id) = operation {
                if id.trim().is_empty() || id.len() > 128 {
                    return Err("invalid operation id".into());
                }
                if let Some(prior) = w["operationLedger"].get(id) {
                    if prior["request"] != request {
                        return Err("operation id used for different input".into());
                    }
                    return Ok(prior["response"].clone());
                }
            }
            let before = w.clone();
            workflow::advance(&mut w, catalog, result)?;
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
                save(path, &w, false)?;
            }
        }
        _ => return Err("unsupported command".into()),
    }
    Ok(summary(&w))
}
fn main() -> ExitCode {
    let args = env::args().skip(1).collect::<Vec<_>>();
    if let [module, command, transport] = args.as_slice()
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
    match run(&args) {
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
