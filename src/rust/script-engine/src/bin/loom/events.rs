//! The workflow is authoritative. Rebuild the JSONL projection even when an
//! idempotent retry follows an interrupted write to the sidecar.
use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn append(w: &mut V, before: &V, path: &Path, operation: Option<&str>) -> Result<()> {
    let next = w["activeWaitGroups"][0]["entries"]
        .as_array()
        .and_then(|entries| entries.iter().find(|e| e["completed"] == false));
    let event = json!({
        "timestamp_unix_ms": SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis(),
        "event_type": "execution",
        "workflow_file": std::path::absolute(path)?,
        "instance_id": w["instanceId"],
        "case_id": w["caseId"],
        "run_id": w["runId"],
        "from_status": before["status"],
        "to_status": w["status"],
        "current_node_id": w["currentNodeId"],
        "transition_id": next.map(|e| &e["transitionId"]),
        "wait_id": next.map(|e| &e["waitId"]),
        "operation_id": operation,
        "history_length": w["history"].as_array().map(Vec::len).unwrap_or(0)
    });
    if w.get("executionEvents").is_none() {
        w["executionEvents"] = json!([]);
    }
    w["executionEvents"]
        .as_array_mut()
        .ok_or("invalid execution events")?
        .push(event);
    Ok(())
}

pub fn project(path: &Path, w: &V) -> Result<()> {
    let Some(events) = w["executionEvents"].as_array() else {
        return Ok(());
    };
    let mut name = path.as_os_str().to_owned();
    name.push(".events.jsonl");
    let sidecar = Path::new(&name);
    if let Some((mut file, count)) = verified_prefix(sidecar, events)? {
        if count == events.len() {
            return Ok(());
        }
        // A crash after a partial append is safe. The instance already contains
        // the complete history. The next retry replaces any unverified tail.

        // Windows does not provide stable hard-link counts via std. Retain atomic replacement.
        if !cfg!(unix) {
            drop(file);
            return replace(sidecar, false, |file| write_events(file, events));
        }
        write_events(&mut file, &events[count..])?;
        file.sync_all()?;
        return Ok(());
    }
    replace(sidecar, false, |file| write_events(file, events))
}

fn write_events(file: &mut fs::File, events: &[V]) -> Result<()> {
    for event in events {
        serde_json::to_writer(&mut *file, event)?;
        file.write_all(b"\n")?;
    }
    Ok(())
}

fn verified_prefix(path: &Path, events: &[V]) -> Result<Option<(fs::File, usize)>> {
    use std::io::{BufReader, Read};
    let meta = match fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        result => result?,
    };
    if !meta.is_file() {
        return Err("expected regular event projection".into());
    }
    let mut file = fs::OpenOptions::new().read(true).append(true).open(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let opened = file.metadata()?;
        if opened.nlink() != 1 || opened.ino() != meta.ino() || opened.dev() != meta.dev() {
            return Ok(None);
        }
    }
    let mut reader = BufReader::new(&mut file);
    let mut length = meta.len();
    for (index, event) in events.iter().enumerate() {
        if length == 0 {
            return Ok(Some((file, index)));
        }
        let mut expected = serde_json::to_vec(event)?;
        expected.push(b'\n');
        if length < expected.len() as u64 {
            return Ok(None);
        }
        let mut actual = vec![0u8; expected.len()];
        reader.read_exact(&mut actual)?;
        if actual != expected {
            return Ok(None);
        }
        length -= expected.len() as u64;
    }
    Ok((length == 0).then_some((file, events.len())))
}

#[test]
fn repairs_uncommitted_corrupt_and_duplicate_event_tails() {
    let root = std::env::temp_dir().join(format!("loom-event-test-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let path = root.join("w");
    let side = root.join("w.events.jsonl");
    let w = json!({"executionEvents":[{"id":1},{"id":2}]});
    project(&path, &w).unwrap();
    let original = fs::read(&side).unwrap();
    for tail in [
        "",
        "{\"id\":1}\n",
        "{\"id\":1}\n{",
        "{\"id\":9}\n",
        "{\"id\":1}\n{\"id\":1}\n",
    ] {
        fs::write(&side, tail).unwrap();
        project(&path, &w).unwrap();
        assert_eq!(fs::read(&side).unwrap(), original);
    }
    project(&path, &w).unwrap();
    assert_eq!(fs::read(&side).unwrap(), original);
    fs::remove_dir_all(root).unwrap();
}

pub fn audit_path(directory: &str, id: &str) -> Result<std::path::PathBuf> {
    if directory.trim().is_empty() || !journal::valid_operation(id) {
        return Err("invalid audit path or operation id".into());
    }
    fs::create_dir_all(directory)?;
    let directory = Path::new(directory).canonicalize()?;
    if directory.ancestors().any(|p| p.join("SKILL.md").exists()) {
        return Err("audit output must be outside skill directories".into());
    }
    Ok(directory.join(format!("{id}.execution.json")))
}

pub fn audit(path: &Path, event: &V) -> Result<()> {
    if path.exists() {
        if serde_json::from_reader::<_, V>(fs::File::open(path)?)? != *event {
            return Err("operation audit already exists for another execution".into());
        }
        return Ok(());
    }
    save(path, event, true)
}
