//! The public host resolves one exact package. Never probe a second implementation.
use super::*;
use std::path::PathBuf;
mod archive;
mod nuget;

pub(super) const HELP:&str="Usage: loom runtime resolve [--skill-root <path> | --workflow-file <path>] [--version <exact>] [--mcp agent|skill] [--cache <directory>] [--feed <trusted directory>] [--offline] [--describe]
Select the exact Rust package for new sessions. A .NET selection requires a recorded workflow. --describe prints the selection without acquiring it.";

struct Package<'a> {
    version: &'a str,
    rid: String,
    implementation: &'static str,
    id: String,
}

fn rid() -> Result<String> {
    let os = match env::consts::OS {
        "windows" => "win",
        "macos" => "osx",
        "linux" if cfg!(target_env = "musl") => "linux-musl",
        "linux" if cfg!(target_env = "gnu") => "linux",
        _ => return Err("unsupported OS or libc".into()),
    };
    let arch = match env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        _ => return Err("unsupported architecture".into()),
    };
    Ok(format!("{os}-{arch}"))
}

fn select<'a>(version: &'a str, state: Option<&V>, module: Option<&str>) -> Result<Package<'a>> {
    let number = version.strip_suffix("-beta").unwrap_or(version);
    if number.split('.').count() != 3
        || !number
            .split('.')
            .all(|v| v.parse::<u32>().is_ok_and(|n| n.to_string() == v))
    {
        return Err("expected an exact release version".into());
    }
    let product = match module {
        Some("agent") => Some("ao"),
        Some("skill") => Some("so"),
        None => None,
        _ => return Err("invalid MCP module".into()),
    };
    let mut implementation = "rust";
    if let Some(w) = state {
        let recorded = field(w, "instanceId").is_ok()
            && w["status"] != "readyToStart"
            && ["history", "executionEvents", "activeWaitGroups"]
                .iter()
                .any(|k| w[*k].as_array().is_some_and(|a| !a.is_empty()));
        match w.get("runtimeBinding") {
            None if recorded && w.get("runtimeVersion").is_none() => implementation = "dotnet",
            Some(binding) if w["runtimeVersion"] == version => {
                let (owner, kind) = match binding.as_str() {
                    Some("rust-ao") => ("rust", "ao"),
                    Some("rust-so") => ("rust", "so"),
                    Some("dotnet-ao") if recorded => ("dotnet", "ao"),
                    Some("dotnet-so") if recorded => ("dotnet", "so"),
                    _ => return Err("unsupported binding or unrecorded .NET workflow".into()),
                };
                if product.is_some_and(|p| p != kind) {
                    return Err("wrong MCP module".into());
                }
                implementation = owner;
            }
            _ => return Err("missing or mismatched workflow runtime binding or version".into()),
        }
    }
    let rid = rid()?;
    let prefix = if implementation == "rust" {
        "Techne.Loom.Runtime.Rust"
    } else {
        "Techne.Loom.Runtime"
    };
    Ok(Package {
        version,
        id: format!("{prefix}.{rid}"),
        rid,
        implementation,
    })
}

pub(super) fn resolve(args: &[String]) -> Result<()> {
    if args.first().map(String::as_str) != Some("resolve") {
        return Err(HELP.into());
    }
    let opts = native::Options::parse(
        &args[1..],
        "--version --skill-root --workflow-file --mcp --cache --feed --offline --describe --implementation",
    )?;
    let workflow = opts
        .opt("--workflow-file")
        .map(|p| -> Result<V> {
            let bytes = fs::read(p)?;
            Ok(serde_json::from_slice(
                bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes),
            )?)
        })
        .transpose()?;
    let lock = opts
        .opt("--skill-root")
        .map(|p| -> Result<V> {
            if workflow.is_some() {
                return Err("do not rebind a saved workflow to a skill lock".into());
            }
            let lock: V = serde_json::from_slice(&fs::read(
                Path::new(p).join("assets/so-workflow/so-package-lock.json"),
            )?)?;
            validate_selection(&lock)?;
            Ok(lock)
        })
        .transpose()?;
    let pin = if let Some(l) = &lock {
        Some(field(l, "resolved_version")?)
    } else {
        workflow.as_ref().and_then(|w| w["runtimeVersion"].as_str())
    };
    let version = opts.opt("--version").or(pin).unwrap_or(VERSION);
    if pin.is_some_and(|p| p != version)
        || (workflow.is_some() && pin.is_none() && opts.opt("--version").is_none())
    {
        return Err("use the original exact version of the skill or saved workflow".into());
    }
    let module = opts.opt("--mcp");
    let pkg = select(version, workflow.as_ref(), module)?;
    if opts
        .opt("--implementation")
        .is_some_and(|v| v != "auto" && v != pkg.implementation)
    {
        return Err("requested implementation does not own this session".into());
    }
    if opts.opt("--describe").is_some() {
        println!(
            "{}",
            json!({"package_id":pkg.id,"version":version,"rid":pkg.rid,"implementation":pkg.implementation})
        );
        return Ok(());
    }
    let cache = opts
        .opt("--cache")
        .map(PathBuf::from)
        .unwrap_or_else(|| env::temp_dir().join("TechneLoom/runtime-cache"));
    let app = nuget::acquire(
        &pkg,
        &cache,
        opts.opt("--feed").map(Path::new),
        opts.opt("--offline").is_some(),
    )?;
    if let Some(module) = module {
        let name = format!(
            "loom-{}-{version}",
            if module == "agent" { "ao" } else { "so" }
        );
        println!(
            "{}",
            json!({"mcpServers":{name:{"command":app,"args":[module,"mcp","stdio"]}}})
        );
    } else {
        println!("{}", app.display());
    }
    Ok(())
}

pub(super) fn validate_selection(lock: &V) -> Result<()> {
    let s = &lock["runtime_implementation_selection"];
    if s["new_cli_and_mcp"] != "rust-only"
        || s["beta_new_cli_and_mcp"] != "rust-only"
        || s["rust_package_id_template"] != "Techne.Loom.Runtime.Rust.{rid}"
        || s["rust_absence_fallback"] != "disabled"
        || s["failure_is_absence"] != false
        || s["new_beta_so_workflow"]["runtime_binding"] != "rust-so"
    {
        return Err("new sessions require an exact Rust-only lock with fallback disabled".into());
    }
    Ok(())
}
#[cfg(test)]
mod tests;
