use serde_json::{Value, json};
use std::path::Path;

use super::Result;

/// Validate an offline AskUser submission, persist its receipt, and return the
/// ordinary workflow resume envelope. The workflow file itself is not changed.
pub fn resume(w: &Value, path: &Path, submission: &Value) -> Result<Value> {
    if submission["schemaVersion"].as_u64() != Some(1) {
        return Err("offline AskUser submission schemaVersion must be 1".into());
    }
    let ask_id = super::field(submission, "askId")?;
    let operation_id = super::field(submission, "operationId")?;
    if operation_id.len() > 128
        || !operation_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
    {
        return Err("offline AskUser operationId is invalid".into());
    }
    let expected_generation = submission["expectedGeneration"]
        .as_u64()
        .ok_or("offline AskUser expectedGeneration must be a non-negative integer")?;
    let answers = submission
        .get("answers")
        .ok_or("offline AskUser submission is missing answers")?;
    if !answers.is_object() {
        return Err("offline AskUser answers must be an object keyed by question id".into());
    }

    let entry = super::ask::pending(w).ok_or("workflow has no pending AskUser wait")?;
    if entry["askId"].as_str() != Some(ask_id) {
        return Err("offline AskUser submission does not match the pending wait".into());
    }
    let (contract, owner) = super::ask::workflow_binding(w, path)?;
    let root = super::ask::store_root();
    let _guard = super::ask::lock_submission(&root, ask_id)?;
    let mut state = super::ask::read_state(&root, ask_id)?;
    if state["consumerKind"] != 0
        || state["owner"] != owner
        || state["contract"] != contract
        || state["askId"].as_str() != Some(ask_id)
    {
        return Err("offline AskUser submission does not match the workflow-owned session".into());
    }

    let normalized =
        super::ask::validate_answers_with_attachments(&contract, answers, &state["attachments"])?;
    for item in normalized
        .iter()
        .flat_map(|answer| answer["attachments"].as_array().into_iter().flatten())
    {
        super::ask::attachments::verify_file(&root, ask_id, item)?;
    }
    let request_hash = super::ask::sha256(&serde_json::to_vec(&normalized)?);
    if state["submitted"] == true {
        let receipt = &state["receipt"];
        if expected_generation != 0
            || state["generation"] != 1
            || receipt["operationId"] != operation_id
            || receipt["requestHash"] != request_hash
            || receipt["answers"].as_array() != Some(&normalized)
        {
            return Err("offline AskUser submission conflicts with its persisted receipt".into());
        }
        return super::ask::workflow_result(w, path, ask_id);
    }

    if state["submitted"] != false
        || state["generation"].as_u64() != Some(expected_generation)
        || expected_generation != 0
    {
        return Err("offline AskUser expectedGeneration is stale".into());
    }
    let submitted_at = super::ask::now_seconds();
    if submitted_at >= super::ask::parse_utc(&state["expiresAtUtc"])? {
        return Err("offline AskUser session has expired".into());
    }
    let mut receipt = json!({
        "schemaVersion":1,
        "askId":ask_id,
        "owner":owner,
        "previousGeneration":expected_generation,
        "generation":expected_generation + 1,
        "operationId":operation_id,
        "requestHash":request_hash,
        "submittedAtUtc":super::ask::utc_text(submitted_at),
        "answers":normalized,
        "integrityHash":"",
        "consumerKind":0
    });
    let integrity_hash = super::ask::sha256(&serde_json::to_vec(&receipt)?);
    receipt["integrityHash"] = json!(integrity_hash);
    state["submitted"] = json!(true);
    state["generation"] = json!(expected_generation + 1);
    state["answers"] = receipt["answers"].clone();
    state["receipt"] = receipt;
    let state_path = super::ask::state_path(&root, ask_id)?;
    super::ask::write_private_atomic(&state_path, &state)?;
    super::ask::workflow_result(w, path, ask_id)
}
