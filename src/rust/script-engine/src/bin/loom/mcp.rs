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
    vec![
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
    required: &[&str],
) -> Result<&'a Map<String, Value>, &'static str> {
    let object = arguments
        .as_object()
        .ok_or("tools/call arguments must be an object")?;
    if object.keys().any(|key| !required.contains(&key.as_str())) {
        return Err("tools/call arguments contain an unsupported field");
    }
    if required
        .iter()
        .any(|name| string_field(object, name).is_none())
    {
        return Err("tools/call arguments are missing a required string field");
    }
    let operation_id = string_field(object, "operation_id").ok_or("operation_id is required")?;
    if operation_id.len() > 128
        || !operation_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
    {
        return Err("operation_id must be 1-128 ASCII letters, digits, '.', '_' or '-'");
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
    let allowed_names = [
        format!("{prefix}_compile_workflow"),
        format!("{prefix}_run_workflow"),
        format!("{prefix}_resume_workflow"),
        format!("{prefix}_get_workflow_status"),
    ];
    if !allowed_names.iter().any(|allowed| allowed == name) {
        return json!({"content":[{"type":"text","text":format!("Tool '{name}' was not found.")}],"isError":true});
    }
    let is_resume = name == format!("{prefix}_resume_workflow");
    let required_fields = if is_resume {
        vec!["operation_id", "workflow_file", "result_file"]
    } else {
        vec!["operation_id", "workflow_file"]
    };
    let object = match validate_tool_arguments(arguments, &required_fields) {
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
    command.push(object["workflow_file"].as_str().unwrap().to_owned());
    if is_resume {
        command.push("--result-file".to_owned());
        command.push(object["result_file"].as_str().unwrap().to_owned());
    }
    match super::run(&command) {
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
            json!({"protocolVersion":protocol,"capabilities":{"tools":{}},"serverInfo":{"name":format!("loom-{product}-{}", super::VERSION),"version":super::VERSION},"instructions":"Workflow and result inputs are path-only. Only native runtime workflow commands are exposed."})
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
