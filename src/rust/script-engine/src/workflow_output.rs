//! Public workflow output policy. No Lua state, files, or workflow mutation.
//! Both hosts use these rows. Status queries always succeed independently of
//! the reported workflow outcome, and SO may emit progress before its result.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkflowOutput {
    pub cli: &'static str,
    pub mcp: &'static str,
    pub agent_frame: &'static str,
    pub agent_exit: u8,
    pub skill_exit: u8,
}

const ACTIVE: WorkflowOutput = WorkflowOutput {
    cli: "active",
    mcp: "running",
    agent_frame: "progress",
    agent_exit: 0,
    skill_exit: 3,
};
const BLOCKED: WorkflowOutput = WorkflowOutput {
    cli: "blocked",
    mcp: "blocked",
    agent_frame: "boundary",
    agent_exit: 3,
    skill_exit: 3,
};
const FAILED: WorkflowOutput = WorkflowOutput {
    cli: "failed",
    mcp: "failed",
    agent_frame: "error",
    agent_exit: 2,
    skill_exit: 2,
};
const SUCCEEDED: WorkflowOutput = WorkflowOutput {
    cli: "completed",
    mcp: "completed",
    agent_frame: "result",
    agent_exit: 0,
    skill_exit: 0,
};

// Canonical names are from the persisted WorkflowStatus contract, never enum ordinals.
const OUTPUTS: [(&str, WorkflowOutput); 6] = [
    ("drafting", ACTIVE),
    ("readyToStart", ACTIVE),
    ("running", ACTIVE),
    ("waitingExternal", BLOCKED),
    ("failed", FAILED),
    ("succeeded", SUCCEEDED),
];

pub fn project(status: &str) -> Option<WorkflowOutput> {
    match status {
        // Rust's no-eligible-transition state has no pending external wait.
        "blocked" => Some(BLOCKED),
        _ => OUTPUTS.iter().find(|(key, _)| *key == status).map(|x| x.1),
    }
}

/// Materialize the finite policy once for a foreign host. Never pass the
/// workflow, its context, or a pointer to Rust-owned storage across the ABI.
pub fn catalog_v1() -> String {
    let rows: serde_json::Map<_, _> = OUTPUTS
        .iter()
        .map(|(name, row)| {
            let value = serde_json::json!({
                "cli": row.cli,
                "mcp": row.mcp,
                "agentFrame": row.agent_frame,
                "agentExit": row.agent_exit,
                "skillExit": row.skill_exit,
            });
            (name.to_string(), value)
        })
        .collect();
    serde_json::Value::Object(rows).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projection_preserves_transport_and_module_differences() {
        for (state, cli, mcp, frame, ao, so) in [
            ("drafting", "active", "running", "progress", 0, 3),
            ("readyToStart", "active", "running", "progress", 0, 3),
            ("running", "active", "running", "progress", 0, 3),
            ("waitingExternal", "blocked", "blocked", "boundary", 3, 3),
            ("blocked", "blocked", "blocked", "boundary", 3, 3),
            ("succeeded", "completed", "completed", "result", 0, 0),
            ("failed", "failed", "failed", "error", 2, 2),
        ] {
            let row = project(state).unwrap();
            assert_eq!(
                (
                    row.cli,
                    row.mcp,
                    row.agent_frame,
                    row.agent_exit,
                    row.skill_exit
                ),
                (cli, mcp, frame, ao, so)
            );
        }
        assert!(project("unrecognized").is_none());
    }

    #[test]
    fn standalone_projection_is_current() {
        assert!(
            catalog_v1().len() <= 4096,
            "v1 managed buffer capacity exceeded"
        );
        assert_eq!(
            include_str!("../workflow-output.v1.json").trim(),
            catalog_v1(),
            "regenerate the .NET-only snapshot with cargo run --example export_workflow_output"
        );
    }
}
