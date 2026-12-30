//! Local workflow operations. State updates never dispatch a process or HTTP request.
use super::*;
use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub(super) fn directory_listing(path: &Path) -> Result<Vec<String>> {
    let mut entries = fs::read_dir(path)?
        .map(|item| item.map(|x| x.file_name().to_string_lossy().into_owned()))
        .collect::<std::io::Result<Vec<_>>>()?;
    entries.retain(|s| cfg!(windows) || !s.starts_with('.'));
    entries.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    Ok(entries)
}

pub(super) fn supports(t: &V) -> bool {
    matches!(
        t["stepKind"].as_str(),
        Some("stateUpdate" | "memoryWrite" | "artifactEmit" | "memoryRead")
    ) || matches!(t["command"]["kind"].as_str(), Some("commandLine" | "http"))
        || matches!(
            t["command"]["name"].as_str(),
            Some(
                "noop"
                    | "echo"
                    | "ls"
                    | "directory.list"
                    | "write-file"
                    | "workflow.materializeRuntimeCopy"
            )
        )
}

pub(super) fn dispatch(t: &V, context: &mut V, skill: bool, stream: bool) -> Result<V> {
    match t["stepKind"].as_str() {
        Some("stateUpdate" | "memoryWrite") if !skill => {
            let updates = t["command"]["parameters"]["updates"]
                .as_object()
                .cloned()
                .unwrap_or_default();
            for (path, value) in &updates {
                set_path(context, path, value.clone())?;
            }
            return Ok(V::Object(updates));
        }
        Some("stateUpdate" | "memoryWrite") => return execute(t, context),
        Some("artifactEmit") if skill => return emit(&t["command"]["parameters"]),
        Some("memoryRead") if skill => return memory::read(t, context),
        _ => (),
    }
    match t["command"]["kind"].as_str() {
        Some("commandLine") => process::execute(&t["command"], stream),
        Some("http") => http::execute(&t["command"]),
        _ => execute(t, context),
    }
}

fn content(params: &V) -> String {
    match &params["content"] {
        V::Null => String::new(),
        V::String(s) => s.clone(),
        V::Bool(true) => "True".into(),
        V::Bool(false) => "False".into(),
        value => value.to_string(),
    }
}
fn emit(params: &V) -> Result<V> {
    let path = params["path"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or("ArtifactEmit requires a 'path' parameter.")?;
    let target = Path::new(path);
    native::outside(target)?;
    if let Some(dir) = target.parent() {
        fs::create_dir_all(dir)?;
    }
    replace(target, false, |file| {
        file.write_all(content(params).as_bytes())?;
        Ok(())
    })?;
    Ok(json!(path))
}

pub(super) fn evidence(t: &V, result: &V) -> V {
    match t["stepKind"].as_str() {
        Some("artifactEmit") => json!({
            (t["outputPath"].as_str().unwrap_or("artifact.path")):result,
            "artifact.content":content(&t["command"]["parameters"])
        }),
        Some("stateUpdate" | "memoryWrite") => t["command"]["parameters"]["updates"].clone(),
        _ => V::Null,
    }
}

fn execute(t: &V, context: &mut V) -> Result<V> {
    let kind = t["stepKind"].as_str().unwrap_or_default();
    if matches!(kind, "stateUpdate" | "memoryWrite") {
        apply_updates(t, context)?;
        let path = t["outputPath"].as_str().unwrap_or_default();
        return Ok(if path.is_empty() {
            V::Null
        } else {
            get_path(context, path).cloned().unwrap_or(V::Null)
        });
    }

    let name = t["command"]["name"]
        .as_str()
        .ok_or("local command is missing command.name")?;
    let params = &t["command"]["parameters"];
    match name {
        "noop" => Ok(V::Null),
        "echo" => Ok(params.get("message").cloned().unwrap_or(V::Null)),
        "directory.list" => {
            let path = path_parameter(params, "path").unwrap_or_else(|| PathBuf::from("."));
            Ok(json!(directory_listing(&path)?.join(if cfg!(windows) {
                "\r\n"
            } else {
                "\n"
            })))
        }
        "ls" => {
            let path = path_parameter(params, "path").unwrap_or_else(|| PathBuf::from("."));
            if !path.is_dir() {
                return Ok(json!([]));
            }
            let mut names = fs::read_dir(path)?
                .map(|entry| entry.map(|e| e.file_name().to_string_lossy().into_owned()))
                .collect::<std::io::Result<Vec<_>>>()?;
            names.sort();
            Ok(json!(names))
        }
        "write-file" => write_file(params),
        "workflow.materializeRuntimeCopy" => materialize_runtime_copy(params, context),
        _ => Err(format!("unsupported local command '{name}'").into()),
    }
}

fn apply_updates(t: &V, context: &mut V) -> Result<()> {
    let params = &t["command"]["parameters"];
    if let Some(updates) = params.get("updates").and_then(V::as_object) {
        for (path, value) in updates {
            set_path(context, path, value.clone())?;
        }
        return Ok(());
    }
    // Managed compatibility: if an updates map is absent or not a map, apply
    // parameters as paths (the same fallback used by ApplyDictionaryParameters).
    if let Some(parameters) = params.as_object() {
        for (path, value) in parameters {
            set_path(context, path, value.clone())?;
        }
    }
    Ok(())
}

fn set_path(root: &mut V, path: &str, value: V) -> Result<()> {
    let segments = path
        .split('.')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    if segments.is_empty() {
        return Ok(());
    }
    if !root.is_object() {
        *root = json!({});
    }
    let mut current = root;
    for segment in &segments[..segments.len() - 1] {
        if !current.get(*segment).is_some_and(V::is_object) {
            current[*segment] = json!({});
        }
        current = current
            .get_mut(*segment)
            .ok_or("failed to create context path")?;
    }
    current[segments[segments.len() - 1]] = value;
    Ok(())
}

fn get_path<'a>(root: &'a V, path: &str) -> Option<&'a V> {
    if let Some(value) = root.get(path) {
        return Some(value);
    }
    path.split('.')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .try_fold(root, |v, part| v.get(part))
}

fn path_parameter(params: &V, key: &str) -> Option<PathBuf> {
    params
        .get(key)
        .and_then(V::as_str)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
}

fn write_file(params: &V) -> Result<V> {
    let path = path_parameter(params, "path").ok_or("write-file requires a 'path' parameter")?;
    let mut path = resolve_write_path(path);
    if params["uniqueName"].as_bool() == Some(true) {
        path = unique_path(&path);
    }
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let path =
        fs::canonicalize(parent)?.join(path.file_name().ok_or("write-file path has no file name")?);
    let content = params["content"].as_str().unwrap_or_default();
    let content = if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("json"))
    {
        serde_json::from_str::<V>(content)
            .map(|v| format!("{}\n", serde_json::to_string_pretty(&v).unwrap_or_default()))
            .unwrap_or_else(|_| content.to_owned())
    } else {
        content.to_owned()
    };
    let mut temp = path.clone();
    temp.set_file_name(format!(
        ".{}.{}.tmp",
        path.file_name().unwrap_or_default().to_string_lossy(),
        nonce()
    ));
    fs::write(&temp, content)?;
    if let Err(error) = ask::replace_file(&temp, &path) {
        let _ = fs::remove_file(&temp);
        return Err(error.into());
    }
    Ok(json!(path.to_string_lossy()))
}

fn resolve_write_path(path: PathBuf) -> PathBuf {
    if path.is_absolute() {
        return path;
    }
    let text = path.to_string_lossy().replace('\\', "/");
    if text == ".tmp" || text.starts_with(".tmp/") {
        return std::env::temp_dir().join(text);
    }
    path
}

fn unique_path(path: &Path) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let ext = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    path.with_file_name(format!("{stem}-{}{ext}", nonce()))
}

pub(super) fn bind_template_run(workflow: &mut V) {
    if workflow["runId"]
        .as_str()
        .is_some_and(|s| s.starts_with("template:"))
    {
        workflow["runId"] = json!(format!("run-{:032x}", nonce()));
    }
}

fn materialize_runtime_copy(params: &V, context: &V) -> Result<V> {
    let source = params["sourceTemplatePath"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or("workflow.materializeRuntimeCopy requires a 'sourceTemplatePath' parameter")?;
    let source_path = resolve_template_path(source, context)?;
    if !source_path.is_file() {
        return Err(format!("workflow.materializeRuntimeCopy could not find source template '{source}' resolved to '{}'", source_path.display()).into());
    }
    let mut workflow: V = serde_json::from_slice(&fs::read(&source_path)?)?;
    bind_template_run(&mut workflow);
    let dir = std::env::temp_dir().join(format!("techne-loom-runtime-copy-{:032x}", nonce()));
    fs::create_dir(&dir)?;
    let file_name = workflow["ownerSkillSlug"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .map(|s| format!("{s}--workflow.current.json"))
        .unwrap_or_else(|| "workflow.current.json".to_owned());
    let destination = dir.join(file_name);
    fs::write(
        &destination,
        format!("{}\n", serde_json::to_string_pretty(&workflow)?),
    )?;
    Ok(json!(destination.to_string_lossy()))
}

fn resolve_template_path(source: &str, context: &V) -> Result<PathBuf> {
    let source = PathBuf::from(source);
    if source.is_absolute() {
        return Ok(source);
    }
    if let Some(root) = context.get("target_skill_path") {
        let root = root
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or("invalid target_skill_path")?;
        let root = fs::canonicalize(root)?;
        let file = root.join(source).canonicalize()?;
        if !file.starts_with(root) {
            return Err("sourceTemplatePath escapes target_skill_path".into());
        }
        return Ok(file);
    }
    if let Some(directory) = context["workflow_file"]
        .as_str()
        .and_then(|p| Path::new(p).parent())
    {
        let file = directory.join(&source);
        if file.is_file() {
            return Ok(file);
        }
    }
    Ok(source)
}

fn nonce() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default()
        ^ u128::from(std::process::id())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_relative_target_template_cannot_fall_back_to_the_controller() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR"));
        let file = base.join("workflow.json");
        let target = base.join("src");
        for source in [
            "Cargo.toml",
            "../Cargo.toml",
            "absent-template.json",
            "../src/../Cargo.toml",
        ] {
            let ctx = json!({"target_skill_path":target, "workflow_file":file});
            assert!(resolve_template_path(source, &ctx).is_err(), "{source}");
        }
        let no_target = json!({"workflow_file":file});
        assert_eq!(
            resolve_template_path("Cargo.toml", &no_target).unwrap(),
            base.join("Cargo.toml")
        );
        let ctx = json!({"target_skill_path":base});
        assert_eq!(
            resolve_template_path("Cargo.toml", &ctx).unwrap(),
            base.join("Cargo.toml").canonicalize().unwrap()
        );
    }

    #[test]
    fn bind_template_run_replaces_only_the_placeholder_once() {
        let mut template = json!({"runId": "template:subtitle-extractslator", "caseId": "shared"});
        bind_template_run(&mut template);
        assert!(template["runId"].as_str().unwrap().starts_with("run-"));
        assert_eq!(template["caseId"], "shared");
        let bound = template.clone();
        bind_template_run(&mut template);
        assert_eq!(template, bound);
    }

    #[test]
    fn bind_template_run_leaves_existing_or_invalid_identity_for_validation() {
        for original in [
            json!({"runId":"external-template:one"}),
            json!({"runId":"real-run"}),
            json!({}),
            json!({"runId":null}),
            json!({"runId":["template:array"]}),
        ] {
            let mut workflow = original.clone();
            bind_template_run(&mut workflow);
            assert_eq!(workflow, original);
        }
    }

    #[test]
    fn artifact_emit_preserves_authored_content_and_path() {
        let root = std::env::temp_dir().join(format!("loom-artifact-{}", nonce()));
        let path = root.join("nested/文件.json");
        let raw = "{ \"β\": 42 }";
        let t = json!({"stepKind":"artifactEmit","command":{"kind":"nativeCode","name":"artifact.emit","parameters":{"path":path,"content":raw}}});
        assert!(supports(&t));
        let result = dispatch(&t, &mut json!({}), true, false).unwrap();
        assert_eq!(result, json!(path));
        assert_eq!(fs::read_to_string(&path).unwrap(), raw);
        assert_eq!(evidence(&t, &result)["artifact.content"], raw);
        fs::remove_dir_all(root).unwrap();
        assert!(emit(&json!({"path":"  "})).is_err());
    }
    #[test]
    fn recognizes_only_local_commands_and_update_steps() {
        assert!(supports(&json!({"command":{"name":"echo"}})));
        assert!(supports(&json!({"stepKind":"stateUpdate"})));
        assert!(!supports(&json!({"command":{"name":"curl"}})));
        assert!(supports(
            &json!({"stepKind":"modelThink","command":{"name":"noop"}})
        ));
    }
    #[test]
    fn state_and_memory_updates_use_dotted_context_paths() {
        let mut context = json!({"state":{"old":true}});
        let t = json!({"stepKind":"stateUpdate","outputPath":"draft.value","command":{"parameters":{"updates":{"draft.value":"prepared","state.old":false}}}});
        assert_eq!(execute(&t, &mut context).unwrap(), "prepared");
        assert_eq!(
            context,
            json!({"state":{"old":false},"draft":{"value":"prepared"}})
        );
    }
    #[test]
    fn echo_noop_and_missing_directory_follow_local_contract() {
        let mut context = json!({});
        assert_eq!(
            execute(
                &json!({"command":{"name":"echo","parameters":{"message":{"x":1}}}}),
                &mut context
            )
            .unwrap(),
            json!({"x":1})
        );
        assert!(
            execute(&json!({"command":{"name":"noop"}}), &mut context)
                .unwrap()
                .is_null()
        );
        assert_eq!(execute(&json!({"command":{"name":"ls","parameters":{"path":"/path-that-should-not-exist-loom"}}}), &mut context).unwrap(), json!([]));
    }

    #[test]
    fn write_file_writes_utf8_content_and_returns_absolute_path() {
        let dir = std::env::temp_dir().join(format!("loom-local-test-{}", nonce()));
        let path = dir.join("nested").join("value.json");
        let result = execute(
            &json!({"command":{"name":"write-file","parameters":{"path":path,"content":"{\"ok\":true}"}}}),
            &mut json!({}),
        ).unwrap();
        let written = PathBuf::from(result.as_str().unwrap());
        assert!(written.is_absolute());
        assert_eq!(
            fs::read_to_string(&written).unwrap(),
            "{\n  \"ok\": true\n}\n"
        );
        fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod file_cases {
    use super::*;
    #[test]
    fn tmp_targets_resolve_under_the_process_temporary_directory() {
        for path in [".tmp/test.txt", r".tmp\test.txt"] {
            assert_eq!(
                resolve_write_path(path.into()),
                std::env::temp_dir().join(".tmp/test.txt")
            );
        }
        assert_eq!(
            resolve_write_path(".tmp2/a".into()),
            PathBuf::from(".tmp2/a")
        );
    }
    #[test]
    fn json_writes_are_absolute_pretty_and_utf8() {
        let target = format!(".tmp/loom-{}.json", nonce());
        let result = write_file(&json!({"path":target,"content":"{\"word\":\"你好\"}"})).unwrap();
        let path = Path::new(result.as_str().unwrap());
        assert!(path.is_absolute());
        assert_eq!(
            fs::read_to_string(path).unwrap(),
            "{\n  \"word\": \"你好\"\n}\n"
        );
        fs::remove_file(path).unwrap();
    }
    #[test]
    fn unique_writes_preserve_each_file_and_extension() {
        let mut paths = std::collections::HashSet::new();
        for i in 0..8 {
            let result = write_file(
                &json!({"path":".tmp/shared.txt","uniqueName":true,"content":i.to_string()}),
            )
            .unwrap();
            let path = PathBuf::from(result.as_str().unwrap());
            assert!(path.starts_with(std::env::temp_dir().canonicalize().unwrap().join(".tmp")));
            assert_eq!(path.extension().unwrap(), "txt");
            assert!(paths.insert(path));
        }
        for p in paths {
            assert!(p.is_file());
            fs::remove_file(p).unwrap();
        }
    }
}
