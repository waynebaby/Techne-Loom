use super::*;
use crate::governance::tests::governed;

#[test]
fn servers_require_two_step_handshake_and_list_only_own_tools() {
    for (module, prefix) in [("agent", "ao_"), ("skill", "so_")] {
        let (mut started, mut ready) = (false, false);
        let mut dispatch = |msg: Value| handle_request(module, &msg, &mut started, &mut ready);
        let list = json!({"jsonrpc":"2.0","id":7,"method":"tools/list"});
        let mut init = json!({"jsonrpc":"2.0","method":"initialize","params":{"protocolVersion":PROTOCOL_VERSION,"capabilities":{},"clientInfo":{}}});
        let done = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
        assert!(dispatch(init.clone()).is_none());
        assert!(dispatch(done.clone()).is_none());
        assert_eq!(dispatch(list.clone()).unwrap()["error"]["code"], -32002);
        init["id"] = json!("init");
        assert_eq!(
            dispatch(init.clone()).unwrap()["result"]["serverInfo"]["version"],
            crate::VERSION
        );
        assert_eq!(dispatch(init).unwrap()["error"]["code"], -32600);
        assert_eq!(dispatch(list.clone()).unwrap()["error"]["code"], -32002);
        assert!(dispatch(done).is_none());
        let response = dispatch(list).unwrap();
        let tools = response["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 8);
        for suffix in [
            "capture_guide",
            "inspect_workflow_fragment",
            "inspect_workflow_events",
            "list_workflow_artifacts",
            "get_workflow_status",
            "compile_workflow",
            "run_workflow",
            "resume_workflow",
        ] {
            assert!(
                tools
                    .iter()
                    .any(|t| t["name"] == format!("{prefix}{suffix}"))
            );
        }
    }
}

#[test]
fn malformed_initialize_and_request_ids_never_grant_access() {
    let (mut a, mut b) = (false, false);
    for (method, code) in [
        ("initialize", -32602),
        ("notifications/cancelled", -32600),
        ("notifications/initialized", -32600),
        ("tools/call", -32002),
    ] {
        let request = json!({"id":1,"method":method,"jsonrpc":"2.0","params":{}});
        assert_eq!(
            handle_request("agent", &request, &mut a, &mut b).unwrap()["error"]["code"],
            code
        );
        assert!(!a && !b);
    }
    for id in [json!(true), json!([]), json!({})] {
        let request = json!({"id":id,"method":"ping","jsonrpc":"2.0"});
        assert_eq!(
            handle_request("skill", &request, &mut a, &mut b).unwrap()["error"]["code"],
            -32600
        );
    }
}
fn tool(suffix: &str) -> Value {
    tool_definitions("skill")
        .into_iter()
        .find(|t| t["name"] == format!("so_{suffix}"))
        .unwrap()
}
#[test]
fn operation_identifiers_and_inline_payloads_are_bounded_and_redacted() {
    let schema = &tool("capture_guide")["inputSchema"];
    for id in [
        "../outside",
        "C:/outside",
        "operation/id",
        "/absolute/path",
        "operation\nid",
        "",
        "a b",
        &"x".repeat(129),
    ] {
        assert!(validate_tool_arguments(&json!({"operation_id":id}), schema).is_err());
    }
    assert!(validate_tool_arguments(&json!({"operation_id":"x".repeat(128)}), schema).is_ok());
    for suffix in [
        "inspect_workflow_fragment",
        "run_workflow",
        "resume_workflow",
        "compile_workflow",
    ] {
        let tool = tool(suffix);
        for input in ["  {\"secret\":\"value\"}", " [\"secret\"]"] {
            let result = call_tool(
                "skill",
                tool["name"].as_str().unwrap(),
                &json!({"operation_id":"ok","workflow_file":input}),
                &tool,
            );
            assert_eq!(result["isError"], true);
            assert!(result.to_string().contains("file path only"));
            assert!(!result.to_string().contains("secret"));
        }
    }
}

#[test]
fn resume_schema_accepts_exactly_one_real_source() {
    let schema = &tool("resume_workflow")["inputSchema"];
    let path = std::env::current_exe().unwrap();
    assert_eq!(schema["oneOf"].as_array().unwrap().len(), 3);
    assert_eq!(schema["properties"]["wait_for_ask"]["type"], "boolean");
    assert_eq!(
        schema["properties"]["wait_timeout_seconds"]["type"],
        "integer"
    );
    for key in ["ask_id", "result_file", "offline_submission_file"] {
        assert!(
            schema["oneOf"]
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["required"][0] == key)
        );
        let mut args = json!({"operation_id":"test","workflow_file":path,key:path});
        validate_tool_arguments(&args, schema).unwrap();
        for other in ["ask_id", "result_file", "offline_submission_file"] {
            if other != key {
                args[other] = json!("");
                assert!(validate_tool_arguments(&args, schema).is_err());
                args[other] = json!(path);
                assert!(validate_tool_arguments(&args, schema).is_err());
                args.as_object_mut().unwrap().remove(other);
            }
        }
        args["wait_timeout_seconds"] = json!(0);
        assert!(validate_tool_arguments(&args, schema).is_err());
        args["wait_for_ask"] = json!(true);
        assert_eq!(
            validate_tool_arguments(&args, schema).is_ok(),
            key == "ask_id"
        );
    }
}

#[test]
fn returns_newest_event_and_count_truncation() {
    let tail = event_tail(
        &[
            json!({"current_node_id":"first"}),
            json!({"current_node_id":"second"}),
        ],
        1,
        1024,
    )
    .unwrap();
    assert_eq!(tail["events"], json!([{"current_node_id":"second"}]));
    assert_eq!(tail["truncated"], true);
    assert_eq!(tail["truncationReason"], "max_events");
    assert!(tail["returnedBytes"].as_u64().unwrap() <= 1024);
}
#[test]
fn oversized_event_cannot_leak_or_be_skipped() {
    let tail = event_tail(&[json!(1), json!("文".repeat(600))], 4, 128).unwrap();
    assert_eq!(tail["events"], json!([]));
    assert_eq!(tail["truncated"], true);
    assert_eq!(tail["truncationReason"], "max_bytes");
    assert_eq!(tail["returnedBytes"], 0);
    assert!(tail.to_string().len() <= 128);
}
#[test]
fn byte_budget_includes_envelope_and_utf8() {
    let events = [json!("文".repeat(20)), json!("文".repeat(10))];
    let tail = event_tail(&events, 10, 150).unwrap();
    assert_eq!(tail["events"], json!([events[1]]));
    assert_eq!(tail["returnedBytes"], 32);
    assert!(tail.to_string().len() <= 150);
}
#[test]
fn empty_and_exact_event_windows_remain_untruncated() {
    for events in [&[][..], &[json!(1), json!(2)][..]] {
        let tail = event_tail(events, 2, 128).unwrap();
        assert_eq!(tail["events"], json!(events));
        assert_eq!(tail["truncated"], false);
    }
}
#[test]
fn external_workflow_summary_and_canonical_artifacts_do_not_expose_context() {
    let root = std::env::temp_dir().join(format!("loom-inspect-mcp-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("workflow.json");
    let mut workflow = governed();
    workflow["context"] = json!({"secret":"large-context-value"});
    workflow["executionEvents"] = json!([{"event":"created"}]);
    std::fs::write(&path, workflow.to_string()).unwrap();
    std::fs::write(root.join("workflow.json.events.jsonl"), "{}\n").unwrap();
    std::fs::write(root.join("unrelated"), "ignored").unwrap();
    let args = json!({"workflow_file":path});
    let read = |tool| inspect("skill", tool, args.as_object().unwrap()).unwrap();
    let summary = read("so_inspect_workflow_fragment");
    assert_eq!(summary["instanceId"], "test");
    assert_eq!(summary["contextKeys"], json!(["secret"]));
    assert!(!summary.to_string().contains("large-context-value"));
    assert_eq!(
        read("so_inspect_workflow_events")["events"],
        workflow["executionEvents"]
    );
    let list = read("so_list_workflow_artifacts");
    assert_eq!(list["artifacts"].as_array().unwrap().len(), 3);
    for (i, (kind, suffix, exists)) in [
        ("workflow", "", true),
        ("events", ".events.jsonl", true),
        ("operations", ".operations.jsonl", false),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            list["artifacts"][i],
            json!({"kind":kind,"exists":exists,"path":root.canonicalize().unwrap().join(format!("workflow.json{suffix}"))})
        );
    }
    std::fs::remove_dir_all(root).unwrap();
}
