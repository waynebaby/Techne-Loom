use serde_json::{Map, Value, json};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MAX_CONTRACT_BYTES: u64 = 1024 * 1024;
const MAX_HTTP_BODY_BYTES: usize = 16 * 1024 * 1024;
const ASK_LIFETIME_SECONDS: u64 = 24 * 60 * 60;

pub(super) mod attachments;
pub(super) mod store;
pub(super) fn mark_applied(id: &str) -> super::Result<()> {
    store::mark_applied(&store_root(), id)
}
#[cfg(test)]
mod ask_parity;

#[derive(Clone)]
struct WorkerBootstrap {
    ask_id: String,
    root: PathBuf,
    contract: Value,
    created_at: u64,
    expires_at: u64,
    owner: Value,
    pairing_code: String,
}

pub(super) fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub(super) fn utc_text(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64;
    let day_seconds = seconds % 86_400;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    year += i64::from(month <= 2);
    let hour = day_seconds / 3_600;
    let minute = day_seconds % 3_600 / 60;
    let second = day_seconds % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn random_bytes<const N: usize>() -> super::Result<[u8; N]> {
    let mut bytes = [0_u8; N];
    #[cfg(unix)]
    {
        File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    }
    #[cfg(windows)]
    {
        #[link(name = "bcrypt")]
        unsafe extern "system" {
            fn BCryptGenRandom(
                algorithm: *mut std::ffi::c_void,
                buffer: *mut u8,
                length: u32,
                flags: u32,
            ) -> i32;
        }
        // BCRYPT_USE_SYSTEM_PREFERRED_RNG = 2.
        let status =
            unsafe { BCryptGenRandom(std::ptr::null_mut(), bytes.as_mut_ptr(), N as u32, 2) };
        if status < 0 {
            return Err(format!("OS random generator failed with NTSTATUS {status}").into());
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        return Err("secure random generation is unavailable on this platform".into());
    }
    Ok(bytes)
}

fn random_hex(length: usize) -> super::Result<String> {
    let mut remaining = length;
    let mut output = String::with_capacity(length * 2);
    while remaining > 0 {
        let bytes = random_bytes::<32>()?;
        let take = remaining.min(bytes.len());
        for byte in &bytes[..take] {
            output.push_str(&format!("{byte:02x}"));
        }
        remaining -= take;
    }
    Ok(output)
}

pub(super) fn store_root() -> PathBuf {
    if let Some(path) = std::env::var_os("TECHNE_LOOM_ASK_STORE_ROOT") {
        return PathBuf::from(path);
    }
    #[cfg(windows)]
    if let Some(path) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(path).join("Techne/Loom/asks");
    }
    if let Some(path) = std::env::var_os("XDG_STATE_HOME") {
        return PathBuf::from(path).join("techne-loom/asks");
    }
    if let Some(path) = std::env::var_os("HOME") {
        return PathBuf::from(path).join(".local/state/techne-loom/asks");
    }
    std::env::temp_dir().join("techne-loom-asks")
}

fn ask_directory(root: &Path, ask_id: &str) -> super::Result<PathBuf> {
    if ask_id.is_empty()
        || ask_id.len() > 128
        || !ask_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte))
    {
        return Err("invalid ask id".into());
    }
    Ok(root.join(ask_id))
}

fn apply_private_directory(path: &Path) -> super::Result<()> {
    fs::create_dir_all(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

pub(super) fn write_private_atomic(path: &Path, value: &Value) -> super::Result<()> {
    let temporary = path.with_extension(format!("tmp-{}", std::process::id()));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(&temporary)?;
    serde_json::to_writer(&mut file, value)?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    drop(file);
    if let Err(error) = replace_file(&temporary, path) {
        let _ = fs::remove_file(&temporary);
        return Err(error.into());
    }
    Ok(())
}

#[cfg(not(windows))]
pub(super) fn replace_file(source: &Path, destination: &Path) -> io::Result<()> {
    fs::rename(source, destination)
}

#[cfg(windows)]
pub(super) fn replace_file(source: &Path, destination: &Path) -> io::Result<()> {
    // The workflow writer holds a lock on the old file. Use Rust's rename,
    // which supports replacement of an open destination on recent Windows.
    // Retry only the same flushed bytes, never the workflow or submission.
    let mut waits = [10, 20, 40, 80, 160, 320].into_iter();
    loop {
        let Err(error) = fs::rename(source, destination) else {
            return Ok(());
        };
        if !matches!(error.raw_os_error(), Some(5 | 32 | 33)) {
            return Err(error);
        }
        let Some(ms) = waits.next() else {
            return Err(error);
        };
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
}

pub(super) fn read_state(root: &Path, ask_id: &str) -> super::Result<Value> {
    let path = ask_directory(root, ask_id)?.join("state.json");
    let state: Value = serde_json::from_reader(File::open(path)?)?;
    if state.get("askId").and_then(Value::as_str) != Some(ask_id)
        || !matches!(
            state.get("consumerKind").and_then(Value::as_u64),
            Some(0 | 1)
        )
    {
        return Err("ask state identity or consumer kind is invalid".into());
    }
    if state.get("submitted").and_then(Value::as_bool) == Some(true) {
        verify_submitted_state(root, &state)?;
    }
    Ok(state)
}

fn verify_submitted_state(root: &Path, state: &Value) -> super::Result<()> {
    let generation = state["generation"]
        .as_u64()
        .ok_or("submitted ask generation is invalid")?;
    if generation == 0 {
        return Err("submitted ask generation is invalid".into());
    }
    let receipt = state
        .get("receipt")
        .ok_or("submitted ask receipt is missing")?;
    if receipt["askId"] != state["askId"]
        || receipt["generation"] != generation
        || receipt["previousGeneration"] != generation - 1
        || receipt["consumerKind"] != state["consumerKind"]
        || receipt.get("owner") != state.get("owner")
        || receipt["answers"] != state["answers"]
    {
        return Err("submitted ask receipt identity is invalid".into());
    }
    let rows = receipt["answers"]
        .as_array()
        .ok_or("submitted ask answers are invalid")?;
    let mut submitted = Map::new();
    for row in rows {
        let question_id = nonempty(row.get("questionId"), "normalized question id")?;
        let mut answer = Map::new();
        if row.get("skipped").and_then(Value::as_bool) == Some(true) {
            answer.insert("skipped".to_owned(), json!(true));
        } else {
            if !row.get("value").is_none_or(Value::is_null) {
                answer.insert("value".to_owned(), row["value"].clone());
            }
            if let Some(free_text) = row.get("freeText") {
                answer.insert("freeText".to_owned(), free_text.clone());
            }
        }
        if submitted
            .insert(question_id.to_owned(), Value::Object(answer))
            .is_some()
        {
            return Err("submitted ask has duplicate question answers".into());
        }
    }
    if let Some(rows) = receipt["answers"].as_array() {
        for row in rows {
            if let Some(items) = row["attachments"].as_array() {
                let ids: Vec<Value> = items
                    .iter()
                    .filter_map(|a| a["attachmentId"].as_str().map(|s| json!(s)))
                    .collect();
                if !ids.is_empty() {
                    submitted
                        .entry(row["questionId"].as_str().unwrap_or_default().to_owned())
                        .or_insert_with(|| json!({}))
                        .as_object_mut()
                        .unwrap()
                        .insert("attachmentIds".to_owned(), Value::Array(ids));
                }
            }
        }
    }
    let normalized = validate_answers_with_attachments(
        &state["contract"],
        &Value::Object(submitted),
        &state["attachments"],
    )?;
    if normalized != *rows {
        return Err("submitted ask answer validation did not match the receipt".into());
    }
    let ask_id = state["askId"].as_str().ok_or("submitted ask id missing")?;
    for row in rows {
        for attachment in row["attachments"].as_array().into_iter().flatten() {
            attachments::verify_file(root, ask_id, attachment)
                .map_err(|e| format!("submitted attachment integrity check failed: {e}"))?;
        }
    }
    let request_hash = sha256(&serde_json::to_vec(&receipt["answers"])?);
    if receipt["requestHash"].as_str() != Some(request_hash.as_str()) {
        return Err("submitted ask request hash is invalid".into());
    }
    let integrity_hash = receipt["integrityHash"]
        .as_str()
        .ok_or("submitted ask integrity hash is missing")?
        .to_owned();
    let mut unsigned = receipt.clone();
    unsigned["integrityHash"] = json!("");
    if integrity_hash != sha256(&serde_json::to_vec(&unsigned)?) {
        return Err("submitted ask integrity hash is invalid".into());
    }
    Ok(())
}

/// Workflow bindings belong to the owning transition. The standalone worker
/// receives a sanitized copy and must never decide which context paths to write.
pub(super) fn validate_workflow_contract(transition: &Value) -> super::Result<()> {
    let contract = &transition["userInput"];
    let params = &transition["command"]["parameters"];
    if transition["stepKind"] != "askUser" {
        if !contract.is_null() {
            return Err("/userInput is valid only on an AskUser transition".into());
        }
        return Ok(());
    }
    if !params["skillHint"].is_null() && !params["skillHint"].is_string() {
        return Err("/command/parameters/skillHint must declare a string skillHint".into());
    }
    // Unstructured AskUser transitions retain the ordinary external-wait route.
    if contract.is_null() {
        return Ok(());
    }
    validate_contract(&mut contract.clone()).map_err(|e| format!("/userInput/{e}"))?;
    let required = params["requiredInputs"]
        .as_array()
        .ok_or("AskUser must declare requiredInputs")?;
    let mut paths = std::collections::BTreeSet::new();
    for group in contract["questionGroups"].as_array().unwrap() {
        for q in group["questions"].as_array().unwrap() {
            let path = nonempty(q.get("contextPath"), "/userInput/contextPath")?;
            if path.split('.').any(|part| part.trim().is_empty())
                || !required.iter().any(|p| p == path)
            {
                return Err(format!(
                    "/userInput/contextPath '{path}' is invalid or not declared in requiredInputs"
                )
                .into());
            }
            if !paths.insert(path) {
                return Err(
                    format!("/userInput/contextPath '{path}' is bound more than once").into(),
                );
            }
        }
    }
    for path in &paths {
        for (offset, _) in path.match_indices('.') {
            if paths.contains(&path[..offset]) {
                return Err(
                    format!("/userInput/contextPath '{path}' overlaps another question").into(),
                );
            }
        }
    }
    Ok(())
}

pub(super) fn validate_contract(contract: &mut Value) -> super::Result<()> {
    let object = contract
        .as_object_mut()
        .ok_or("contract must be a JSON object")?;
    if object.get("version").and_then(Value::as_u64) != Some(1) {
        return Err("version must be 1".into());
    }
    let groups = object
        .get_mut("questionGroups")
        .and_then(Value::as_array_mut)
        .ok_or("contract must declare questionGroups")?;
    if groups.is_empty() {
        return Err("contract must declare at least one question group".into());
    }
    let mut group_ids = std::collections::HashSet::new();
    let mut question_ids = std::collections::HashSet::new();
    for (group_index, group) in groups.iter_mut().enumerate() {
        let group = group
            .as_object_mut()
            .ok_or_else(|| format!("questionGroups/{group_index} must be an object"))?;
        let id = nonempty(group.get("id"), "question group id")?;
        let title = nonempty(group.get("title"), "question group title")?;
        let _ = (id, title);
        if !group_ids.insert(group["id"].as_str().unwrap().to_owned()) {
            return Err("question group ids must be unique".into());
        }
        let questions = group
            .get_mut("questions")
            .and_then(Value::as_array_mut)
            .ok_or("question group must declare questions")?;
        if questions.is_empty() {
            return Err("question group must contain a question".into());
        }
        for (question_index, question) in questions.iter_mut().enumerate() {
            let question = question.as_object_mut().ok_or_else(|| {
                format!("questionGroups/{group_index}/questions/{question_index} must be an object")
            })?;
            for field in ["id", "context", "intent", "prompt"] {
                nonempty(question.get(field), field)?;
            }
            let id = question["id"].as_str().unwrap().to_owned();
            for field in [
                "helpText",
                "mermaidContent",
                "svgContent",
                "imageUrl",
                "imageAlt",
            ] {
                if question
                    .get(field)
                    .is_some_and(|value| !value.is_null() && !value.is_string())
                {
                    return Err(format!("question '{id}' {field} must be a string").into());
                }
            }
            if !question_ids.insert(id.clone()) {
                return Err(format!("question id '{id}' is duplicated").into());
            }
            question.remove("contextPath");
            if question
                .get("required")
                .is_some_and(|value| !value.is_boolean())
            {
                return Err(format!("question '{id}' required must be boolean").into());
            }
            let answer_type = nonempty(question.get("type"), "question type")?;
            if !matches!(
                answer_type,
                "singleChoice"
                    | "multipleChoice"
                    | "text"
                    | "number"
                    | "boolean"
                    | "file"
                    | "audio"
            ) {
                return Err(format!(
                    "question '{id}' uses unsupported answer type '{answer_type}'"
                )
                .into());
            }
            let options = match question.get("options") {
                Some(value) => value
                    .as_array()
                    .cloned()
                    .ok_or("question options must be an array")?,
                None => Vec::new(),
            };
            let choice = answer_type == "singleChoice" || answer_type == "multipleChoice";
            if !choice && !options.is_empty() {
                return Err(format!("non-choice question '{id}' cannot declare options").into());
            }
            if choice {
                let mut values = std::collections::HashSet::new();
                for option in &options {
                    let option = option.as_object().ok_or("choice options must be objects")?;
                    let value = nonempty(option.get("value"), "choice option value")?;
                    nonempty(option.get("label"), "choice option label")?;
                    if !values.insert(value.to_owned()) {
                        return Err(format!("question '{id}' has duplicate option values").into());
                    }
                }
                let multiple = answer_type == "multipleChoice";
                if question
                    .get("multiple")
                    .is_some_and(|value| !value.is_boolean() && !value.is_null())
                {
                    return Err(format!("question '{id}' multiple must be boolean").into());
                }
                if question
                    .get("multiple")
                    .and_then(Value::as_bool)
                    .is_some_and(|value| value != multiple)
                {
                    return Err(
                        format!("question '{id}' multiple flag conflicts with its type").into(),
                    );
                }
            } else if question
                .get("multiple")
                .is_some_and(|value| !value.is_null())
            {
                return Err(format!("non-choice question '{id}' cannot declare multiple").into());
            }
            validate_question_constraints(&id, answer_type, question.get("constraints"))?;
            if choice {
                let limit = if answer_type == "singleChoice" {
                    1
                } else {
                    options.len() as u64 + 1
                };
                if let Some(c) = question.get("constraints")
                    && ["minSelections", "maxSelections"]
                        .iter()
                        .any(|key| c[*key].as_u64().is_some_and(|n| n > limit))
                {
                    return Err(format!("question '{id}' selection limit exceeds the number of distinct options plus Other or the single-choice limit").into());
                }
            }
            // A default is only a prefill. Validate it without supplying it as a
            // missing answer, using the same option, type and bound checks.
            if let Some(default) = question.get("defaultValue").filter(|v| !v.is_null()) {
                let prefill = json!({"questionGroups":[{"questions":[question]}]});
                validate_answers_with_attachments(
                    &prefill,
                    &json!({(id.clone()):{"value":default}}),
                    &json!([]),
                )
                .map_err(|e| format!("question '{id}' invalid defaultValue: {e}"))?;
            }
        }
    }
    Ok(())
}

fn nonempty<'a>(value: Option<&'a Value>, label: &str) -> super::Result<&'a str> {
    value
        .and_then(Value::as_str)
        .filter(|text| !text.trim().is_empty())
        .ok_or_else(|| format!("{label} must be a non-empty string").into())
}

fn validate_question_constraints(
    id: &str,
    answer_type: &str,
    constraints: Option<&Value>,
) -> super::Result<()> {
    let Some(constraints) = constraints else {
        return Ok(());
    };
    let constraints = constraints
        .as_object()
        .ok_or("question constraints must be an object")?;
    for field in ["minLength", "maxLength", "minSelections", "maxSelections"] {
        if constraints.contains_key(field) && constraints[field].as_u64().is_none() {
            return Err(format!(
                "question '{id}' constraint '{field}' must be a non-negative integer"
            )
            .into());
        }
    }
    for field in ["minimum", "maximum"] {
        if constraints.contains_key(field)
            && constraints[field]
                .as_f64()
                .is_none_or(|value| !value.is_finite())
        {
            return Err(
                format!("question '{id}' constraint '{field}' must be a finite number").into(),
            );
        }
    }
    if constraints.contains_key("maxAttachmentBytes")
        && constraints["maxAttachmentBytes"]
            .as_u64()
            .is_none_or(|n| n == 0)
    {
        return Err(
            format!("question '{id}' maxAttachmentBytes must be a positive integer").into(),
        );
    }
    if let Some(media_types) = constraints.get("allowedMediaTypes") {
        let values = media_types
            .as_array()
            .ok_or("allowedMediaTypes must be an array")?;
        let mut types = std::collections::HashSet::new();
        if values.iter().any(|value| {
            value.as_str().is_none_or(|m| {
                !attachments::valid_media_type(m) || !types.insert(m.to_ascii_lowercase())
            })
        }) {
            return Err(format!("question '{id}' has invalid allowedMediaTypes").into());
        }
    }
    let min_length = constraints.get("minLength").and_then(Value::as_u64);
    let max_length = constraints.get("maxLength").and_then(Value::as_u64);
    let minimum = constraints.get("minimum").and_then(Value::as_f64);
    let maximum = constraints.get("maximum").and_then(Value::as_f64);
    let min_selections = constraints.get("minSelections").and_then(Value::as_u64);
    let max_selections = constraints.get("maxSelections").and_then(Value::as_u64);
    let attachment = constraints.contains_key("maxAttachmentBytes")
        || constraints
            .get("allowedMediaTypes")
            .and_then(Value::as_array)
            .is_some_and(|items| !items.is_empty());
    let text = min_length.is_some() || max_length.is_some();
    let number = minimum.is_some() || maximum.is_some();
    let selection = min_selections.is_some() || max_selections.is_some();
    if (text && answer_type != "text")
        || (number && answer_type != "number")
        || (selection && !matches!(answer_type, "singleChoice" | "multipleChoice"))
        || ((constraints.contains_key("maxAttachmentBytes") || attachment)
            && !matches!(answer_type, "file" | "audio"))
    {
        return Err(
            format!("question '{id}' has constraints that do not apply to its type").into(),
        );
    }
    if min_length
        .zip(max_length)
        .is_some_and(|(min, max)| min > max)
        || minimum.zip(maximum).is_some_and(|(min, max)| min > max)
        || min_selections
            .zip(max_selections)
            .is_some_and(|(min, max)| min > max)
        || max_selections == Some(0)
    {
        return Err(format!("question '{id}' has inconsistent constraints").into());
    }
    Ok(())
}

pub(super) fn validate_answers_with_attachments(
    contract: &Value,
    answers: &Value,
    attachment_metadata: &Value,
) -> super::Result<Vec<Value>> {
    validate_answers(contract, answers, attachment_metadata, true)
}

fn validate_answers(
    contract: &Value,
    answers: &Value,
    attachment_metadata: &Value,
    complete: bool,
) -> super::Result<Vec<Value>> {
    let answers = answers
        .as_object()
        .ok_or("answers must be an object keyed by question id")?;
    let groups = contract["questionGroups"]
        .as_array()
        .ok_or("missing question groups")?;
    let mut normalized = Vec::new();
    let mut known = std::collections::HashSet::new();
    for group in groups {
        for question in group["questions"].as_array().ok_or("missing questions")? {
            let id = super::field(question, "id")?;
            known.insert(id);
            if !complete && !answers.contains_key(id) {
                continue;
            }
            let answer = answers
                .get(id)
                .ok_or_else(|| format!("question '{id}' must be answered or explicitly skipped"))?;
            let answer = answer
                .as_object()
                .ok_or_else(|| format!("answer '{id}' must be an object"))?;
            if answer.keys().any(|key| {
                !matches!(
                    key.as_str(),
                    "value" | "freeText" | "skipped" | "attachmentIds"
                )
            }) {
                return Err(format!("answer '{id}' contains unsupported fields").into());
            }
            if answer
                .get("skipped")
                .is_some_and(|value| !value.is_boolean())
            {
                return Err(format!("answer '{id}' skipped must be boolean").into());
            }
            if answer
                .get("freeText")
                .is_some_and(|value| !value.is_null() && !value.is_string())
            {
                return Err(format!("answer '{id}' freeText must be a string").into());
            }
            if let Some(attachments) = answer.get("attachmentIds") {
                let ids = attachments
                    .as_array()
                    .ok_or_else(|| format!("answer '{id}' attachmentIds must be an array"))?;
                if ids.iter().any(|item| item.as_str().is_none()) {
                    return Err(format!("answer '{id}' attachmentIds must contain strings").into());
                }
            }
            let skipped = answer
                .get("skipped")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if skipped {
                if question
                    .get("required")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                    || answer.get("value").is_some_and(|v| !v.is_null())
                    || answer.get("freeText").is_some_and(|v| !v.is_null())
                    || answer
                        .get("attachmentIds")
                        .and_then(Value::as_array)
                        .is_some_and(|ids| !ids.is_empty())
                {
                    return Err(
                        format!("required or answered question '{id}' cannot be skipped").into(),
                    );
                }
                normalized
                    .push(json!({"questionId":id,"value":null,"skipped":true,"attachments":[]}));
                continue;
            }
            let value = answer.get("value").filter(|v| !v.is_null()).cloned();
            let free_text = answer
                .get("freeText")
                .and_then(Value::as_str)
                .filter(|text| !text.trim().is_empty());
            let constraints = question.get("constraints").and_then(Value::as_object);
            let mut attachment_rows = Vec::new();
            let answer_type = super::field(question, "type")?;
            if !matches!(answer_type, "file" | "audio")
                && answer
                    .get("attachmentIds")
                    .and_then(Value::as_array)
                    .is_some_and(|ids| !ids.is_empty())
            {
                return Err(format!("question '{id}' type cannot contain attachments").into());
            }
            match answer_type {
                "number" | "boolean" if free_text.is_some() && value.is_none() => {}
                "text" => {
                    let text = value
                        .as_ref()
                        .and_then(Value::as_str)
                        .ok_or_else(|| format!("text answer '{id}' must be a string"))?;
                    if free_text.is_some()
                        || constraints
                            .and_then(|c| c.get("minLength"))
                            .and_then(Value::as_u64)
                            .is_some_and(|n| text.encode_utf16().count() < n as usize)
                        || constraints
                            .and_then(|c| c.get("maxLength"))
                            .and_then(Value::as_u64)
                            .is_some_and(|n| text.encode_utf16().count() > n as usize)
                    {
                        return Err(format!("text answer '{id}' violates its contract").into());
                    }
                }
                "number" => {
                    let number = value
                        .as_ref()
                        .and_then(Value::as_f64)
                        .filter(|number| number.is_finite())
                        .ok_or_else(|| format!("number answer '{id}' must be finite"))?;
                    if constraints
                        .and_then(|c| c.get("minimum"))
                        .and_then(Value::as_f64)
                        .is_some_and(|minimum| number < minimum)
                        || constraints
                            .and_then(|c| c.get("maximum"))
                            .and_then(Value::as_f64)
                            .is_some_and(|maximum| number > maximum)
                    {
                        return Err(format!("number answer '{id}' violates its contract").into());
                    }
                }
                "boolean" => {
                    if !value.as_ref().is_some_and(Value::is_boolean) {
                        return Err(format!("boolean answer '{id}' must be true or false").into());
                    }
                }
                "file" | "audio" => {
                    if value.as_ref().is_some_and(|value| !value.is_null())
                        || free_text.is_some_and(|text| text.trim().is_empty())
                    {
                        return Err(format!("{answer_type} answer '{id}' must contain attachment ids or non-empty freeText").into());
                    }
                    let ids = answer
                        .get("attachmentIds")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    if ids.len() > 1 || (ids.is_empty() && free_text.is_none()) {
                        return Err(format!("{answer_type} answer '{id}' must contain one attachment or non-empty freeText").into());
                    }
                    let mut selected = Vec::new();
                    for id_value in &ids {
                        let attachment_id = id_value
                            .as_str()
                            .filter(|id| !id.is_empty())
                            .ok_or_else(|| {
                                format!("{answer_type} answer '{id}' has invalid attachment id")
                            })?;
                        let metadata = attachment_metadata
                            .as_array()
                            .and_then(|all| all.iter().find(|a| a["attachmentId"] == attachment_id))
                            .ok_or_else(|| {
                                format!("attachment '{attachment_id}' is not part of this ask")
                            })?;
                        if metadata["questionId"] != id
                            || metadata["length"].as_u64().unwrap_or(0) == 0
                            || metadata["sha256"].as_str().is_none_or(|hash| {
                                hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit())
                            })
                            || !metadata["mediaType"]
                                .as_str()
                                .is_some_and(attachments::valid_media_type)
                        {
                            return Err(format!("attachment '{attachment_id}' metadata is invalid or belongs to another question").into());
                        }
                        let media = metadata["mediaType"].as_str().unwrap_or_default();
                        if answer_type == "audio"
                            && !media.to_ascii_lowercase().starts_with("audio/")
                        {
                            return Err(format!("attachment '{attachment_id}' is not audio").into());
                        }
                        if let Some(allowed) = constraints.and_then(|c| c.get("allowedMediaTypes"))
                            && !attachments::media_matches(media, allowed)
                        {
                            return Err(format!(
                                "attachment '{attachment_id}' media type is not allowed"
                            )
                            .into());
                        }
                        if constraints
                            .and_then(|c| c.get("maxAttachmentBytes"))
                            .and_then(Value::as_u64)
                            .is_some_and(|max| {
                                metadata["length"].as_u64().unwrap_or(u64::MAX) > max
                            })
                        {
                            return Err(format!(
                                "attachment '{attachment_id}' exceeds the size limit"
                            )
                            .into());
                        }
                        selected.push(metadata.clone());
                    }
                    attachment_rows = selected;
                }
                "singleChoice" => {
                    if free_text.is_some() {
                        if value.is_some() {
                            return Err(format!("single-choice answer '{id}' is invalid").into());
                        }
                    } else {
                        let selected = value.as_ref().and_then(Value::as_str).ok_or_else(|| {
                            format!("single-choice answer '{id}' must be an option string")
                        })?;
                        if !question["options"].as_array().is_some_and(|options| {
                            options.iter().any(|option| option["value"] == selected)
                        }) {
                            return Err(format!(
                                "single-choice answer '{id}' is not a declared option"
                            )
                            .into());
                        }
                    }
                }
                "multipleChoice" => {
                    let values: &[Value] =
                        match &value {
                            Some(Value::Array(items)) => items,
                            None if free_text.is_some() => &[],
                            _ => return Err(format!(
                                "multiple-choice answer '{id}' must be an array or include Other"
                            )
                            .into()),
                        };
                    let mut selected = std::collections::HashSet::new();
                    for item in values {
                        let option = item
                            .as_str()
                            .ok_or("multiple-choice values must be strings")?;
                        if !selected.insert(option)
                            || !question["options"].as_array().is_some_and(|options| {
                                options.iter().any(|declared| declared["value"] == option)
                            })
                        {
                            return Err(format!(
                                "multiple-choice answer '{id}' contains invalid options"
                            )
                            .into());
                        }
                    }
                    let count = values.len() + usize::from(free_text.is_some());
                    if free_text.is_some_and(|text| selected.contains(text))
                        || constraints
                            .and_then(|c| c.get("minSelections"))
                            .and_then(Value::as_u64)
                            .is_some_and(|minimum| count < minimum as usize)
                        || constraints
                            .and_then(|c| c.get("maxSelections"))
                            .and_then(Value::as_u64)
                            .is_some_and(|maximum| count > maximum as usize)
                    {
                        return Err(format!(
                            "multiple-choice answer '{id}' violates its selection bounds"
                        )
                        .into());
                    }
                }
                _ => return Err(format!("question '{id}' uses unsupported answer type").into()),
            }
            let mut normalized_answer = json!({"questionId":id,"value":value,"skipped":false,"attachments":attachment_rows});
            if let Some(text) = free_text {
                normalized_answer["freeText"] = json!(text);
            }
            normalized.push(normalized_answer);
        }
    }
    if answers.keys().any(|id| !known.contains(id.as_str())) {
        return Err("answers contain an unknown question id".into());
    }
    Ok(normalized)
}

pub(super) fn sha256(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut bytes = data.to_vec();
    let bit_length = (bytes.len() as u64).wrapping_mul(8);
    bytes.push(0x80);
    while bytes.len() % 64 != 56 {
        bytes.push(0);
    }
    bytes.extend_from_slice(&bit_length.to_be_bytes());
    let mut h = [
        0x6a09e667_u32,
        0xbb67ae85,
        0x3c6ef372,
        0xa54ff53a,
        0x510e527f,
        0x9b05688c,
        0x1f83d9ab,
        0x5be0cd19,
    ];
    for chunk in bytes.chunks_exact(64) {
        let mut w = [0_u32; 64];
        for (index, word) in chunk.chunks_exact(4).enumerate() {
            w[index] = u32::from_be_bytes(word.try_into().unwrap());
        }
        for index in 16..64 {
            let s0 = w[index - 15].rotate_right(7)
                ^ w[index - 15].rotate_right(18)
                ^ (w[index - 15] >> 3);
            let s1 = w[index - 2].rotate_right(17)
                ^ w[index - 2].rotate_right(19)
                ^ (w[index - 2] >> 10);
            w[index] = w[index - 16]
                .wrapping_add(s0)
                .wrapping_add(w[index - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for index in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let choice = (e & f) ^ (!e & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(choice)
                .wrapping_add(K[index])
                .wrapping_add(w[index]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let majority = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(majority);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        for (slot, value) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(value);
        }
    }
    h.iter().map(|word| format!("{word:08x}")).collect()
}

pub(super) fn state_path(root: &Path, ask_id: &str) -> super::Result<PathBuf> {
    Ok(ask_directory(root, ask_id)?.join("state.json"))
}

fn make_initial_state(bootstrap: &WorkerBootstrap) -> Value {
    json!({
        "schemaVersion":1,
        "askId":bootstrap.ask_id,
        "owner":bootstrap.owner,"consumerKind":u8::from(bootstrap.owner.is_null()),
        "generation":0,
        "createdAtUtc":utc_text(bootstrap.created_at),
        "expiresAtUtc":utc_text(bootstrap.expires_at),
        "contract":bootstrap.contract,
        "submitted":false,
        "draftAnswers":{},
        "answers":[],
        "attachments":[],
        "receipt":null
    })
}

fn start(args: &[String]) -> super::Result<Value> {
    if args.len() != 2 || args[0] != "--contract-file" {
        return Err("Usage: loom ask start --contract-file <path>".into());
    }
    let contract_path = Path::new(&args[1]);
    if !contract_path.is_file() || fs::metadata(contract_path)?.len() > MAX_CONTRACT_BYTES {
        return Err("contract file is missing or exceeds the 1 MiB limit".into());
    }
    launch(
        serde_json::from_reader(File::open(contract_path)?)?,
        Value::Null,
    )
}

// A long-lived worker must not keep the caller's capture pipes open after
// the CLI exits. CreateProcess inherits additional inheritable handles even
// when the worker has separate stdin, stdout and stderr handles.
#[cfg(windows)]
fn isolate_caller_pipes() -> io::Result<()> {
    use std::os::windows::io::{AsRawHandle, RawHandle};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileType(file: RawHandle) -> u32;
        fn SetHandleInformation(file: RawHandle, mask: u32, flags: u32) -> i32;
    }
    const FILE_TYPE_PIPE: u32 = 3;
    const HANDLE_FLAG_INHERIT: u32 = 1;
    for handle in [
        io::stdin().as_raw_handle(),
        io::stdout().as_raw_handle(),
        io::stderr().as_raw_handle(),
    ] {
        // The standard streams own these handles. Only the inheritance bit
        // changes. The active CLI and MCP session retain access to all three.
        if unsafe { GetFileType(handle) } == FILE_TYPE_PIPE
            && unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0) } == 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

fn launch(mut contract: Value, owner: Value) -> super::Result<Value> {
    if serde_json::to_vec(&contract)?.len() > MAX_CONTRACT_BYTES as usize {
        return Err("ask contract too large".into());
    }
    if owner.is_null() {
        validate_contract(&mut contract)?;
    } else {
        // Only a paired workflow browser receives the declared context paths.
        validate_contract(&mut contract.clone())?;
    }
    let root = store_root();
    apply_private_directory(&root)?;
    let ask_id = random_hex(16)?;
    let bootstrap = WorkerBootstrap {
        ask_id: ask_id.clone(),
        root: root.clone(),
        contract,
        created_at: now_seconds(),
        expires_at: now_seconds() + ASK_LIFETIME_SECONDS,
        owner,
        pairing_code: random_hex(32)?,
    };
    launch_worker(&bootstrap, &std::env::current_exe()?)
}

fn worker_command(executable: &Path) -> Command {
    let mut command = Command::new(executable);
    command
        .arg("--ask-user-worker")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    command
}

fn launch_worker(bootstrap: &WorkerBootstrap, executable: &Path) -> super::Result<Value> {
    let ask_dir = ask_directory(&bootstrap.root, &bootstrap.ask_id)?;
    // This launch owns only a newly created directory. Never remove an existing
    // session if the operating system rejects creating or spawning the worker.
    fs::create_dir(&ask_dir)?;
    let result = spawn_worker(bootstrap, executable, &ask_dir);
    if result.is_err() {
        let _ = fs::remove_dir_all(&ask_dir);
    }
    result
}

fn spawn_worker(
    bootstrap: &WorkerBootstrap,
    executable: &Path,
    ask_dir: &Path,
) -> super::Result<Value> {
    apply_private_directory(ask_dir)?;
    #[cfg(windows)]
    isolate_caller_pipes()?;
    let mut child = worker_command(executable).spawn()?;
    let bootstrap_json = json!({
        "askId":bootstrap.ask_id,
        "owner":bootstrap.owner,
        "root":bootstrap.root,
        "contract":bootstrap.contract,
        "createdAt":bootstrap.created_at,
        "expiresAt":bootstrap.expires_at,
        "pairingCode":bootstrap.pairing_code
    });
    let mut child_stdin = child
        .stdin
        .take()
        .ok_or("ask worker stdin was unavailable")?;
    serde_json::to_writer(&mut child_stdin, &bootstrap_json)?;
    child_stdin.write_all(b"\n")?;
    drop(child_stdin);
    let mut ready_line = String::new();
    BufReader::new(
        child
            .stdout
            .take()
            .ok_or("ask worker stdout was unavailable")?,
    )
    .read_line(&mut ready_line)?;
    let ready: Value =
        serde_json::from_str(ready_line.trim()).map_err(|_| "ask worker failed to become ready")?;
    if ready.get("ready").and_then(Value::as_bool) != Some(true) {
        return Err("ask worker failed to become ready".into());
    }
    let port = ready
        .get("port")
        .and_then(Value::as_u64)
        .filter(|port| *port > 0 && *port <= 65535)
        .ok_or("ask worker returned an invalid loopback port")?;
    Ok(json!({
        "action":"start",
        "payload":{
    "askId":bootstrap.ask_id,
            "url":format!("http://127.0.0.1:{port}/#pair={}", bootstrap.pairing_code),
            "expiresAtUtc":utc_text(bootstrap.expires_at)
        }
    }))
}

fn result(args: &[String], wait: bool) -> super::Result<Value> {
    let mut ask_id = None;
    let mut timeout = 300_u64;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--ask-id" if index + 1 < args.len() => {
                ask_id = Some(args[index + 1].clone());
                index += 2;
            }
            "--wait-timeout-seconds" if wait && index + 1 < args.len() => {
                timeout = args[index + 1]
                    .parse()
                    .map_err(|_| "wait timeout must be a non-negative integer")?;
                index += 2;
            }
            _ => return Err("invalid standalone ask result/wait arguments".into()),
        }
    }
    let ask_id = ask_id.ok_or("--ask-id is required")?;
    let root = store_root();
    let deadline = now_seconds().saturating_add(timeout);
    loop {
        let current = read_state(&root, &ask_id)?;
        if current["consumerKind"] != 1 {
            return Err("workflow questions must be resumed by the owner".into());
        }
        if wait
            && current["submitted"] == false
            && now_seconds() >= parse_utc(&current["expiresAtUtc"])?
        {
            return Err(format!("ask '{ask_id}' has expired").into());
        }
        if current["submitted"].as_bool() == Some(true)
            || !wait
            || now_seconds() >= deadline
            || now_seconds() >= parse_utc(&current["expiresAtUtc"])?
        {
            let result = json!({
                "askId":current["askId"],
                "consumerKind":current["consumerKind"],
                "submitted":current["submitted"],
                "generation":current["generation"],
                "expiresAtUtc":current["expiresAtUtc"],
                "answers":current["answers"],
                "receipt":current["receipt"]
            });
            return Ok(
                json!({"action":if wait { "wait" } else { "result" },"payload":{"result":result}}),
            );
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

pub(super) fn parse_utc(value: &Value) -> super::Result<u64> {
    let text = value.as_str().ok_or("invalid ask expiry")?;
    // All locally-created times are whole seconds. Parse by reconstructing from Unix time
    // through a small civil-date inverse; retain a bounded timeout if the state was edited.
    if !text.is_ascii() || text.len() != 20 || !text.ends_with('Z') {
        return Err("invalid ask expiry".into());
    }
    let year: i64 = text[0..4].parse()?;
    let month: i64 = text[5..7].parse()?;
    let day: i64 = text[8..10].parse()?;
    let hour: u64 = text[11..13].parse()?;
    let minute: u64 = text[14..16].parse()?;
    let second: u64 = text[17..19].parse()?;
    let adjusted_year = year - i64::from(month <= 2);
    let era = if adjusted_year >= 0 {
        adjusted_year
    } else {
        adjusted_year - 399
    } / 400;
    let yoe = adjusted_year - era * 400;
    let adjusted_month = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * adjusted_month + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    let stamp = (days.max(0) as u64).saturating_mul(86_400) + hour * 3_600 + minute * 60 + second;
    if utc_text(stamp) != text {
        return Err("invalid ask timestamp".into());
    }
    Ok(stamp)
}

pub fn run(args: &[String]) -> super::Result<Value> {
    let Some(command) = args.first().map(String::as_str) else {
        return Err("Usage: loom ask <start|result|wait> [options]".into());
    };
    match command {
        "start" => start(&args[1..]),
        "result" => result(&args[1..], false),
        "wait" => result(&args[1..], true),
        _ => Err(format!("unknown ask command '{command}'").into()),
    }
}

pub fn serve_worker() -> super::Result<()> {
    let mut line = String::new();
    io::stdin().lock().read_line(&mut line)?;
    let value: Value = serde_json::from_str(&line)?;
    let bootstrap = WorkerBootstrap {
        ask_id: value["askId"]
            .as_str()
            .ok_or("worker bootstrap missing askId")?
            .to_owned(),
        root: PathBuf::from(
            value["root"]
                .as_str()
                .ok_or("worker bootstrap missing root")?,
        ),
        contract: value["contract"].clone(),
        created_at: value["createdAt"]
            .as_u64()
            .ok_or("worker bootstrap missing createdAt")?,
        expires_at: value["expiresAt"]
            .as_u64()
            .ok_or("worker bootstrap missing expiresAt")?,
        owner: value["owner"].clone(),
        pairing_code: value["pairingCode"]
            .as_str()
            .ok_or("worker bootstrap missing pairingCode")?
            .to_owned(),
    };
    if bootstrap.expires_at <= now_seconds() || bootstrap.pairing_code.len() != 64 {
        return Err("worker bootstrap is invalid or expired".into());
    }
    let mut contract = bootstrap.contract.clone();
    validate_contract(&mut contract)?;
    // Bind receipts to the same sanitized contract used by existing sessions.
    let mut initial = make_initial_state(&bootstrap);
    initial["contract"] = contract;
    store::save(&bootstrap.root, &initial, true, &store::DEFAULT)?;
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    listener.set_nonblocking(true)?;
    let port = listener.local_addr()?.port();
    println!("{}", json!({"ready":true,"port":port}));
    io::stdout().flush()?;
    let mut session_token: Option<String> = None;
    let mut pairing_consumed = false;
    let mut closing = None;
    loop {
        if now_seconds() >= bootstrap.expires_at {
            return Ok(());
        }
        // Let the paired browser confirm its receipt once right after submit.
        // The short grace period does not accept any further writes.
        if closing.is_none() && read_state(&bootstrap.root, &bootstrap.ask_id)?["submitted"] == true
        {
            if !pairing_consumed {
                return Ok(());
            }
            closing = Some(std::time::Instant::now() + Duration::from_secs(1));
        }
        let timeout = match closing {
            Some(deadline) => match deadline.checked_duration_since(std::time::Instant::now()) {
                Some(left) if !left.is_zero() => left,
                _ => return Ok(()),
            },
            None => Duration::from_secs(10),
        };
        match listener.accept() {
            Ok((mut stream, address)) => {
                if !address.ip().is_loopback() {
                    continue;
                }
                // BSD may inherit O_NONBLOCK from the listener. Read a full request with a deadline.
                stream.set_nonblocking(false)?;
                stream.set_write_timeout(Some(timeout))?;
                stream.set_read_timeout(Some(timeout))?;
                let response = match read_http_request(&mut stream) {
                    Ok(request)
                        if closing.is_some()
                            && (request.method != "GET" || request.target != "/api/status") =>
                    {
                        HttpResponse::json(410, json!({"error":"Ask session is complete."}))
                    }
                    Ok(request) => handle_http(
                        &bootstrap,
                        port,
                        request,
                        &mut pairing_consumed,
                        &mut session_token,
                    ),
                    Err(message) => HttpResponse::json(400, json!({"error":message})),
                };
                let confirmed = closing.is_some() && response.status == 200;
                write_http_response(&mut stream, response)?;
                if confirmed {
                    return Ok(());
                }
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(50))
            }
            Err(error) => return Err(error.into()),
        }
    }
}

struct HttpRequest {
    method: String,
    target: String,
    headers: Map<String, Value>,
    body: Vec<u8>,
}
struct HttpResponse {
    status: u16,
    content_type: String,
    body: Vec<u8>,
}

impl HttpResponse {
    fn json(status: u16, value: Value) -> Self {
        Self {
            status,
            content_type: "application/json; charset=utf-8".to_owned(),
            body: serde_json::to_vec(&value).unwrap_or_default(),
        }
    }
    fn text(status: u16, content_type: &'static str, body: &str) -> Self {
        Self {
            status,
            content_type: content_type.to_owned(),
            body: body.as_bytes().to_vec(),
        }
    }
    fn bytes(status: u16, content_type: String, body: Vec<u8>) -> Self {
        Self {
            status,
            content_type,
            body,
        }
    }
}

fn read_http_request(stream: &mut TcpStream) -> Result<HttpRequest, String> {
    let mut bytes = Vec::new();
    let header_end = loop {
        if let Some(index) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
            break index + 4;
        }
        if bytes.len() > 16 * 1024 {
            return Err("HTTP headers exceed limit".into());
        }
        let mut buffer = [0_u8; 2048];
        let count = stream
            .read(&mut buffer)
            .map_err(|error| error.to_string())?;
        if count == 0 {
            return Err("incomplete HTTP headers".into());
        }
        bytes.extend_from_slice(&buffer[..count]);
    };
    let header_text = std::str::from_utf8(&bytes[..header_end])
        .map_err(|_| "HTTP headers are not UTF-8".to_owned())?;
    let mut lines = header_text.split("\r\n");
    let mut request_line = lines.next().unwrap_or_default().split_whitespace();
    let method = request_line
        .next()
        .ok_or_else(|| "invalid HTTP request line".to_owned())?
        .to_owned();
    let target = request_line
        .next()
        .ok_or_else(|| "invalid HTTP request line".to_owned())?
        .to_owned();
    if request_line.next() != Some("HTTP/1.1") {
        return Err("only HTTP/1.1 is supported".into());
    }
    let mut headers = Map::new();
    let mut content_length = 0_usize;
    for line in lines {
        if line.is_empty() {
            break;
        }
        let (name, value) = line
            .split_once(':')
            .ok_or_else(|| "invalid HTTP header".to_owned())?;
        let name = name.to_ascii_lowercase();
        let value = value.trim().to_owned();
        if name == "content-length" {
            content_length = value
                .parse()
                .map_err(|_| "invalid Content-Length".to_owned())?;
        }
        if name == "transfer-encoding" {
            return Err("Transfer-Encoding is not supported".into());
        }
        headers.insert(name, json!(value));
    }
    if content_length > MAX_HTTP_BODY_BYTES {
        return Err("HTTP body exceeds limit".into());
    }
    while bytes.len() - header_end < content_length {
        let mut buffer = [0_u8; 8192];
        let count = stream
            .read(&mut buffer)
            .map_err(|error| error.to_string())?;
        if count == 0 {
            return Err("incomplete HTTP body".into());
        }
        bytes.extend_from_slice(&buffer[..count]);
    }
    Ok(HttpRequest {
        method,
        target,
        headers,
        body: bytes[header_end..header_end + content_length].to_vec(),
    })
}

fn header<'a>(request: &'a HttpRequest, name: &str) -> Option<&'a str> {
    request.headers.get(name).and_then(Value::as_str)
}

fn handle_http(
    bootstrap: &WorkerBootstrap,
    port: u16,
    request: HttpRequest,
    pairing_consumed: &mut bool,
    session_token: &mut Option<String>,
) -> HttpResponse {
    if now_seconds() >= bootstrap.expires_at {
        return HttpResponse::json(410, json!({"error":"Ask session has expired."}));
    }
    let origin = format!("http://127.0.0.1:{port}");
    if header(&request, "host") != Some(format!("127.0.0.1:{port}").as_str()) {
        return HttpResponse::json(
            403,
            json!({"error":"Host is not the loopback session host."}),
        );
    }
    if request.target.starts_with("/api/") && request.target.contains('?') {
        return HttpResponse::json(400, json!({"error":"API query strings are not accepted."}));
    }
    if request.method == "GET" && request.target == "/" {
        return HttpResponse::text(200, "text/html; charset=utf-8", INDEX_HTML);
    }
    if request.method == "GET" && request.target == "/answer-validator.js" {
        return HttpResponse::text(200, "text/javascript; charset=utf-8", VALIDATOR_JS);
    }
    if request.method == "GET" && request.target == "/app.js" {
        return HttpResponse::text(200, "text/javascript; charset=utf-8", APP_JS);
    }
    if request.method == "GET" && request.target == "/style.css" {
        return HttpResponse::text(200, "text/css; charset=utf-8", STYLE_CSS);
    }
    if matches!(request.method.as_str(), "POST" | "PUT")
        && header(&request, "origin") != Some(origin.as_str())
    {
        return HttpResponse::json(403, json!({"error":"A same-origin request is required."}));
    }
    if request.method == "POST" && request.target == "/api/session" {
        if *pairing_consumed {
            return HttpResponse::json(409, json!({"error":"Pairing code has already been used."}));
        }
        let body: Value = match serde_json::from_slice(&request.body) {
            Ok(value) => value,
            Err(_) => return HttpResponse::json(400, json!({"error":"Invalid JSON."})),
        };
        let supplied = body
            .get("pairingCode")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if !constant_time_equal(supplied.as_bytes(), bootstrap.pairing_code.as_bytes()) {
            return HttpResponse::json(403, json!({"error":"Invalid pairing code."}));
        }
        let token = match random_hex(32) {
            Ok(value) => value,
            Err(_) => {
                return HttpResponse::json(500, json!({"error":"Secure token generation failed."}));
            }
        };
        *pairing_consumed = true;
        *session_token = Some(token.clone());
        return HttpResponse::json(200, json!({"token":token}));
    }
    if !request.target.starts_with("/api/") {
        return HttpResponse::json(404, json!({"error":"Not found."}));
    }
    let expected = format!("Bearer {}", session_token.as_deref().unwrap_or(""));
    if session_token.is_none() || header(&request, "authorization") != Some(expected.as_str()) {
        return HttpResponse::json(401, json!({"error":"A valid ask session is required."}));
    }
    if request.method == "PUT" && request.target == "/api/draft" {
        let Ok(body) = serde_json::from_slice::<Value>(&request.body) else {
            return HttpResponse::json(400, json!({"error":"Invalid JSON."}));
        };
        let Some(generation) = body["expectedGeneration"].as_u64() else {
            return HttpResponse::json(400, json!({"error":"Missing generation."}));
        };
        let Ok(_guard) = lock_submission(&bootstrap.root, &bootstrap.ask_id) else {
            return HttpResponse::json(409, json!({"error":"submission in progress"}));
        };
        let Ok(mut state) = read_state(&bootstrap.root, &bootstrap.ask_id) else {
            return HttpResponse::json(500, json!({"error":"Ask state is unavailable."}));
        };
        if state["submitted"] != false || state["generation"] != generation {
            return HttpResponse::json(409, json!({"error":"Stale generation."}));
        }
        if let Err(e) = store::draft(&bootstrap.root, &mut state, generation, &body["answers"]) {
            return HttpResponse::json(422, json!({"error":e.to_string()}));
        }
    }
    if (request.method == "GET"
        && matches!(
            request.target.as_str(),
            "/api/ask" | "/api/status" | "/api/offline"
        ))
        || (request.method == "PUT" && request.target == "/api/draft")
    {
        let state = match read_state(&bootstrap.root, &bootstrap.ask_id) {
            Ok(value) => value,
            Err(_) => return HttpResponse::json(500, json!({"error":"Ask state is unavailable."})),
        };
        if request.target == "/api/status" {
            let status = if state["submitted"] == true {
                "submitted"
            } else {
                "pending"
            };
            return HttpResponse::json(
                200,
                json!({"status":status,"generation":state["generation"],"receipt":state["receipt"]}),
            );
        }
        let contract = if request.target == "/api/ask" && !bootstrap.owner.is_null() {
            &bootstrap.contract
        } else {
            &state["contract"]
        };
        let snapshot = json!({"askId":state["askId"],"generation":state["generation"],"contract":contract,"attachments":state["attachments"],"draftAnswers":state["draftAnswers"]});
        if request.target == "/api/offline" {
            return HttpResponse::text(
                200,
                "text/html; charset=utf-8",
                &offline_document(&snapshot),
            );
        }
        return HttpResponse::json(200, snapshot);
    }
    if request.method == "POST" && request.target.starts_with("/api/attachments/") {
        let Some(question_id) = request.target.strip_prefix("/api/attachments/") else {
            unreachable!()
        };
        let Some(file_name) = header(&request, "x-file-name") else {
            return HttpResponse::json(400, json!({"error":"X-File-Name is required."}));
        };
        let (Some(question_id), Some(file_name)) = (
            attachments::decode_component(question_id),
            attachments::decode_component(file_name),
        ) else {
            return HttpResponse::json(400, json!({"error":"Attachment names must be UTF-8."}));
        };
        let media_type = header(&request, "content-type").unwrap_or("").trim();
        let Some(generation) =
            header(&request, "x-ask-generation").and_then(|v| v.parse::<u64>().ok())
        else {
            return HttpResponse::json(
                409,
                json!({"error":"A valid X-Ask-Generation header is required."}),
            );
        };
        if request.body.len() > MAX_HTTP_BODY_BYTES {
            return HttpResponse::json(413, json!({"error":"Attachment exceeds upload limit."}));
        }
        let _guard = match lock_submission(&bootstrap.root, &bootstrap.ask_id) {
            Ok(g) => g,
            Err(_) => return HttpResponse::json(409, json!({"error":"submission in progress"})),
        };
        let mut state = match read_state(&bootstrap.root, &bootstrap.ask_id) {
            Ok(s) => s,
            Err(_) => return HttpResponse::json(500, json!({"error":"Ask state is unavailable."})),
        };
        if state["submitted"] == true || state["generation"] != generation {
            return HttpResponse::json(409, json!({"error":"Stale generation or submitted ask."}));
        }
        let metadata = match attachments::store(
            &bootstrap.root,
            &bootstrap.ask_id,
            &bootstrap.contract,
            &question_id,
            &file_name,
            media_type,
            &request.body,
        ) {
            Ok(m) => m,
            Err(e) => return HttpResponse::json(422, json!({"error":e})),
        };
        if !state["attachments"].is_array() {
            state["attachments"] = json!([]);
        }
        state["attachments"]
            .as_array_mut()
            .unwrap()
            .push(metadata.clone());
        // Native clients historically submit at the generation used to stage
        // uploads. Only saving draft answers increments the editable revision.
        if store::save(&bootstrap.root, &state, false, &store::DEFAULT).is_err() {
            if let Some(id) = metadata["attachmentId"].as_str() {
                let _ = fs::remove_file(
                    bootstrap
                        .root
                        .join(&bootstrap.ask_id)
                        .join("attachments")
                        .join(id),
                );
            }
            return HttpResponse::json(
                409,
                json!({"error":"Attachment could not be persisted within the store limits."}),
            );
        }
        return HttpResponse::json(201, metadata);
    }
    if request.method == "GET" && request.target.starts_with("/api/attachments/") {
        let attachment_id = request
            .target
            .strip_prefix("/api/attachments/")
            .unwrap_or_default();
        return match attachments::read(&bootstrap.root, &bootstrap.ask_id, attachment_id) {
            Ok((metadata, bytes)) => HttpResponse::bytes(
                200,
                metadata["mediaType"]
                    .as_str()
                    .unwrap_or("application/octet-stream")
                    .to_owned(),
                bytes,
            ),
            Err(_) => HttpResponse::json(404, json!({"error":"The attachment was not found."})),
        };
    }
    if request.method == "POST" && request.target == "/api/submit" {
        let body: Value = match serde_json::from_slice(&request.body) {
            Ok(value) => value,
            Err(_) => return HttpResponse::json(400, json!({"error":"Invalid JSON."})),
        };
        let Some(expected_generation) = body["expectedGeneration"].as_u64() else {
            return HttpResponse::json(400, json!({"error":"Missing generation."}));
        };
        let operation_id = body
            .get("operationId")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if operation_id.is_empty()
            || operation_id.len() > 128
            || !operation_id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
        {
            return HttpResponse::json(
                400,
                json!({"error":"Submission generation or operationId is invalid."}),
            );
        }
        let Ok(_guard) = lock_submission(&bootstrap.root, &bootstrap.ask_id) else {
            return HttpResponse::json(409, json!({"error":"submission in progress"}));
        };
        let Ok(state) = read_state(&bootstrap.root, &bootstrap.ask_id) else {
            return HttpResponse::json(500, json!({"error":"Ask state is unavailable."}));
        };
        if state["submitted"] == false && state["generation"] != expected_generation {
            return HttpResponse::json(409, json!({"error":"Stale generation."}));
        }
        return match store::submit(
            &bootstrap.root,
            &state,
            expected_generation,
            operation_id,
            &body["answers"],
        ) {
            Ok(receipt) => HttpResponse::json(200, receipt),
            Err(e) => HttpResponse::json(
                if state["submitted"] == true { 409 } else { 422 },
                json!({"error":e.to_string()}),
            ),
        };
    }
    HttpResponse::json(404, json!({"error":"Not found."}))
}

fn constant_time_equal(left: &[u8], right: &[u8]) -> bool {
    let mut difference = left.len() ^ right.len();
    for index in 0..left.len().max(right.len()) {
        difference |= usize::from(
            left.get(index).copied().unwrap_or(0) ^ right.get(index).copied().unwrap_or(0),
        );
    }
    difference == 0
}

fn write_http_response(stream: &mut TcpStream, response: HttpResponse) -> io::Result<()> {
    let reason = match response.status {
        200 => "OK",
        201 => "Created",
        410 => "Gone",
        413 => "Content Too Large",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        409 => "Conflict",
        422 => "Unprocessable Content",
        _ => "Internal Server Error",
    };
    write!(
        stream,
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nCross-Origin-Resource-Policy: same-origin\r\nPermissions-Policy: microphone=(self)\r\nContent-Security-Policy: {}\r\n\r\n",
        response.status,
        reason,
        response.content_type,
        response.body.len(),
        LIVE_CSP
    )?;
    stream.write_all(&response.body)?;
    stream.flush()
}

const LIVE_CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data: file: http: https:; connect-src 'self'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'";
const OFFLINE_CSP: &str = "default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: file:; connect-src 'none'; base-uri 'none'; form-action 'none'";

const INDEX_HTML: &str = r#"<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Loom Ask</title><link rel="stylesheet" href="/style.css"><main><h1>Loom Ask</h1><p id="status">Connecting to the local ask session…</p><form id="ask" hidden></form><button type="button" id="save-copy" hidden>Save offline copy</button></main><script src="/answer-validator.js" defer></script><script src="/app.js" defer></script></html>"#;

const STYLE_CSS: &str = "body{font:16px system-ui,sans-serif;max-width:52rem;margin:2rem auto;padding:0 1rem;color:#1d2733}section{border:1px solid #ccd4dd;border-radius:.5rem;margin:1rem 0;padding:1rem}.rich-text p{line-height:1.5}.rich-text h1,.rich-text h2,.rich-text h3,.rich-text h4,.rich-text h5,.rich-text h6{margin:.8rem 0 .4rem}.rich-text blockquote{margin:.75rem 0;padding:.15rem .8rem;border-left:3px solid #aab8c6;color:#46596b}.rich-text pre{overflow:auto;padding:.75rem;background:#f1f4f7;border-radius:.35rem}.rich-text code{font-family:ui-monospace,monospace}.ask-visual{margin:.8rem 0;max-width:100%;overflow:auto}.ask-visual svg{display:block;width:100%;height:auto;max-height:36rem}.ask-image img{display:block;max-width:100%;max-height:36rem;object-fit:contain}textarea,input,select{display:block;margin:.5rem 0;max-width:100%;min-width:16rem;padding:.5rem}label input[type=checkbox]{display:inline;margin-right:.5rem}button{padding:.6rem 1rem;font-weight:600}#status{padding:.75rem;background:#eef3f8}\n";

const APP_JS: &str = include_str!("ask/app.js");
const VALIDATOR_JS: &str = include_str!("ask/answer-validator.js");

fn offline_document(snapshot: &Value) -> String {
    // Insert serialized data once, outside executable JavaScript. Text in
    // prompts and filenames is never processed as a template or HTML markup.
    let bootstrap = snapshot
        .to_string()
        .replace('&', r"\u0026")
        .replace('<', r"\u003c")
        .replace('>', r"\u003e");
    format!(
        r#"<!doctype html><html lang="en"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="{OFFLINE_CSP}">
<title>Offline Loom Ask</title><style>{STYLE_CSS}</style><main><h1>Offline Loom Ask</h1>
<p id="status">Opening the offline copy…</p><form id="ask" hidden></form></main>
<script type="application/json" id="ask-user-bootstrap">{bootstrap}</script>
<script>{VALIDATOR_JS}</script><script>{APP_JS}</script></html>"#
    )
}

pub(super) fn pending(w: &Value) -> Option<&Value> {
    let entry = &w["activeWaitGroups"][0]["entries"][0];
    let tid = entry["transitionId"].as_str()?;
    (w["nodes"][tid]["stepKind"] == "askUser" && !w["nodes"][tid]["userInput"].is_null())
        .then_some(entry)
}

pub(super) fn workflow_binding(w: &Value, path: &Path) -> super::Result<(Value, Value)> {
    let entry = pending(w).ok_or("workflow has no pending question")?;
    let tid = super::field(entry, "transitionId")?;
    let mut contract = w["nodes"][tid]["userInput"].clone();
    validate_contract(&mut contract)?;
    let mut owner = json!({
        "path":path.canonicalize()?,
        "instanceId":w["instanceId"],
        "runtimeBinding":w["runtimeBinding"],
        "runtimeVersion":w["runtimeVersion"],
        "waitId":entry["waitId"],
        "transitionId":tid,
        "inputDigest":sha256(&serde_json::to_vec(&w["nodes"][tid]["userInput"])?)
    });
    // Omit the key on historical uncorrelated waits so their receipts still match.
    let key = &w["activeWaitGroups"][0]["correlationKey"];
    if !key.is_null() {
        owner["correlationKey"] = json!(key.as_str().ok_or("invalid ask correlation key")?);
    }
    Ok((contract, owner))
}

pub(super) fn start_workflow(w: &Value, path: &Path) -> super::Result<Value> {
    let (_, owner) = workflow_binding(w, path)?;
    let transition = &w["nodes"][super::field(&owner, "transitionId")?];
    validate_workflow_contract(transition)?;
    Ok(launch(transition["userInput"].clone(), owner)?["payload"].take())
}

fn project_answer(kind: &str, answer: &Value) -> Value {
    let value = &answer["value"];
    let attachment = &answer["attachments"][0];
    let Some(text) = answer["freeText"].as_str() else {
        return if attachment.is_null() {
            value.clone()
        } else {
            attachment.clone()
        };
    };
    match kind {
        "multipleChoice" => {
            let mut items = value.as_array().cloned().unwrap_or_default();
            items.push(json!(text));
            Value::Array(items)
        }
        "number" | "boolean" if !value.is_null() => json!({"value":value,"freeText":text}),
        "file" | "audio" if !attachment.is_null() => {
            json!({"attachment":attachment,"freeText":text})
        }
        _ => json!(text),
    }
}

pub(super) fn workflow_result(w: &Value, path: &Path, id: &str) -> super::Result<Value> {
    let (contract, owner) = workflow_binding(w, path)?;
    if pending(w).is_none_or(|e| e["askId"] != id) {
        return Err("wrong question for this wait".into());
    }
    let state = read_state(&store_root(), id)?;
    // read_state has already checked the receipt, answer types and integrity.
    let receipt = &state["receipt"];
    if state["consumerKind"] != 0
        || state["contract"] != contract
        || state["owner"] != owner
        || state["submitted"] != true
        || parse_utc(&receipt["submittedAtUtc"])? >= parse_utc(&state["expiresAtUtc"])?
    {
        return Err("invalid or pending question receipt".into());
    }
    let tid = super::field(&owner, "transitionId")?;
    let input = &w["nodes"][tid]["userInput"];
    let mut payload = json!({});
    let mut answers = receipt["answers"]
        .as_array()
        .ok_or("missing answers")?
        .iter();
    for group in input["questionGroups"]
        .as_array()
        .ok_or("missing question groups")?
    {
        for question in group["questions"].as_array().ok_or("missing questions")? {
            let answer = answers.next().ok_or("missing answer")?;
            if answer["questionId"] != question["id"] {
                return Err("unexpected answer order".into());
            }
            let value = project_answer(super::field(question, "type")?, answer);
            let mut node = &mut payload;
            for part in super::field(question, "contextPath")?.split('.') {
                if part.is_empty() {
                    return Err("invalid answer context path".into());
                }
                node = node
                    .as_object_mut()
                    .ok_or("overlapping answer paths")?
                    .entry(part)
                    .or_insert(json!({}));
            }
            if !node.as_object().is_some_and(Map::is_empty) {
                return Err("overlapping answer paths".into());
            }
            *node = value;
        }
    }
    let mut result = json!({"transition_id":tid,"wait_id":owner["waitId"],"payload":payload});
    if let Some(key) = owner.get("correlationKey") {
        result["correlation_key"] = key.clone();
    }
    Ok(result)
}

pub(super) fn wait_workflow(w: &Value, path: &Path, id: &str, seconds: u64) -> super::Result<()> {
    if pending(w).is_none_or(|e| e["askId"] != id) {
        return Err("wrong question for this wait".into());
    }
    let (_, owner) = workflow_binding(w, path)?;
    let started = std::time::Instant::now();
    loop {
        let state = read_state(&store_root(), id)?;
        if state["owner"] != owner {
            return Err("invalid question owner".into());
        }
        if state["submitted"] == true {
            return Ok(());
        }
        if started.elapsed().as_secs() >= seconds
            || now_seconds() >= parse_utc(&state["expiresAtUtc"])?
        {
            return Err("question wait timed out".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

pub(super) fn lock_submission(root: &Path, ask_id: &str) -> super::Result<File> {
    let path = ask_directory(root, ask_id)?.join("submit.lock");
    let guard = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    guard.try_lock()?;
    Ok(guard)
}
