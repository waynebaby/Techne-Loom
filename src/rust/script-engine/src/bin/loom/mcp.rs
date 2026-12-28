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
            "required":["operation_id","workflow_file"],
            "additionalProperties":false
        })
    };
    let resume_schema = json!({
        "type":"object",
        "properties":{
            "operation_id":{"type":"string","description":"Unique id for this MCP operation."},
            "workflow_file":{"type":"string","description":"Existing workflow instance file path."},
            "result_file":{"type":"string","description":"Existing structured result envelope file path."}
        },
        "required":["operation_id","workflow_file","result_file"],
        "additionalProperties":false
    });
    let mut fragment = workflow_schema();
    let mut events = workflow_schema();
    for key in [
        "max_array_items",
        "max_object_properties",
        "max_depth",
        "max_bytes",
    ] {
        fragment["properties"][key] =
            json!({"type":"integer","minimum":if key=="max_bytes" {128} else {1}});
    }
    fragment["properties"]["json_pointer"] = json!({"type":"string"});
    events["properties"]["max_events"] = json!({"type":"integer","minimum":1});
    events["properties"]["max_bytes"] = json!({"type":"integer","minimum":128});
    vec![
        json!({"name":format!("{prefix}_capture_guide"),"description":"Locate the installed guide for this executable.","inputSchema":{"type":"object","properties":{"operation_id":{"type":"string"}},"required":["operation_id"],"additionalProperties":false}}),
        json!({"name":format!("{prefix}_inspect_workflow_fragment"),"description":"Inspect a bounded workflow fragment or a status summary.","inputSchema":fragment}),
        json!({"name":format!("{prefix}_inspect_workflow_events"),"description":"Inspect a bounded tail of embedded workflow history.","inputSchema":events}),
        json!({"name":format!("{prefix}_list_workflow_artifacts"),"description":"List the workflow file and embedded history location.","inputSchema":workflow_schema()}),
        json!({
            "name":format!("{prefix}_compile_workflow"),
            "description":format!("Validate one disk-backed {} workflow using the native runtime.", module.to_uppercase()),
            "inputSchema":workflow_schema()
        }),
        json!({
            "name":format!("{prefix}_run_workflow"),
            "description":"Run a disk-backed workflow until it completes or reaches an external result boundary.",
            "inputSchema":workflow_schema()
        }),
        json!({
            "name":format!("{prefix}_resume_workflow"),
            "description":"Resume a disk-backed workflow from one external result envelope.",
            "inputSchema":resume_schema
        }),
        json!({
            "name":format!("{prefix}_get_workflow_status"),
            "description":"Return the status projection for a disk-backed workflow.",
            "inputSchema":workflow_schema()
        }),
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
            _ => return Err("invalid argument type or range"),
        }
    }
    for key in schema["required"].as_array().unwrap() {
        string_field(object, key.as_str().unwrap()).ok_or("missing required field")?;
    }
    let operation_id = string_field(object, "operation_id").ok_or("operation_id is required")?;
    if operation_id.len() > 128
        || !operation_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
    {
        return Err("operation_id must be 1-128 ASCII letters, digits, '.', '_' or '-'");
    }
    if !properties.contains_key("workflow_file") {
        return Ok(object);
    }
    let workflow_file = string_field(object, "workflow_file").ok_or("workflow_file is required")?;
    if workflow_file.trim_start().starts_with('{') || workflow_file.trim_start().starts_with('[') {
        return Err("workflow_file accepts a file path only; inline JSON is not supported");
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
    Ok(object)
}

fn call_tool(module: &str, name: &str, arguments: &Value) -> Value {
    let prefix = if module == "agent" { "ao" } else { "so" };
    let Some(tool) = tool_definitions(module)
        .into_iter()
        .find(|t| t["name"] == name)
    else {
        return json!({"content":[{"type":"text","text":format!("Tool '{name}' was not found.")}],"isError":true});
    };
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
    if action == "run" || action == "resume" {
        command.push("--operation-id".to_owned());
        command.push(object["operation_id"].as_str().unwrap().to_owned());
    }
    command.push("--workflow-file".to_owned());
    if let Some(path) = string_field(object, "workflow_file") {
        command.push(path.to_owned());
    }
    if is_resume {
        command.push("--result-file".to_owned());
        command.push(object["result_file"].as_str().unwrap().to_owned());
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
            call_tool(module, name, arguments)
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
        json!({"workflow_file":std::fs::canonicalize(path)?,"events_pointer":"/history"})
    } else if name.ends_with("_inspect_workflow_events") {
        let events = workflow["history"].as_array().ok_or("missing history")?;
        let start = events.len().saturating_sub(limit("max_events", 16, 256));
        json!({"events":&events[start..],"total":events.len()})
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
        json!({"status":workflow["status"],"currentNodeId":workflow["currentNodeId"],"instanceId":workflow["instanceId"]})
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
