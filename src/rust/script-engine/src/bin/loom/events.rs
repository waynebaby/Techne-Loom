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
    replace(Path::new(&name), false, |file| {
        for event in events {
            serde_json::to_writer(&mut *file, event)?;
            file.write_all(b"\n")?;
        }
        Ok(())
    })
}

pub fn audit_path(directory: &str, id: &str) -> Result<std::path::PathBuf> {
    if directory.trim().is_empty()
        || id.is_empty()
        || id.len() > 128
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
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
