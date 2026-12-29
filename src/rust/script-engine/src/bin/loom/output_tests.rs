//! Port the public assertions from CliLifecycleFlagsBehaviorTests and
//! SkillOrchestratorCliBehaviorTests without invoking a .NET test runner.
use super::*;

fn workflow(status: &str) -> V {
    json!({
        "instanceId":"instance-test",
        "caseId":"case-test",
        "runId":"run-test",
        "startNodeId":"state.current",
        "currentNodeId":"state.current",
        "endNodeId":"state.current",
        "status":status,
        "version":1,
        "context":{},
        "history":[],
        "activeWaitGroups": if status == "waitingExternal" {
            json!([{"transitionId":"transition.pending","entries":[{"transitionId":"transition.pending","waitId":"wait-1","completed":false}]}])
        } else { json!([]) },
        "fanoutCancellationSignals":[{
            "signalId":"instance-test:wait-loser",
            "instanceId":"instance-test",
            "concurrencyGroupId":"group-test",
            "transitionId":"transition.loser",
            "waitId":"wait-loser",
            "cancelRequested":true,
            "lateResultsIgnored":true,
            "reason":"fanout_completed",
            "requestedAtUtc":"2026-01-01T00:00:00Z"
        }],
        "nodes":{
            "state.current":{
                "$kind":"state","id":"state.current","name":"Current","groups":[]
            },
            "transition.pending":{
                "$kind":"command","id":"transition.pending","stepKind":"toolCall"
            }
        }
    })
}

fn frame_payload(response: &V) -> &V {
    &response["frames"][0]["payload"]
}

#[test]
fn status_output_projects_cli_status_flags_paths_and_fanout_for_so_and_ao() {
    let path = env::temp_dir().join("loom-output-status.json");
    for module in ["skill", "agent"] {
        for (state, expected) in [
            ("running", "active"),
            ("waitingExternal", "blocked"),
            ("succeeded", "completed"),
            ("failed", "failed"),
        ] {
            let w = workflow(state);
            let response = cli::output(&w, module, "status", &path, None).unwrap();
            assert_eq!(response["exit"], 0, "{module} status for {state}");
            let payload = frame_payload(&response);
            assert_eq!(payload["status"], expected);
            assert_eq!(payload["workflow_file"], path.to_string_lossy().as_ref());
            assert_eq!(
                payload["event_log_file"],
                format!("{}.events.jsonl", path.display())
            );
            assert_eq!(payload["instance_id"], "instance-test");
            assert_eq!(payload["current_node_id"], "state.current");
            assert_eq!(
                payload["fanout_cancellation_signals"][0]["cancellationRequested"],
                true
            );
            assert!(
                payload["fanout_cancellation_signals"][0]
                    .get("cancelRequested")
                    .is_none()
            );
            if module == "skill" {
                assert_eq!(payload["case_id"], "case-test");
                assert_eq!(payload["run_id"], "run-test");
                assert_eq!(payload["can_resume"], state == "waitingExternal");
                assert_eq!(
                    payload["fresh_instance_required"],
                    state == "failed" || state == "succeeded"
                );
            }
        }
    }
}

#[test]
fn agent_cli_run_status_projection_uses_expected_exit_and_frame_kind() {
    let path = env::temp_dir().join("loom-output-agent.json");
    for (state, expected_status, expected_exit, expected_kind) in [
        ("running", "active", 0, "progress"),
        ("waitingExternal", "blocked", 3, "boundary"),
        ("succeeded", "completed", 0, "result"),
        ("failed", "failed", 2, "error"),
    ] {
        let w = workflow(state);
        let response = cli::output(&w, "agent", "run", &path, None).unwrap();
        assert_eq!(response["exit"], expected_exit);
        assert_eq!(response["frames"][0]["type"], expected_kind);
        let payload = frame_payload(&response);
        assert_eq!(payload["status"], expected_status);
        assert_eq!(payload["workflow_file"], path.to_string_lossy().as_ref());
        assert_eq!(
            payload["event_log_file"],
            format!("{}.events.jsonl", path.display())
        );
        if state == "failed" {
            assert_eq!(payload["diagnostic"]["code"], "COMMAND_FAILED");
        }
    }
}

#[test]
fn mcp_execution_result_projects_status_identity_and_canonical_paths_for_ao_and_so() {
    // This projection canonicalizes the path without reading or writing it.
    let file = env::current_exe().unwrap();
    let canonical = file.canonicalize().unwrap();
    for module in ["agent", "skill"] {
        for (state, expected) in [
            ("running", "running"),
            ("waitingExternal", "blocked"),
            ("succeeded", "completed"),
            ("failed", "failed"),
        ] {
            let w = workflow(state);
            let result =
                mcp::execution_result(module, &w, file.to_str().unwrap(), "op-test").unwrap();
            assert_eq!(result["operation_id"], "op-test");
            assert_eq!(result["status"], expected);
            assert_eq!(
                result["workflow_file"],
                canonical.to_string_lossy().as_ref()
            );
            assert_eq!(
                result["event_log_file"],
                format!("{}.events.jsonl", canonical.display())
            );
            assert_eq!(result["instance_id"], "instance-test");
            assert_eq!(result["current_node_id"], "state.current");
            assert_eq!(result["required_inputs"], json!([]));
        }
    }
}
