use super::*;
use std::io::{Seek, SeekFrom};

pub fn append(args: &[String]) -> Result<String> {
    let [command, a, x, b, y] = args else {
        return Err("expected append --entry-file <path> --output-root <path>".into());
    };
    let (entry, root) = match (command.as_str(), a.as_str(), b.as_str()) {
        ("append", "--entry-file", "--output-root") => (Path::new(x), Path::new(y)),
        ("append", "--output-root", "--entry-file") => (Path::new(y), Path::new(x)),
        _ => return Err("invalid append arguments".into()),
    };
    if !root.symlink_metadata()?.is_dir() || !entry.symlink_metadata()?.is_file() {
        return Err("expected regular directory and entry file".into());
    }
    let target = root.canonicalize()?.join("progress-report.md");
    match target.symlink_metadata() {
        Ok(m) if !m.is_file() || target.canonicalize()? == entry.canonicalize()? => {
            return Err("invalid progress target".into());
        }
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
        _ => (),
    }
    let value = fs::read_to_string(entry)?;
    if !value.ends_with('\n') {
        return Err("Entry file must end with a line feed.".into());
    }
    let mut file = fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(&target)?;
    file.try_lock()?;
    file.seek(SeekFrom::End(0))?;
    file.write_all(format!("\n{value}").as_bytes())?;
    file.sync_all()?;
    let path = target.to_str().ok_or("invalid report path")?;
    #[cfg(windows)]
    let path = format!("/{}", path.trim_start_matches(r"\\?\").replace('\\', "/"));
    let mut uri = String::from("file://");
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"/:.-_~".contains(&byte) {
            uri.push(byte as char)
        } else {
            uri.push_str(&format!("%{byte:02X}"))
        }
    }
    Ok(uri)
}
