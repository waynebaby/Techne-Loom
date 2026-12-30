use serde_json::Value;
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
    let state = super::ask::read_state(&root, ask_id)?;
    if state["consumerKind"] != 0
        || state["owner"] != owner
        || state["contract"] != contract
        || state["askId"].as_str() != Some(ask_id)
    {
        return Err("offline AskUser submission does not match the workflow-owned session".into());
    }

    super::ask::store::submit(&root, &state, expected_generation, operation_id, answers)?;
    super::ask::workflow_result(w, path, ask_id)
}
