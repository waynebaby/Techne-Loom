use super::*;
fn rid() -> String {
    let os = match env::consts::OS {
        "windows" => "win",
        "macos" => "osx",
        "linux" if cfg!(target_env = "musl") => "linux-musl",
        x => x,
    };
    let arch = match env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "x64",
        x => x,
    };
    format!("{os}-{arch}")
}
fn binding(module: &str, exe: &Path, hash: &str) -> Result<V> {
    let args = [module, "mcp", "stdio"];
    Ok(json!({
       "TECHNE_LOOM_MCP_BINDING_REQUIRED":"true",
       "TECHNE_LOOM_MCP_BINDING_PRODUCT":if module=="skill"{"SkillOrchestrator"}else{"AgentOrchestrator"},
       "TECHNE_LOOM_MCP_BINDING_VERSION":VERSION,"TECHNE_LOOM_MCP_BINDING_RID":rid(),
       "TECHNE_LOOM_MCP_BINDING_LAUNCH_COMMAND":exe,"TECHNE_LOOM_MCP_BINDING_LAUNCH_FILE":exe,
       "TECHNE_LOOM_MCP_BINDING_LAUNCH_ARGUMENTS_SHA256":ask::sha256(&serde_json::to_vec(&args)?),
       "TECHNE_LOOM_MCP_BINDING_EXECUTABLE_SHA256":hash
    }))
}
pub(in crate::native) fn verify(module: &str) -> Result<()> {
    if !env::var("TECHNE_LOOM_MCP_BINDING_REQUIRED").is_ok_and(|v| v.eq_ignore_ascii_case("true")) {
        return Ok(());
    }
    let exe = env::current_exe()?;
    // Check cheap identity fields before reading and hashing the entire host.
    const HASH: &str = "TECHNE_LOOM_MCP_BINDING_EXECUTABLE_SHA256";
    let expected = binding(module, &exe, "")?;
    for (k, v) in expected.as_object().unwrap() {
        if k != HASH && env::var(k).ok().as_deref() != v.as_str() {
            return Err(format!("MCP runtime binding mismatch: {k}").into());
        }
    }
    if env::var(HASH).ok().as_deref() != Some(&ask::sha256(&fs::read(&exe)?)) {
        return Err(format!("MCP runtime binding mismatch: {HASH}").into());
    }
    Ok(())
}
pub(super) fn generate(o: &Options) -> Result<V> {
    let format = o
        .opt("--format")
        .unwrap_or("vscode")
        .trim()
        .to_ascii_lowercase();
    let (section, file) = match format.as_str() {
        "vscode" => ("servers", "mcp.json"),
        "claude" => ("mcpServers", ".mcp.json"),
        _ => return Err("expected vscode or claude".into()),
    };
    let name = format!("loom-so-{VERSION}");
    if o.opt("--server-name").is_some_and(|v| v.trim() != name) {
        return Err(format!("server name must be {name}").into());
    }
    let path = match o.opt("--output-file") {
        Some(p) => std::path::absolute(p)?,
        None => env::home_dir()
            .ok_or("missing user home")?
            .join(".skills/loomed/mcp/so")
            .join(VERSION)
            .join(file),
    };
    let exe = env::current_exe()?;
    let hash = ask::sha256(&fs::read(&exe)?);
    let args = ["skill", "mcp", "stdio"];
    let mut server = json!({"command":exe,"args":args,"env":binding("skill",&exe,&hash)?});
    if format == "vscode" {
        server["type"] = json!("stdio")
    }
    let exists = path.try_exists()?;
    let mut doc = if exists {
        serde_json::from_slice(&fs::read(&path)?)?
    } else {
        json!({})
    };
    if !doc.is_object() || (!doc[section].is_null() && !doc[section].is_object()) {
        return Err("MCP configuration and server map must be objects".into());
    }
    let reused = doc[section][&name] == server && o.opt("--force").is_none();
    if !reused {
        doc[section][&name] = server;
        fs::create_dir_all(path.parent().ok_or("missing parent")?)?;
        save(&path, &doc, !exists)?;
    }
    Ok(
        json!({"status":if reused{"reused"}else if exists{"updated"}else{"generated"},"format":format,"outputFile":path,
       "packageId":format!("Techne.Loom.Runtime.Rust.{}",rid()),"runtimeVersion":VERSION,"rid":rid(),"runtimeRoot":exe.parent(),
       "launchFile":exe,"command":exe,"arguments":args,"appHostSha256":hash,"configSha256":ask::sha256(&fs::read(path)?),"serverName":name}),
    )
}
