use super::*;
use std::{
    io::{Cursor, Read},
    process::Command,
};
use zip::ZipArchive;

const APP: &str = if cfg!(windows) { "loom.exe" } else { "loom" };
fn validate_name(name: &str) -> Result<()> {
    if name.contains(['\\', ':', '\0'])
        || name
            .split('/')
            .any(|s| s.is_empty() || s == "." || s.ends_with(['.', ' ']))
    {
        return Err("invalid package path".into());
    }
    Ok(())
}

fn nuspec(p: &Package, data: &[u8]) -> Result<()> {
    let xml =
        roxmltree::Document::parse(std::str::from_utf8(data)?.trim_start_matches('\u{feff}'))?;
    let node = xml
        .root_element()
        .children()
        .find(|e| e.has_tag_name("metadata"))
        .ok_or("missing NuGet metadata")?;
    for (k, v) in [("id", p.id.as_str()), ("version", p.version)] {
        let mut items = node.children().filter(|e| e.has_tag_name(k));
        if items.next().and_then(|e| e.text()) != Some(v) || items.next().is_some() {
            return Err(format!("unexpected NuGet {k}").into());
        }
    }
    Ok(())
}

fn manifest(p: &Package, dir: &Path) -> Result<PathBuf> {
    let raw = fs::read(dir.join("runtime.json"))?;
    let m: V = serde_json::from_slice(raw.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&raw))?;
    let rust = p.implementation == "rust";
    let guide = if rust {
        "loom-guide.md"
    } else {
        "guides/loom-guide.md"
    };
    if m["schema"] != "techne-loom-runtime-v1"
        || m["product"] != "loom"
        || m["rid"] != p.rid
        || m["version"] != p.version
        || m["package_id"] != p.id
        || m["entrypoint"] != APP
        || m["guide_path"] != guide
        || m["docs_root"] != format!("tools/{}/docs/en", p.rid)
        || (rust || m.get("implementation").is_some()) && m["implementation"] != p.implementation
    {
        return Err("wrong runtime manifest".into());
    }
    let file = dir.join("docs/en").join(guide);
    if !dir.join(APP).is_file() || !file.is_file() || file.metadata()?.len() == 0 {
        return Err("missing executable or English guide".into());
    }
    Ok(file)
}

pub(super) fn unpack(p: &Package, data: &[u8], dir: &Path, verify: bool) -> Result<()> {
    let mut zip = ZipArchive::new(Cursor::new(data))?;
    let prefix = format!("tools/{}/", p.rid);
    let mut spec = false;
    let mut total = 0u64;
    let mut seen = std::collections::HashSet::new();
    if zip.len() > 8192 {
        return Err("too many archive members".into());
    }
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let name = entry.name().to_owned();
        validate_name(name.strip_suffix('/').unwrap_or(&name))?;
        total = total.saturating_add(entry.size());
        if !seen.insert(name.to_ascii_lowercase())
            || entry.is_symlink()
            || entry.enclosed_name().is_none()
            || total > 512 << 20
            || entry.size() > 256 << 20
        {
            return Err("invalid or oversized archive member".into());
        }
        if entry.is_dir() {
            continue;
        }
        let mut buf = Vec::new();
        let size = entry.size();
        (&mut entry).take(size + 1).read_to_end(&mut buf)?;
        if buf.len() as u64 != size {
            return Err("archive member size mismatch".into());
        }
        if name.ends_with(".nuspec") {
            if spec {
                return Err("multiple nuspec files".into());
            }
            nuspec(p, &buf)?;
            spec = true;
        }
        let Some(relative) = name.strip_prefix(&prefix) else {
            continue;
        };
        let path = dir.join(relative);
        if verify {
            if !path.symlink_metadata()?.is_file()
                || !path.canonicalize()?.starts_with(dir)
                || fs::read(path)? != buf
            {
                return Err("cache differs from verified package".into());
            }
        } else {
            fs::create_dir_all(path.parent().ok_or("invalid package path")?)?;
            fs::File::create_new(&path)?.write_all(&buf)?;
            #[cfg(unix)]
            if relative == APP {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
            }
        }
    }
    if !spec
        || [APP, "runtime.json"]
            .iter()
            .any(|n| !seen.contains(&format!("{prefix}{n}")))
    {
        return Err("missing required package member".into());
    }
    manifest(p, dir)?;
    Ok(())
}

pub(super) fn verify_host(p: &Package, dir: &Path) -> Result<PathBuf> {
    let path = dir.join(APP);
    let guide = manifest(p, dir)?;
    let result = Command::new(&path)
        .env("LOOM_NO_COMPAT_HINT", "1")
        .arg("--guide")
        .output()?;
    if !result.status.success() {
        return Err("apphost guide failed".into());
    }
    let g: V = serde_json::from_slice(&result.stdout)?;
    if g["version"] != p.version
        || p.implementation == "rust" && g["implementation"] != "rust"
        || Path::new(field(&g, "docs_root")?).canonicalize()?
            != dir.join("docs/en").canonicalize()?
        || Path::new(field(&g, "guide_path")?).canonicalize()? != guide.canonicalize()?
    {
        return Err("wrong apphost guide".into());
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn package_paths_stay_below_cache() {
        for path in [
            "/loom",
            "../loom",
            "x\\loom",
            "x//loom",
            "x/./loom",
            "x/../loom",
            "D:/loom",
            "a. /loom",
        ] {
            assert!(validate_name(path).is_err())
        }
    }
    #[test]
    fn mismatched_duplicate_or_missing_nuspec_fields_fail() {
        let pkg = select("0.5.27", None, None).unwrap();
        for (id, version) in [
            ("other", "0.5.27"),
            (&*pkg.id, "old"),
            (&*pkg.id, "0.5.27</version><version>0.5.27"),
        ] {
            let xml = format!(
                "<package><metadata><id>{id}</id><version>{version}</version></metadata></package>"
            );
            assert!(nuspec(&pkg, xml.as_bytes()).is_err())
        }
        assert!(nuspec(&pkg, b"<package/>").is_err());
    }
}
