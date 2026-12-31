//! File-oriented commands shared by the native AO and SO hosts.
use super::*;
use std::{collections::BTreeMap, path::PathBuf};
mod audit;
pub(crate) use audit::mirror;
mod author;
mod config;
pub(super) mod inspect;
mod migration;
mod patch;
mod predicate;
mod start;
pub(super) fn verify_mcp(module: &str) -> Result<()> {
    config::verify(module)
}
pub(super) struct Options<'a>(BTreeMap<&'a str, &'a str>);
impl<'a> Options<'a> {
    pub(super) fn parse(mut args: &'a [String], allowed: &str) -> Result<Self> {
        let mut map = BTreeMap::new();
        while let Some((key, rest)) = args.split_first() {
            if !allowed.split_ascii_whitespace().any(|k| k == key) {
                return Err(format!("unexpected option {key}").into());
            }
            let value = if matches!(
                key.as_str(),
                "--force" | "--auto" | "--offline" | "--describe"
            ) {
                args = rest;
                "true"
            } else {
                let (v, rest) = rest
                    .split_first()
                    .filter(|(s, _)| !s.starts_with("--"))
                    .ok_or_else(|| format!("missing value for {key}"))?;
                args = rest;
                v.as_str()
            };
            if map.insert(key.as_str(), value).is_some() {
                return Err(format!("duplicate option {key}").into());
            }
        }
        Ok(Self(map))
    }
    pub(super) fn opt(&self, key: &str) -> Option<&'a str> {
        self.0.get(key).copied()
    }
    fn get(&self, key: &str) -> Result<&'a str> {
        self.opt(key)
            .filter(|v| !v.trim().is_empty())
            .ok_or_else(|| format!("missing {key}").into())
    }
    fn number(&self, key: &str, default: usize) -> Result<usize> {
        let n = self
            .opt(key)
            .map(str::parse::<usize>)
            .transpose()?
            .unwrap_or(default);
        if n == 0 || n > i32::MAX as usize {
            return Err(format!("invalid {key}").into());
        }
        Ok(n)
    }
}
pub(super) fn outside(path: &Path) -> Result<()> {
    let path = std::path::absolute(path)?;
    if path
        .components()
        .any(|p| matches!(p, std::path::Component::ParentDir))
    {
        return Err("use a normalized output path".into());
    }
    let existing = path
        .ancestors()
        .find(|p| p.exists())
        .ok_or("missing output root")?
        .canonicalize()?;
    if existing.ancestors().any(|p| p.join("SKILL.md").is_file()) {
        return Err("runtime artifacts must be outside skill directories".into());
    }
    Ok(())
}
pub(super) fn handles(cmd: &str, args: &[String]) -> bool {
    !matches!(
        cmd,
        "run" | "compile" | "resume" | "status" | "--workflow-script"
    ) || (cmd == "--workflow-script" && args.windows(2).any(|p| p == ["--mode", "export"]))
}
pub(super) fn dispatch(module: &str, cmd: &str, args: &[String]) -> Result<ExitCode> {
    let skill = module == "skill";
    let binding = if skill { "rust-so" } else { "rust-ao" };
    if phase::handles(cmd) {
        let result = phase::dispatch(module, cmd, args)?;
        println!("{}", result.json);
        return Ok(ExitCode::from(result.exit_code));
    }
    let parse = |allowed: &str| Options::parse(args, allowed);
    let out = match cmd {
        "fragment-design" => return fragment::dispatch(module, args),
        "--schema-demo-output" if args.len() == 1 => author::demo(binding, Path::new(&args[0]))?,
        "--patch" => patch::apply(&parse(
            "--patch-target --patch-content-file --from-line --to-line",
        )?)?,
        "--workflow-script" => author::export(&parse("--mode --input-file --output-file")?)?,
        "migrate-workflow" => migration::apply(
            &parse("--input-file --bindings-file --auto --output-file")?,
            binding,
        )?,
        "inspect-workflow-fragment" => inspect::workflow(&parse(
            "--workflow-file --json-pointer --max-depth --max-bytes --max-array-items --max-object-properties --operation-id",
        )?)?,
        "inspect-contract-fragment" => inspect::contract(&parse(
            "--workflow-file --contract-file --json-pointer --max-depth --max-bytes --max-array-items --max-object-properties",
        )?)?,
        "inspect-workflow" | "inspect-events" if skill => {
            let path = fs::canonicalize(parse("--workflow-file")?.get("--workflow-file")?)?;
            if !path.is_file() {
                return Err("expected a workflow file".into());
            }
            if cmd == "inspect-events" {
                let mut name = path.into_os_string();
                name.push(".events.jsonl");
                let path = PathBuf::from(name);
                if path.try_exists()? {
                    print!("{}", fs::read_to_string(path)?)
                }
                return Ok(ExitCode::SUCCESS);
            }
            inspect::workflow_file(&path)?
        }
        "copy-audit-step" if skill => audit::copy(&parse(
            "--source-step --workflow-id --sequence --action --audit-output --reason --verified-by --workspace-root",
        )?)?,
        "mcp" | "--mcp" if skill && args.first().is_some_and(|s| s == "generate-config") => {
            config::generate(&Options::parse(
                &args[1..],
                "--format --output-file --server-name --force",
            )?)?
        }
        "prompt-plan" if !skill => {
            return author::prompt(&parse("--objective-file --context-file")?, false);
        }
        "prompt-replan" if !skill => {
            return author::prompt(
                &parse(
                    "--objective-file --workflow-file --tbr-id --instance-file --session-dir --session-id",
                )?,
                true,
            );
        }
        "ls" if skill && args.len() <= 1 => {
            return listing(args.first().map_or(".", String::as_str));
        }
        "start" if skill => return start::skill(args),
        "preflight" => {
            let o = parse("--workflow-file --result-file")?;
            let path = o.get("--workflow-file")?;
            let mut w = read(path)?;
            workflow::validate_file(&w, Path::new(path))?;
            let catalog = workflow::validate(&w, binding)?;
            if ask::pending(&w).is_some() || w["status"] != "waitingExternal" {
                return Err("expected a pending external result".into());
            }
            let result = read(o.get("--result-file")?)?;
            workflow::preflight(&mut w, catalog, result.clone())?;
            json!({"status":"succeeded","workflow_file":path,"transition_id":result["transition_id"],"wait_id":result["wait_id"],"would_enter":w["status"]})
        }
        _ => return Err(format!("unsupported {module} command {cmd}").into()),
    };
    println!("{out}");
    Ok(ExitCode::SUCCESS)
}
fn listing(path: &str) -> Result<ExitCode> {
    let entries = local::directory_listing(Path::new(path))?;
    let id = format!(
        "ls-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos()
    );
    let dir = env::temp_dir().join(format!("techne-loom-so-{id}"));
    fs::create_dir(&dir)?;
    let file = dir.join("workflow.json");
    let mut w = author::example("rust-so");
    w["instanceId"] = json!(id);
    w["status"] = json!("succeeded");
    w["currentNodeId"] = w["endNodeId"].clone();
    w["templateKind"] = json!("directory-listing");
    let nodes = w["nodes"].as_object_mut().unwrap();
    nodes.remove("transition.check");
    for id in ["state.start", "state.done"] {
        nodes[id]["workflowPhase"] = json!("01 Directory listing");
    }
    nodes["state.start"]["groups"][0] =
        json!({"id":"group.list","strategy":"firstPass","transitionIds":["transition.list"]});
    nodes.insert("transition.list".into(),json!({"$kind":"command","id":"transition.list","name":"List directory","targetNodeId":"state.done","outputPath":"listing","stepKind":"toolCall","command":{"kind":"nativeCode","name":"directory.list","parameters":{"path":path}}}));
    w["context"] = json!({"listing":entries.join(if cfg!(windows) {"\r\n"} else {"\n"})});
    w["history"] =
        json!([{"transitionId":"transition.list","targetNodeId":"state.done","passed":true}]);
    save(&file, &w, true)?;
    let value = cli::output(&w, "skill", "run", &file, None)?;
    let xml = |value: &str| {
        value
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    };
    println!(
        "<wrapped_exec>\n<commandline>ls -1 \"{}\"</commandline>\n<exectionstream>",
        xml(path)
    );
    for name in entries {
        println!("[stdout] {}", xml(&name))
    }
    println!("</exectionstream>\n</wrapped_exec>");
    Ok(cli::print("skill", &value))
}
