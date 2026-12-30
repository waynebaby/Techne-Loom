use serde_json::{Map, Value, json};
use std::io::{self, BufRead, Write};

const PROTOCOL_VERSION: &str = "2025-06-18";

fn tool_definitions(module: &str) -> Vec<Value> {
    let prefix = if module == "agent" { "ao" } else { "so" };
    let workflow_schema = || {
        json!({
            "type":"object",
            "properties":{
                "operation_id":{"type":"string","description":"Unique id for this MCP operation."},
                "workflow_file":{"type":"string","description":"Existing workflow instance file path."}
            },
            "required":["operation_id","workflow_file"],"additionalProperties":false
        })
    };
    let resume_schema = json!({
        "type":"object",
        "properties":{
            "operation_id":{"type":"string","description":"Unique id for this MCP invocation; result-file resumes also use it for workflow replay."},
            "workflow_file":{"type":"string","description":"Existing workflow instance file path."},
            "result_file":{"type":"string","description":"Existing structured result envelope file path."},
            "ask_id":{"type":"string","description":"ID of a submitted AskUser receipt in the local ask store."},
            "wait_for_ask":{"type":"boolean","description":"Wait for this ask_id to be submitted before resuming; does not hold the workflow file lock while waiting."},
            "wait_timeout_seconds":{"type":"integer","minimum":0,"description":"Initial wait duration before periodic receipt checks; requires wait_for_ask."},
            "offline_submission_file":{"type":"string","description":"Existing versioned offline AskUser submission JSON file path."}
        },
        "required":["operation_id","workflow_file"],
        "oneOf":[{"required":["result_file"]},{"required":["ask_id"]},{"required":["offline_submission_file"]}],
        "additionalProperties":false
    });
    let mut fragment = workflow_schema();
    fragment["properties"]["json_pointer"] =
        json!({"type":"string","description":"Optional RFC 6901 JSON Pointer."});
    for (key, minimum) in [
        ("max_bytes", 128),
        ("max_array_items", 1),
        ("max_object_properties", 1),
        ("max_depth", 1),
    ] {
        fragment["properties"][key] = json!({"type":"integer","minimum":minimum});
    }
    let mut events = workflow_schema();
    events["properties"]["max_bytes"] = json!({"type":"integer","minimum":128});
    events["properties"]["max_events"] = json!({"type":"integer","minimum":1});
    let mut run = workflow_schema();
    run["properties"]["context_file"] =
        json!({"type":"string","description":"Optional existing JSON context file path."});
    let compile = json!({"type":"object","properties":{"operation_id":{"type":"string"},"workflow_file":{"type":"string"},"audit_output":{"type":"string"}},"required":["operation_id","workflow_file"],"additionalProperties":false});
    vec![
        json!({"name":format!("{prefix}_capture_guide"),"description":"Capture the current self-contained apphost's fresh, version-matched guide surface.","inputSchema":{"type":"object","properties":{"operation_id":{"type":"string"}},"required":["operation_id"],"additionalProperties":false}}),
        json!({"name":format!("{prefix}_inspect_workflow_fragment"),"description":"Return a bounded workflow summary or JSON Pointer fragment. Full workflow values are never returned by default.","inputSchema":fragment}),
        json!({"name":format!("{prefix}_inspect_workflow_events"),"description":"Return a bounded tail of the workflow event sidecar without returning the full event log.","inputSchema":events}),
        json!({"name":format!("{prefix}_list_workflow_artifacts"),"description":"Return the canonical workflow and known event-sidecar artifact manifest without reading full workflow values.","inputSchema":workflow_schema()}),
        json!({"name":format!("{prefix}_run_workflow"),"description":"Run a disk-backed workflow until it completes or reaches a required external result boundary.","inputSchema":run}),
        json!({"name":format!("{prefix}_resume_workflow"),"description":"Resume a workflow from exactly one external result, stored AskUser receipt, or offline AskUser submission. The MCP operation_id identifies this call; receipt-based resumes use their persisted workflow operation id.","inputSchema":resume_schema}),
        json!({"name":format!("{prefix}_get_workflow_status"),"description":"Return the current status projection for a disk-backed workflow without reading or returning its full contents.","inputSchema":workflow_schema()}),
        json!({"name":format!("{prefix}_compile_workflow"),"description":format!("Validate one disk-backed {} workflow and return structured compile feedback.",if module=="agent" {"AO"} else {"SO"}),"inputSchema":compile}),
    ]
}

fn error_response(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}

fn request_error(has_id: bool, id: Value, code: i64, message: &str) -> Option<Value> {
    has_id.then(|| error_response(id, code, message))
}

fn valid_id(id: &Value) -> bool {
    id.is_null() || id.is_string() || id.is_number()
}

fn string_field<'a>(object: &'a Map<String, Value>, name: &str) -> Option<&'a str> {
    object
        .get(name)
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
}

fn validate_optional_path(
    object: &Map<String, Value>,
    name: &str,
    must_exist: bool,
) -> Result<(), &'static str> {
    let Some(value) = object.get(name) else {
        return Ok(());
    };
    let path = value
        .as_str()
        .ok_or("file path argument must be a string")?;
    if path.trim().is_empty() {
        return Err("path cannot be blank");
    }
    if path.trim_start().starts_with('{') || path.trim_start().starts_with('[') {
        return Err("file path arguments accept paths only; inline JSON is not supported");
    }
    if must_exist && !std::path::Path::new(path).is_file() {
        return Err("requested input file was not found");
    }
    Ok(())
}

fn validate_tool_arguments<'a>(
    arguments: &'a Value,
    schema: &Value,
) -> Result<&'a Map<String, Value>, &'static str> {
    let object = arguments
        .as_object()
        .ok_or("tools/call arguments must be an object")?;
    let properties = schema["properties"].as_object().unwrap();
    for (key, value) in object {
        let spec = properties.get(key).ok_or("unsupported argument")?;
        match spec["type"].as_str() {
            Some("integer")
                if value
                    .as_u64()
                    .is_some_and(|n| n >= spec["minimum"].as_u64().unwrap_or(0)) => {}
            Some("string") if value.is_string() => (),
            Some("boolean") if value.is_boolean() => (),
            _ => return Err("invalid argument type or range"),
        }
    }
    for key in schema["required"].as_array().unwrap() {
        string_field(object, key.as_str().unwrap()).ok_or("missing required field")?;
    }
    let operation_id = string_field(object, "operation_id").ok_or("operation_id is required")?;
    if !techne_loom_script_engine::journal::valid_operation(operation_id) {
        return Err("operation_id must be 1-128 ASCII letters, digits, '.', '_' or '-'");
    }
    if !properties.contains_key("workflow_file") {
        return Ok(object);
    }
    let workflow_file = string_field(object, "workflow_file").ok_or("workflow_file is required")?;
    if workflow_file.trim_start().starts_with('{') || workflow_file.trim_start().starts_with('[') {
        return Err(
            "The 'workflow_file' argument accepts a file path only; inline JSON is not supported.",
        );
    }
    if !std::path::Path::new(workflow_file).is_file() {
        return Err("workflow_file was not found");
    }
    if let Some(result_file) = object.get("result_file") {
        let path = result_file
            .as_str()
            .filter(|value| !value.trim().is_empty())
            .ok_or("result_file must be a non-empty path")?;
        if path.trim_start().starts_with('{') || path.trim_start().starts_with('[') {
            return Err("result_file accepts a file path only; inline JSON is not supported");
        }
        if !std::path::Path::new(path).is_file() {
            return Err("result_file was not found");
        }
    }
    if properties.contains_key("ask_id") {
        let has_result_file = object.contains_key("result_file");
        let has_ask_id = object.contains_key("ask_id");
        validate_optional_path(object, "offline_submission_file", true)?;
        if [
            has_result_file,
            has_ask_id,
            object.contains_key("offline_submission_file"),
        ]
        .into_iter()
        .filter(|v| *v)
        .count()
            != 1
        {
            return Err("Provide exactly one of result_file, ask_id, or offline_submission_file.");
        }
        if has_ask_id && string_field(object, "ask_id").is_none() {
            return Err("ask_id must be a non-empty string");
        }
        let wait_for_ask = object
            .get("wait_for_ask")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if wait_for_ask && !has_ask_id {
            return Err("wait_for_ask requires ask_id");
        }
        if object.contains_key("wait_timeout_seconds") && !wait_for_ask {
            return Err("wait_timeout_seconds requires wait_for_ask");
        }
    }
    validate_optional_path(object, "context_file", true)?;
    validate_optional_path(object, "audit_output", false)?;
    Ok(object)
}

fn call_tool(module: &str, name: &str, arguments: &Value, tool: &Value) -> Value {
    let prefix = if module == "agent" { "ao" } else { "so" };
    let is_resume = name == format!("{prefix}_resume_workflow");
    let object = match validate_tool_arguments(arguments, &tool["inputSchema"]) {
        Ok(object) => object,
        Err(message) => return json!({"content":[{"type":"text","text":message}],"isError":true}),
    };
    let mut command = vec![module.to_owned()];
    let action = if name == format!("{prefix}_compile_workflow") {
        "compile"
    } else if name == format!("{prefix}_run_workflow") {
        "run"
    } else if is_resume {
        "resume"
    } else {
        "status"
    };
    command.push(action.to_owned());
    if action == "compile" || action == "run" || action == "resume" || action == "status" {
        command.push("--operation-id".to_owned());
        command.push(object["operation_id"].as_str().unwrap().to_owned());
    }
    command.push("--workflow-file".to_owned());
    if let Some(path) = string_field(object, "workflow_file") {
        command.push(path.to_owned());
    }
    if is_resume {
        if let Some(ask_id) = string_field(object, "ask_id") {
            command.push("--ask-id".to_owned());
            command.push(ask_id.to_owned());
            if let Some(wait_for_ask) = object.get("wait_for_ask").and_then(Value::as_bool) {
                command.push("--wait-for-ask".to_owned());
                command.push(wait_for_ask.to_string());
            }
            if let Some(seconds) = object.get("wait_timeout_seconds").and_then(Value::as_u64) {
                command.push("--wait-timeout-seconds".to_owned());
                command.push(seconds.to_string());
            }
        } else if let Some(path) = string_field(object, "offline_submission_file") {
            command.push("--offline-submission-file".to_owned());
            command.push(path.to_owned());
        } else {
            command.push("--result-file".to_owned());
            command.push(object["result_file"].as_str().unwrap().to_owned());
        }
    }
    if action == "run"
        && let Some(path) = string_field(object, "context_file")
    {
        command.push("--context-file".to_owned());
        command.push(path.to_owned());
    }
    if action == "compile"
        && let Some(path) = string_field(object, "audit_output")
    {
        command.push("--audit-output".to_owned());
        command.push(path.to_owned());
    }
    let outcome = if name.ends_with("_capture_guide") {
        super::run(&["--guide".to_owned()])
    } else if name.contains("_inspect_") || name.ends_with("_list_workflow_artifacts") {
        inspect(module, name, object)
    } else {
        super::run(&command)
    };
    match outcome {
        Ok(result) => json!({"content":[{"type":"text","text":result.to_string()}]}),
        Err(error) => json!({"content":[{"type":"text","text":error.to_string()}],"isError":true}),
    }
}

pub(super) fn execution_result(
    module: &str,
    workflow: &Value,
    workflow_file: &str,
    operation_id: &str,
) -> super::Result<Value> {
    let state = match workflow["status"].as_str() {
        Some("completed") => "succeeded",
        Some(state) => state,
        None => return Err("missing workflow status".into()),
    };
    let status = techne_loom_script_engine::workflow_output::project(state)
        .ok_or("invalid workflow status")?
        .mcp;
    let metadata = super::handoff::metadata(workflow, module)?;
    let pending = super::cli::pending_waits(workflow);
    let pending_kind = metadata["pending_step_kind"].as_str().map(|kind| {
        let mut chars = kind.chars();
        chars
            .next()
            .map(|first| first.to_ascii_uppercase().to_string() + chars.as_str())
            .unwrap_or_default()
    });
    let canonical = std::fs::canonicalize(workflow_file)?;
    let event_log_file = format!("{}.events.jsonl", canonical.display());
    let mut result = json!({
        "operation_id": operation_id,
        "status": status,
        "workflow_file": canonical,
        "event_log_file": event_log_file,
        "instance_id": workflow.get("instanceId").cloned().unwrap_or(Value::Null),
        "current_node_id": workflow.get("currentNodeId").cloned().unwrap_or(Value::Null),
        "pending_step_kind": pending_kind,
        "pending_transition_id": metadata["pending_transition_id"],
        "transition_id": metadata["pending_transition_id"],
        "wait_id": pending.first().and_then(|item| item.get("wait_id")),
        "pending_waits": pending,
        "result_file": Value::Null,
        "required_inputs": metadata["required_inputs"],
        "next_node_id": workflow.get("currentNodeId").cloned().unwrap_or(Value::Null),
        "error_message": if state == "failed" { workflow["lastError"].clone() } else { Value::Null },
        "ask_user_endpoints": json!([]),
    });
    if result["pending_step_kind"] == "AskUser" && metadata["skill_hint"].is_string() {
        result["skill_hint"] = metadata["skill_hint"].clone();
    }
    Ok(result)
}

fn handle_request(
    module: &str,
    request: &Value,
    initialize_started: &mut bool,
    initialized: &mut bool,
) -> Option<Value> {
    let Some(object) = request.as_object() else {
        return Some(error_response(
            Value::Null,
            -32600,
            "Request must be a JSON object.",
        ));
    };
    let has_id = object.contains_key("id");
    let id = object.get("id").cloned().unwrap_or(Value::Null);
    if has_id && !valid_id(&id) {
        return Some(error_response(
            Value::Null,
            -32600,
            "Request id must be a string, number, or null.",
        ));
    }
    let response_id = if has_id { id.clone() } else { Value::Null };
    let is_notification = !has_id;
    if object.get("jsonrpc").and_then(Value::as_str) != Some("2.0")
        || object.get("method").and_then(Value::as_str).is_none()
    {
        return Some(error_response(
            response_id,
            -32600,
            "Request must use JSON-RPC 2.0 and include a method.",
        ));
    }
    let method = object["method"].as_str().unwrap();
    let params = object.get("params").unwrap_or(&Value::Null);
    let response = match method {
        "initialize" => {
            if is_notification {
                return None;
            }
            if *initialize_started {
                return Some(error_response(
                    id,
                    -32600,
                    "The MCP session has already received initialize.",
                ));
            }
            let Some(parameters) = params.as_object() else {
                return Some(error_response(
                    id,
                    -32602,
                    "initialize params must be an object.",
                ));
            };
            if string_field(parameters, "protocolVersion").is_none()
                || !parameters.get("capabilities").is_some_and(Value::is_object)
                || !parameters.get("clientInfo").is_some_and(Value::is_object)
            {
                return Some(error_response(
                    id,
                    -32602,
                    "initialize requires protocolVersion, object capabilities, and object clientInfo.",
                ));
            }
            *initialize_started = true;
            let requested = parameters["protocolVersion"].as_str().unwrap();
            let protocol = if requested == PROTOCOL_VERSION {
                requested
            } else {
                PROTOCOL_VERSION
            };
            let product = if module == "agent" { "ao" } else { "so" };
            json!({"protocolVersion":protocol,"capabilities":{"tools":{}},"serverInfo":{"name":format!("loom-{product}-{}", super::VERSION),"version":super::VERSION},"instructions":"Use fragment inspection by default. Workflow files and result files are path-only inputs."})
        }
        "notifications/initialized" => {
            if has_id {
                return Some(error_response(
                    id,
                    -32600,
                    "notifications/initialized must be sent without an id.",
                ));
            }
            if *initialize_started {
                *initialized = true;
            }
            return None;
        }
        "notifications/cancelled" => {
            if has_id {
                return Some(error_response(
                    id,
                    -32600,
                    "notifications/cancelled must be sent without an id.",
                ));
            }
            return None;
        }
        "ping" => json!({}),
        "tools/list" => {
            if !*initialized {
                return request_error(
                    has_id,
                    response_id,
                    -32002,
                    "The MCP session must receive notifications/initialized before listing tools.",
                );
            }
            json!({"tools":tool_definitions(module)})
        }
        "tools/call" => {
            if !*initialized {
                return request_error(
                    has_id,
                    response_id,
                    -32002,
                    "The MCP session must receive notifications/initialized before calling tools.",
                );
            }
            let Some(parameters) = params.as_object() else {
                return request_error(
                    has_id,
                    response_id,
                    -32602,
                    "tools/call params must be an object.",
                );
            };
            let Some(name) = string_field(parameters, "name") else {
                return request_error(
                    has_id,
                    response_id,
                    -32602,
                    "tools/call requires a tool name.",
                );
            };
            let Some(arguments) = parameters.get("arguments") else {
                return request_error(
                    has_id,
                    response_id,
                    -32602,
                    "tools/call arguments must be an object.",
                );
            };
            if !arguments.is_object() {
                return request_error(
                    has_id,
                    response_id,
                    -32602,
                    "tools/call arguments must be an object.",
                );
            }
            let Some(tool) = tool_definitions(module)
                .into_iter()
                .find(|t| t["name"] == name)
            else {
                return request_error(
                    has_id,
                    response_id,
                    -32602,
                    &format!("Tool '{name}' was not found."),
                );
            };
            call_tool(module, name, arguments, &tool)
        }
        _ => {
            return request_error(
                has_id,
                response_id,
                -32601,
                &format!("Method '{method}' was not found."),
            );
        }
    };
    if is_notification {
        None
    } else {
        Some(json!({"jsonrpc":"2.0","id":id,"result":response}))
    }
}

pub fn serve(module: &str) -> super::Result<()> {
    if !matches!(module, "agent" | "skill") {
        return Err(format!("unsupported MCP module: {module}").into());
    }
    let stdin = io::stdin();
    let mut stdout = io::stdout().lock();
    let mut initialize_started = false;
    let mut initialized = false;
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<Value>(&line) {
            Ok(request) => {
                handle_request(module, &request, &mut initialize_started, &mut initialized)
            }
            Err(_) => Some(error_response(Value::Null, -32700, "Invalid JSON.")),
        };
        if let Some(response) = response {
            serde_json::to_writer(&mut stdout, &response)?;
            stdout.write_all(b"\n")?;
            stdout.flush()?;
        }
    }
    Ok(())
}

fn inspect(module: &str, name: &str, args: &Map<String, Value>) -> super::Result<Value> {
    let path = string_field(args, "workflow_file").ok_or("missing path")?;
    let workflow = super::read(path)?;
    super::workflow::validate(
        &workflow,
        if module == "agent" {
            "rust-ao"
        } else {
            "rust-so"
        },
    )?;
    let limit = |key: &str, default: u64, max: u64| {
        args.get(key)
            .and_then(Value::as_u64)
            .unwrap_or(default)
            .min(max) as usize
    };
    let max_bytes = limit("max_bytes", 8192, 65536);
    let output = if name.ends_with("_list_workflow_artifacts") {
        artifacts(path, &workflow)?
    } else if name.ends_with("_inspect_workflow_events") {
        let events = workflow
            .get("executionEvents")
            .unwrap_or(&workflow["history"])
            .as_array()
            .ok_or("missing event history")?;
        event_tail(events, limit("max_events", 16, 256), max_bytes)?
    } else if let Some(pointer) = args.get("json_pointer").and_then(Value::as_str) {
        if pointer
            .split('~')
            .skip(1)
            .any(|s| !s.starts_with(['0', '1']))
        {
            return Err("invalid JSON pointer".into());
        }
        let value = workflow.pointer(pointer).ok_or("unknown JSON pointer")?;
        let mut remaining = 1024;
        bounded(
            value,
            limit("max_depth", 4, 16),
            limit("max_array_items", 16, 256),
            limit("max_object_properties", 16, 256),
            &mut remaining,
        )
    } else {
        let context_keys = workflow["context"]
            .as_object()
            .into_iter()
            .flat_map(|c| c.keys())
            .take(64)
            .collect::<Vec<_>>();
        json!({"status":workflow["status"],"currentNodeId":workflow["currentNodeId"],"instanceId":workflow["instanceId"],"contextKeys":context_keys})
    };
    if serde_json::to_vec(&output)?.len() > max_bytes {
        return Err("fragment exceeds max_bytes".into());
    }
    Ok(output)
}

fn bounded(
    v: &Value,
    depth: usize,
    items: usize,
    properties: usize,
    remaining: &mut usize,
) -> Value {
    if *remaining == 0 || (depth == 0 && (v.is_array() || v.is_object())) {
        return json!({"truncated":true});
    }
    *remaining -= 1;
    let mut child = |x: &Value| bounded(x, depth.saturating_sub(1), items, properties, remaining);
    match v {
        Value::Array(a) => Value::Array(a.iter().take(items).map(child).collect()),
        Value::Object(o) => Value::Object(
            o.iter()
                .take(properties)
                .map(|(k, x)| (k.clone(), child(x)))
                .collect(),
        ),
        x => x.clone(),
    }
}

fn artifacts(path: &str, workflow: &Value) -> super::Result<Value> {
    let workflow_file = std::fs::canonicalize(path)?;
    let entries = [
        ("workflow", ""),
        ("events", ".events.jsonl"),
        ("operations", ".operations.jsonl"),
    ]
    .map(|(kind, suffix)| {
        let mut name = workflow_file.as_os_str().to_owned();
        name.push(suffix);
        let file = std::path::PathBuf::from(name);
        json!({"path":file, "kind":kind, "exists":file.is_file()})
    });
    // Keep the historical pointer for clients that read transition history.
    Ok(
        json!({"workflow_file":workflow_file,"events_pointer":"/history",
        "execution_events_pointer":workflow.get("executionEvents").map(|_|"/executionEvents"),
        "operations_pointer":workflow.get("operationLedger").map(|_|"/operationLedger"),
        "artifacts":entries}),
    )
}

fn event_tail(events: &[Value], max_events: usize, max_bytes: usize) -> super::Result<Value> {
    let mut first = events.len();
    let mut bytes = 0;
    let mut reason = (first > max_events).then_some("max_events");
    // A tail is contiguous. Never skip the newest event in favour of an older, shorter one.
    for event in events.iter().rev().take(max_events) {
        let size = serde_json::to_vec(event)?.len();
        if bytes + size > max_bytes {
            reason = Some("max_bytes");
            break;
        }
        bytes += size;
        first -= 1;
    }
    loop {
        let output = json!({"events":&events[first..],"total":events.len(),
            "returnedBytes":bytes,"truncated":reason.is_some(),"truncationReason":reason});
        if serde_json::to_vec(&output)?.len() <= max_bytes || first == events.len() {
            return Ok(output);
        }
        bytes -= serde_json::to_vec(&events[first])?.len();
        first += 1;
        reason = Some("max_bytes");
    }
}

#[cfg(test)]
mod tests;
