//! Serialize admission across workers. A per-session lock protects read/update,
//! while the short store-wide lock protects cross-session counts and quotas.
use super::super::Result as AskResult;
use super::*;

pub(super) struct Limits {
    pub active: usize,
    pub attachments: usize,
    pub ask_bytes: u64,
    pub store_bytes: u64,
}

pub(super) const DEFAULT: Limits = Limits {
    active: 128,
    attachments: 32,
    ask_bytes: 51 * 1024 * 1024,
    store_bytes: 256 * 1024 * 1024,
};

fn effective_expiry(state: &Value) -> AskResult<u64> {
    const DAY: u64 = 24 * 60 * 60;
    if state["submitted"] == false {
        return parse_utc(&state["expiresAtUtc"]);
    }
    let submitted = parse_utc(&state["receipt"]["submittedAtUtc"])?;
    if state["appliedAtUtc"].is_null() {
        return Ok(submitted.saturating_add(30 * DAY));
    }
    let applied = parse_utc(&state["appliedAtUtc"])?;
    if applied < submitted {
        return Err("invalid applied timestamp".into());
    }
    Ok(applied.saturating_add(7 * DAY))
}

fn active(state: &Value, now: u64) -> bool {
    let submitted = state["submitted"] == true;
    (!submitted || state["consumerKind"] == 0 && state["appliedAtUtc"].is_null())
        && effective_expiry(state).is_ok_and(|expiry| now < expiry)
}

// An explicit maintenance operation like the managed store's CleanupExpiredAsync.
// Neither starting a worker nor reopening a historical session requests deletion.
#[cfg_attr(
    not(test),
    allow(
        dead_code,
        reason = "Explicit store maintenance has no CLI or automatic caller"
    )
)]
pub(super) fn cleanup_expired(root: &Path, now: u64) -> AskResult<usize> {
    fn generated_id(s: &str) -> bool {
        s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit())
    }
    fn native_files_only(dir: &Path, state: &Value) -> io::Result<bool> {
        for item in fs::read_dir(dir)? {
            let item = item?;
            let kind = item.file_type()?;
            match item.file_name().to_str() {
                Some("state.json" | "submit.lock") if kind.is_file() => (),
                Some("attachments") if kind.is_dir() => {
                    for file in fs::read_dir(item.path())? {
                        let file = file?;
                        let id = file.file_name();
                        let Some(id) = id.to_str().filter(|s| generated_id(s)) else {
                            return Ok(false);
                        };
                        if !file.file_type()?.is_file()
                            || !state["attachments"].as_array().is_some_and(|rows| {
                                rows.iter().any(|row| row["attachmentId"] == id)
                            })
                        {
                            return Ok(false);
                        }
                    }
                }
                _ => return Ok(false),
            }
        }
        Ok(true)
    }
    if !root.is_dir() {
        return Ok(0);
    }
    let mut removed = 0;
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(id) = name.to_str().filter(|s| generated_id(s)) else {
            continue;
        };
        if !entry.file_type()?.is_dir() {
            continue;
        }
        let dir = entry.path();
        let path = dir.join("state.json");
        if !path.try_exists()? {
            // A new launch reserves a directory before writing the first state.
            // Reap only empty abandoned reservations after a full draft lifetime.
            let age = entry
                .metadata()?
                .modified()?
                .duration_since(UNIX_EPOCH)?
                .as_secs();
            if now >= age.saturating_add(ASK_LIFETIME_SECONDS)
                && fs::read_dir(&dir)?.next().is_none()
            {
                fs::remove_dir(&dir)?;
                removed += 1;
            }
            continue;
        }
        if !path.symlink_metadata()?.file_type().is_file()
            || path.metadata()?.len() > DEFAULT.ask_bytes
        {
            continue;
        }
        let lock = dir.join("submit.lock");
        if lock.try_exists()? && !lock.symlink_metadata()?.file_type().is_file() {
            continue;
        }
        let Ok(state) = read_state(root, id) else {
            continue;
        };
        if state["schemaVersion"] != 1
            || !state["submitted"].is_boolean()
            || !state["contract"].is_object()
            || !state["attachments"].is_array()
            || state.get("owner").is_none()
            || !effective_expiry(&state).is_ok_and(|deadline| now >= deadline)
            || !native_files_only(&dir, &state)?
        {
            continue;
        }
        let Ok(_guard) = lock_submission(root, id) else {
            continue;
        };
        if read_state(root, id).is_ok_and(|latest| latest == state)
            && native_files_only(&dir, &state)?
        {
            fs::remove_dir_all(&dir)?;
            removed += 1;
        }
    }
    Ok(removed)
}

pub(super) fn save(root: &Path, state: &Value, create: bool, limits: &Limits) -> AskResult<()> {
    let id = nonempty(state.get("askId"), "ask id")?;
    let path = state_path(root, id)?;
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join("store.lock"))?;
    lock.lock()?;
    if create && path.exists() {
        return Err("ask already exists".into());
    }
    let mut count = 0;
    let mut total = 0u64;
    let now = now_seconds();
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() || entry.path() == root.join(id) {
            continue;
        }
        let file = entry.path().join("state.json");
        if !file.is_file() {
            continue;
        }
        let bytes = file.metadata()?.len();
        if bytes > DEFAULT.ask_bytes {
            continue;
        }
        // Only count native Ask records. The configured root can also contain
        // legacy sessions whose layout and retention are owned by another host.
        let Ok(other) = serde_json::from_reader::<_, Value>(File::open(file)?) else {
            continue;
        };
        if other["schemaVersion"] != 1
            || other["askId"].as_str() != entry.file_name().to_str()
            || !other["submitted"].is_boolean()
        {
            continue;
        }
        count += usize::from(active(&other, now));
        total = total.saturating_add(storage_bytes(&other, bytes));
    }
    if create && count >= limits.active {
        return Err("active ask limit reached".into());
    }
    if state["attachments"]
        .as_array()
        .is_some_and(|a| a.len() > limits.attachments)
    {
        return Err("ask attachment limit reached".into());
    }
    let bytes = storage_bytes(state, serde_json::to_vec(state)?.len() as u64 + 1);
    if bytes > limits.ask_bytes || total.saturating_add(bytes) > limits.store_bytes {
        return Err("ask storage quota exceeded".into());
    }
    write_private_atomic(&path, state)
}

fn storage_bytes(state: &Value, state_bytes: u64) -> u64 {
    state["attachments"]
        .as_array()
        .into_iter()
        .flatten()
        .fold(state_bytes, |total, m| {
            total.saturating_add(m["length"].as_u64().unwrap_or_default())
        })
}

pub(super) fn mark_applied(root: &Path, id: &str) -> AskResult<()> {
    let _guard = lock_submission(root, id)?;
    let mut state = read_state(root, id)?;
    if state["submitted"] != true || state["consumerKind"] != 0 {
        return Err("only a submitted workflow receipt can be applied".into());
    }
    if state["appliedAtUtc"].is_null() {
        state["appliedAtUtc"] = json!(utc_text(now_seconds()));
        save(root, &state, false, &DEFAULT)?;
    }
    Ok(())
}

pub(super) fn draft(
    root: &Path,
    state: &mut Value,
    generation: u64,
    answers: &Value,
) -> AskResult<()> {
    if state["submitted"] != false || state["generation"] != generation {
        return Err("stale generation".into());
    }
    validate_answers(&state["contract"], answers, &state["attachments"], false)?;
    let mut next = state.clone();
    next["generation"] = json!(generation.checked_add(1).ok_or("invalid generation")?);
    next["draftAnswers"] = answers.clone();
    save(root, &next, false, &DEFAULT)?;
    *state = next;
    Ok(())
}

// Both HTTP and offline submissions must use the same generation, integrity,
// attachment and idempotency checks. Callers hold the session lock throughout.
pub(in super::super) fn submit(
    root: &Path,
    state: &Value,
    expected: u64,
    operation: &str,
    answers: &Value,
) -> AskResult<Value> {
    let id = nonempty(state.get("askId"), "ask id")?;
    let rows =
        validate_answers_with_attachments(&state["contract"], answers, &state["attachments"])?;
    for item in rows
        .iter()
        .flat_map(|a| a["attachments"].as_array().into_iter().flatten())
    {
        attachments::verify_file(root, id, item)?;
    }
    let hash = sha256(&serde_json::to_vec(&rows)?);
    let generation = expected.checked_add(1).ok_or("invalid generation")?;
    if state["submitted"] == true {
        let r = &state["receipt"];
        if r["previousGeneration"] == expected
            && r["operationId"] == operation
            && r["requestHash"] == hash
            && r["answers"].as_array() == Some(&rows)
        {
            return Ok(r.clone());
        }
        return Err("submission conflicts with the persisted receipt".into());
    }
    if state["submitted"] != false || state["generation"] != expected {
        return Err("stale generation".into());
    }
    let now = now_seconds();
    if now >= parse_utc(&state["expiresAtUtc"])? {
        return Err("AskUser session has expired".into());
    }
    let mut receipt = json!({"schemaVersion":1,"askId":id,"owner":state["owner"],
        "previousGeneration":expected,"generation":generation,"operationId":operation,
        "requestHash":hash,"submittedAtUtc":utc_text(now),"answers":rows,
        "integrityHash":"","consumerKind":state["consumerKind"]});
    receipt["integrityHash"] = json!(sha256(&serde_json::to_vec(&receipt)?));
    let mut next = state.clone();
    next["submitted"] = json!(true);
    next["generation"] = json!(generation);
    next["answers"] = receipt["answers"].clone();
    next["receipt"] = receipt.clone();
    next["draftAnswers"] = json!({});
    save(root, &next, false, &DEFAULT)?;
    Ok(receipt)
}
