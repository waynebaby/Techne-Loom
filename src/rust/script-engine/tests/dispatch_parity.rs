use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};
mod support;

struct TempRoot(PathBuf);

impl TempRoot {
    fn new(label: &str) -> Self {
        let path = support::isolated_dir(&format!("dispatch-{label}"));
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempRoot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn hosts() -> Vec<(&'static str, PathBuf)> {
    let rust = std::env::var_os("LOOM_RUST_APPHOST")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_BIN_EXE_loom")));
    assert!(rust.is_file(), "Rust apphost is missing: {rust:?}");
    let mut result = vec![("rust", rust)];
    if let Some(dotnet) = std::env::var_os("LOOM_DOTNET_APPHOST").map(PathBuf::from) {
        assert!(
            dotnet.is_file(),
            "LOOM_DOTNET_APPHOST must point to an apphost file"
        );
        result.push(("dotnet", dotnet));
    }
    result
}

fn run(app: &Path, args: &[&str]) -> Output {
    Command::new(app)
        .env("LOOM_NO_COMPAT_HINT", "1")
        .args(args)
        .env("PATH", "")
        .env("NO_PROXY", "127.0.0.1,localhost")
        .env("no_proxy", "127.0.0.1,localhost")
        .env_remove("HTTP_PROXY")
        .env_remove("HTTPS_PROXY")
        .env_remove("ALL_PROXY")
        .env_remove("http_proxy")
        .env_remove("https_proxy")
        .env_remove("all_proxy")
        .output()
        .unwrap_or_else(|error| panic!("{app:?} {args:?}: {error}"))
}

fn run_with_input(app: &Path, args: &[&str], input: &str) -> Output {
    let mut child = Command::new(app)
        .args(args)
        .env("PATH", "")
        .env("NO_PROXY", "127.0.0.1,localhost")
        .env("no_proxy", "127.0.0.1,localhost")
        .env_remove("HTTP_PROXY")
        .env_remove("HTTPS_PROXY")
        .env_remove("ALL_PROXY")
        .env_remove("http_proxy")
        .env_remove("https_proxy")
        .env_remove("all_proxy")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap_or_else(|error| panic!("{app:?} {args:?}: {error}"));
    child
        .stdin
        .take()
        .expect("stdin pipe")
        .write_all(input.as_bytes())
        .expect("write protocol input");
    child.wait_with_output().expect("wait for apphost")
}

fn app_version(app: &Path) -> String {
    let output = run(app, &["--version"]);
    assert!(output.status.success(), "version probe failed: {output:?}");
    let value: Value = serde_json::from_slice(&output.stdout).expect("version JSON");
    value["version"]
        .as_str()
        .expect("version string")
        .to_owned()
}

fn command_workflow(
    runtime: &str,
    version: &str,
    kind: &str,
    name: &str,
    parameters: Value,
    instance: &str,
    contract_root: &Path,
) -> Value {
    let condition = if runtime == "rust" {
        "return (true) == true"
    } else {
        "true"
    };
    let expression = if runtime == "rust" {
        json!({"language":"lua","languageVersion":"5.4","contractId":"loom.expression.lua","contractVersion":"1","requiredExpressionCapabilities":[]})
    } else {
        json!({"language":"csharp","languageVersion":"12","contractId":"loom.expression.csharp","contractVersion":"1","requiredExpressionCapabilities":[]})
    };
    json!({
        "instanceId": instance,
        "runtimeBinding": format!("{runtime}-so"),
        "contractBinding":{"path":"contract.json","format":"json","assetRootPath":contract_root},
        "runtimeVersion": version,
        "expressionBinding": expression,
        "startNodeId":"state.start", "currentNodeId":"state.start", "endNodeId":"state.done",
        "status":"readyToStart", "version":0, "context":{}, "history":[],
        "activeWaitGroups":[], "fanoutCancellationSignals":[],
        "nodes":{
            "state.start":{"$kind":"state","id":"state.start","name":"Start","workflowPhase":"Dispatch","groups":[
                {"id":"group.dispatch","strategy":"firstPass","transitionIds":["transition.dispatch"]}
            ]},
            "transition.dispatch":{"$kind":"command","id":"transition.dispatch","name":"Dispatch probe",
                "stepKind":"toolCall","workflowPhase":"Dispatch","targetNodeId":"state.done","outputPath":"dispatch_result",
                "command":{"kind":kind,"name":name,"parameters":parameters},
                "guardExpression":{"kind":"predicate","source":condition,"resultType":"bool"},
                "passExpression":{"kind":"predicate","source":condition,"resultType":"bool"}},
            "state.done":{"$kind":"state","id":"state.done","name":"Done","workflowPhase":"Dispatch","groups":[]}
        }
    })
}

fn write_contract(root: &Path) {
    let contract = json!({
        "name":"dispatch-parity-contract",
        "inputs":{},"outputs":{},"default_assumptions":{},
        "context_fields":{"schemaVersion":"loom.context-fields.v1","fields":[
            {"path":"dispatch_result","type":"string","nullable":false,"owner":"runtime",
             "description":"Result returned by the local dispatch integration probe."}
        ]}
    });
    std::fs::write(
        root.join("contract.json"),
        serde_json::to_vec_pretty(&contract).unwrap(),
    )
    .unwrap();
}

struct DispatchSpec<'a> {
    label: &'a str,
    kind: &'a str,
    name: &'a str,
    parameters: Value,
}

fn run_workflow(
    app: &Path,
    root: &Path,
    host: &str,
    version: &str,
    spec: DispatchSpec<'_>,
) -> (Output, Value) {
    let workflow_path = root.join(format!("{}.json", spec.label));
    write_contract(root);
    let workflow = command_workflow(
        host,
        version,
        spec.kind,
        spec.name,
        spec.parameters,
        spec.label,
        root,
    );
    std::fs::write(
        &workflow_path,
        serde_json::to_vec_pretty(&workflow).unwrap(),
    )
    .unwrap();
    let audit_path = root.join(format!("{}-audit", spec.label));
    let output = run(
        app,
        &[
            "skill",
            "run",
            "--workflow-file",
            workflow_path.to_str().unwrap(),
            "--audit-output",
            audit_path.to_str().unwrap(),
        ],
    );
    let persisted: Value = serde_json::from_slice(&std::fs::read(&workflow_path).unwrap())
        .expect("persisted workflow JSON");
    (output, persisted)
}

fn loopback_response(status: u16, body: &'static str) -> String {
    let reason = if status == 200 {
        "OK"
    } else {
        "Service Unavailable"
    };
    format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn read_request(stream: &mut std::net::TcpStream) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        let count = stream.read(&mut chunk).expect("read local request");
        assert!(count > 0, "request closed before headers completed");
        bytes.extend_from_slice(&chunk[..count]);
        if let Some(index) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
            break index + 4;
        }
    };
    let headers = String::from_utf8_lossy(&bytes[..header_end]);
    let chunked = headers.lines().any(|line| {
        line.split_once(':').is_some_and(|(key, value)| {
            key.eq_ignore_ascii_case("transfer-encoding")
                && value.to_ascii_lowercase().contains("chunked")
        })
    });
    if chunked {
        while !bytes[header_end..]
            .windows(5)
            .any(|window| window == b"0\r\n\r\n")
        {
            let count = stream.read(&mut chunk).expect("read chunked request body");
            assert!(count > 0, "request closed before chunked body completed");
            bytes.extend_from_slice(&chunk[..count]);
        }
        let encoded = &bytes[header_end..];
        let mut decoded = Vec::new();
        let mut offset = 0;
        loop {
            let line_end = encoded[offset..]
                .windows(2)
                .position(|window| window == b"\r\n")
                .map(|position| offset + position)
                .expect("chunk size line");
            let length = usize::from_str_radix(
                std::str::from_utf8(&encoded[offset..line_end]).expect("chunk length UTF-8"),
                16,
            )
            .expect("chunk length");
            offset = line_end + 2;
            if length == 0 {
                break;
            }
            assert!(
                encoded.len() >= offset + length + 2,
                "chunk body ended early"
            );
            decoded.extend_from_slice(&encoded[offset..offset + length]);
            offset += length + 2;
        }
        let mut normalized = bytes[..header_end].to_vec();
        normalized.extend_from_slice(&decoded);
        return normalized;
    }
    let content_length = headers
        .lines()
        .find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().expect("content length"))
        })
        .unwrap_or(0);
    while bytes.len() - header_end < content_length {
        let count = stream.read(&mut chunk).expect("read local request body");
        assert!(count > 0, "request closed before body completed");
        bytes.extend_from_slice(&chunk[..count]);
    }
    bytes.truncate(header_end + content_length);
    bytes
}

fn request_parts(bytes: &[u8]) -> (String, String, Value) {
    let split = bytes
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .expect("request header terminator");
    let headers = String::from_utf8_lossy(&bytes[..split]);
    let first = headers.lines().next().expect("request line").to_owned();
    let body = &bytes[split + 4..];
    let parsed_body = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(body).expect("JSON request body")
    };
    (first, headers.to_ascii_lowercase(), parsed_body)
}

fn serve_capture(status: u16, body: &'static str) -> (String, mpsc::Receiver<Vec<u8>>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind loopback listener");
    let address = listener.local_addr().expect("loopback address");
    let response = loopback_response(status, body);
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("accept local request");
        let bytes = read_request(&mut stream);
        let _ = sender.send(bytes);
        stream
            .write_all(response.as_bytes())
            .expect("write local response");
        stream.flush().expect("flush local response");
    });
    (format!("http://{address}/dispatch"), receiver)
}

fn serve_once(status: u16, body: &'static str) -> String {
    serve_capture(status, body).0
}

fn serve_counted() -> (String, thread::JoinHandle<usize>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind loopback listener");
    let address = listener.local_addr().expect("loopback address");
    let count = Arc::new(AtomicUsize::new(0));
    let observed = Arc::clone(&count);
    let response = loopback_response(200, "replayed-once");
    listener
        .set_nonblocking(true)
        .expect("enable replay listener");
    let handle = thread::spawn(move || {
        let first_deadline = Instant::now() + Duration::from_secs(5);
        let (mut stream, _) = loop {
            match listener.accept() {
                Ok(connection) => break connection,
                Err(error)
                    if error.kind() == std::io::ErrorKind::WouldBlock
                        && Instant::now() < first_deadline =>
                {
                    thread::yield_now()
                }
                Err(error) => panic!("first replay request was not received: {error}"),
            }
        };
        let _ = read_request(&mut stream);
        observed.fetch_add(1, Ordering::SeqCst);
        stream
            .write_all(response.as_bytes())
            .expect("write replay response");
        stream.flush().expect("flush replay response");
        listener
            .set_nonblocking(true)
            .expect("enable duplicate detection");
        let deadline = Instant::now() + Duration::from_millis(350);
        while Instant::now() < deadline {
            match listener.accept() {
                Ok((mut duplicate, _)) => {
                    let _ = read_request(&mut duplicate);
                    observed.fetch_add(1, Ordering::SeqCst);
                    let _ = duplicate.write_all(response.as_bytes());
                    let _ = duplicate.flush();
                }
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => thread::yield_now(),
                Err(error) => panic!("duplicate request listener failed: {error}"),
            }
        }
        observed.load(Ordering::SeqCst)
    });
    (format!("http://{address}/replay"), handle)
}

fn assert_success(output: &Output, state: &Value, expected: &str, label: &str) {
    assert_eq!(output.status.code(), Some(0), "{label}: {output:?}");
    assert_eq!(state["status"], "succeeded", "{label}");
    assert_eq!(state["context"]["dispatch_result"], expected, "{label}");
}

fn assert_failure(output: &Output, state: &Value, label: &str) {
    assert_eq!(output.status.code(), Some(2), "{label}: {output:?}");
    assert_eq!(state["status"], "failed", "{label}");
    assert!(
        state["context"].get("dispatch_result").is_none(),
        "{label}: failed output was projected"
    );
}

#[test]
fn top_level_ask_rejections_are_structured_agent_frames() {
    for (host, app) in hosts() {
        let root = TempRoot::new(host);
        let missing = root.path().join("absent-contract.json");
        let output = run(
            &app,
            &["ask", "start", "--contract-file", missing.to_str().unwrap()],
        );
        assert_eq!(output.status.code(), Some(2), "{host}: {output:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines.len(), 3, "{host}: {text}");
        assert_eq!(lines[0], "<ao_property>");
        assert_eq!(lines[2], "</ao_property>");
        let envelope: Value = serde_json::from_str(lines[1]).unwrap();
        assert_eq!(envelope["type"], "error");
        assert!(envelope["timestampUtc"].is_string());
        assert_eq!(envelope["payload"]["status"], "failed");
        assert!(envelope["payload"]["diagnostic"]["code"].is_string());
    }
}
#[test]
fn command_line_dispatch_runs_a_local_process_and_reports_start_failure() {
    for (host, app) in hosts() {
        let root = TempRoot::new(host);
        let version = app_version(&app);
        let (output, state) = run_workflow(
            &app,
            root.path(),
            host,
            &version,
            DispatchSpec {
                label: "process-success",
                kind: "commandLine",
                name: app.to_str().expect("apphost path"),
                parameters: json!({"args":"--version"}),
            },
        );
        assert_eq!(output.status.code(), Some(0), "{host}: {output:?}");
        let process_result = state["context"]["dispatch_result"]
            .as_str()
            .expect("spawned process output string");
        let version_json: Value =
            serde_json::from_str(process_result.trim()).expect("spawned process version JSON");
        assert_eq!(
            version_json["version"], version,
            "{host}: spawned process identity"
        );
        assert_success(
            &output,
            &state,
            process_result.trim_end(),
            &format!("{host} process success"),
        );

        let missing_process = root.path().join("missing-process");
        let (output, state) = run_workflow(
            &app,
            root.path(),
            host,
            &version,
            DispatchSpec {
                label: "process-failure",
                kind: "commandLine",
                name: missing_process.to_str().expect("missing process path"),
                parameters: json!({}),
            },
        );
        assert_failure(&output, &state, &format!("{host} missing process"));
    }
}

#[test]
fn http_dispatch_uses_loopback_and_surfaces_non_success_status() {
    for (host, app) in hosts() {
        let root = TempRoot::new(host);
        let version = app_version(&app);
        let success_url = serve_once(200, "loopback-ok");
        let (output, state) = run_workflow(
            &app,
            root.path(),
            host,
            &version,
            DispatchSpec {
                label: "http-success",
                kind: "http",
                name: "loopback-get",
                parameters: json!({"method":"GET","url":success_url}),
            },
        );
        assert_success(
            &output,
            &state,
            "loopback-ok",
            &format!("{host} HTTP success"),
        );

        let failure_url = serve_once(503, "local-failure");
        let (output, state) = run_workflow(
            &app,
            root.path(),
            host,
            &version,
            DispatchSpec {
                label: "http-failure",
                kind: "http",
                name: "loopback-get",
                parameters: json!({"method":"GET","url":failure_url}),
            },
        );
        assert_failure(&output, &state, &format!("{host} HTTP failure"));
    }
}

#[test]
fn http_post_preserves_default_null_utf8_and_does_not_promote_body_fields_to_headers() {
    for (host, app) in hosts() {
        let root = TempRoot::new(host);
        let version = app_version(&app);

        let (default_url, default_request) = serve_capture(200, "default-body-✓");
        let parameters = json!({"method":"POST","url":default_url});
        let (output, state) = run_workflow(
            &app,
            root.path(),
            host,
            &version,
            DispatchSpec {
                label: "post-default",
                kind: "http",
                name: "loopback-post",
                parameters: parameters.clone(),
            },
        );
        assert_success(
            &output,
            &state,
            "default-body-✓",
            &format!("{host} default POST body"),
        );
        let request = default_request
            .recv_timeout(Duration::from_secs(3))
            .expect("default POST reached loopback");
        let (line, headers, body) = request_parts(&request);
        assert!(line.starts_with("POST /dispatch "), "{host}: {line}");
        assert!(
            headers.contains("content-type: application/json"),
            "{host}: missing JSON content type: {headers}"
        );
        assert_eq!(
            body, parameters,
            "{host}: omitted body must serialize the parameter map"
        );

        let (null_url, null_request) = serve_capture(200, "null-body-✓");
        let (output, state) = run_workflow(
            &app,
            root.path(),
            host,
            &version,
            DispatchSpec {
                label: "post-null",
                kind: "http",
                name: "loopback-post",
                parameters: json!({"method":"POST","url":null_url,"body":null,"headers":{"X-Loom-Probe":"null-header"}}),
            },
        );
        assert_success(
            &output,
            &state,
            "null-body-✓",
            &format!("{host} null POST body"),
        );
        let request = null_request
            .recv_timeout(Duration::from_secs(3))
            .expect("null POST reached loopback");
        let (line, headers, body) = request_parts(&request);
        assert!(line.starts_with("POST /dispatch "), "{host}: {line}");
        assert!(
            !headers.contains("x-loom-probe:"),
            "{host}: unapproved header forwarded: {headers}"
        );
        assert_eq!(
            body,
            Value::Null,
            "{host}: explicit null body must remain null"
        );

        let (utf8_url, utf8_request) = serve_capture(200, "响应-字幕🌿");
        let (output, state) = run_workflow(
            &app,
            root.path(),
            host,
            &version,
            DispatchSpec {
                label: "post-utf8",
                kind: "http",
                name: "loopback-post",
                parameters: json!({"method":"POST","url":utf8_url,"body":{"message":"字幕🌿"},"headers":{"X-Loom-Probe":"utf8"}}),
            },
        );
        assert_success(
            &output,
            &state,
            "响应-字幕🌿",
            &format!("{host} UTF-8 POST response"),
        );
        let request = utf8_request
            .recv_timeout(Duration::from_secs(3))
            .expect("UTF-8 POST reached loopback");
        let (line, headers, body) = request_parts(&request);
        assert!(line.starts_with("POST /dispatch "), "{host}: {line}");
        assert!(
            !headers.contains("x-loom-probe:"),
            "{host}: unapproved header forwarded: {headers}"
        );
        assert_eq!(body["message"], "字幕🌿", "{host}: UTF-8 JSON request body");
    }
}

#[test]
fn rust_operation_replay_does_not_repeat_http_side_effect() {
    let Some((host, app)) = hosts().into_iter().find(|(host, _)| *host == "rust") else {
        panic!("Rust apphost is required")
    };
    let root = TempRoot::new(host);
    let version = app_version(&app);
    let (url, server) = serve_counted();
    let workflow_path = root.path().join("replay.json");
    write_contract(root.path());
    let workflow = command_workflow(
        host,
        &version,
        "http",
        "replay-post",
        json!({"method":"POST","url":url,"body":{"operation":"once"}}),
        "replay-http",
        root.path(),
    );
    std::fs::write(
        &workflow_path,
        serde_json::to_vec_pretty(&workflow).unwrap(),
    )
    .unwrap();
    let audit = root.path().join("replay-audit");
    let args = [
        "skill",
        "run",
        "--workflow-file",
        workflow_path.to_str().unwrap(),
        "--operation-id",
        "dispatch-replay",
        "--audit-output",
        audit.to_str().unwrap(),
    ];
    let first = run(&app, &args);
    let second = run(&app, &args);
    assert_eq!(
        first.status.code(),
        Some(0),
        "first operation failed: {first:?}"
    );
    assert_eq!(
        second.status.code(),
        Some(0),
        "replayed operation failed: {second:?}"
    );
    let count = server.join().expect("join replay request server");
    assert_eq!(count, 1, "operation-id replay repeated the HTTP request");
    let state: Value = serde_json::from_slice(&std::fs::read(workflow_path).unwrap()).unwrap();
    assert_eq!(state["status"], "succeeded");
    assert_eq!(state["context"]["dispatch_result"], "replayed-once");
}

#[test]
fn mcp_local_process_dispatch_keeps_stdout_as_json_rpc_only() {
    let Some((host, app)) = hosts().into_iter().find(|(host, _)| *host == "rust") else {
        panic!("Rust apphost is required")
    };
    let root = TempRoot::new(host);
    let version = app_version(&app);
    let workflow_path = root.path().join("mcp-process.json");
    write_contract(root.path());
    let workflow = command_workflow(
        host,
        &version,
        "commandLine",
        app.to_str().unwrap(),
        json!({"args":"--version"}),
        "mcp-process",
        root.path(),
    );
    std::fs::write(
        &workflow_path,
        serde_json::to_vec_pretty(&workflow).unwrap(),
    )
    .unwrap();
    let messages = [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"dispatch-test","version":"1"}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"so_run_workflow","arguments":{"operation_id":"mcp-dispatch-1","workflow_file":workflow_path.to_str().unwrap()}}}),
    ];
    let input = messages
        .iter()
        .map(|message| serde_json::to_string(message).unwrap())
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    let output = run_with_input(&app, &["skill", "mcp", "stdio"], &input);
    assert!(
        output.status.success(),
        "MCP local process failed: {output:?}"
    );
    assert!(
        output.stderr.is_empty(),
        "MCP stderr was not empty: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8(output.stdout).expect("MCP stdout UTF-8");
    let frames = text
        .lines()
        .map(|line| {
            serde_json::from_str::<Value>(line).unwrap_or_else(|error| {
                panic!("non-JSON stdout from MCP local dispatch: {line:?}: {error}")
            })
        })
        .collect::<Vec<_>>();
    assert_eq!(frames.len(), 2, "unexpected MCP frame count: {frames:?}");
    assert_eq!(frames[0]["id"], 1);
    assert_eq!(frames[1]["id"], 2);
    assert!(
        frames[1]["result"].is_object(),
        "MCP tool result missing: {frames:?}"
    );
}

#[test]
fn streamed_process_output_escapes_markup_and_keeps_errors_structured() {
    let app = PathBuf::from(env!("CARGO_BIN_EXE_loom"));
    let root = TempRoot::new("process-tag");
    let version = app_version(&app);
    let run = |name: &str, args: &str, label: &str| {
        run_workflow(
            &app,
            root.path(),
            "rust",
            &version,
            DispatchSpec {
                label,
                kind: "commandLine",
                name,
                parameters: json!({"args":args}),
            },
        )
        .0
    };
    let missing = run(root.path().join("missing").to_str().unwrap(), "", "missing");
    let error = String::from_utf8_lossy(&missing.stdout);
    assert_eq!(missing.status.code(), Some(2));
    assert!(error.contains("<so_property>") && error.contains("\"type\":\"error\""));
    assert!(!error.contains("Stack Trace") && !error.contains("Unhandled exception"));
    assert!(missing.stderr.is_empty());
    #[cfg(unix)]
    {
        let script = root.path().join("emit.sh");
        std::fs::write(
            &script,
            "printf '<danger>\\n'\nprintf 'error-line\\n' >&2\n",
        )
        .unwrap();
        let output = run("/bin/sh", &format!("\"{}\"", script.display()), "tags");
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && output.stderr.is_empty(),
            "{output:?}"
        );
        for item in [
            "<wrapped_exec>",
            "<commandline>/bin/sh",
            "[stdout] &lt;danger&gt;",
            "[stderr] error-line",
            "<so_property>",
        ] {
            assert!(stdout.contains(item), "{item}: {stdout}");
        }
        assert!(!stdout.contains("<danger>"));
    }
}

#[test]
fn parallel_roots_never_share_the_same_host_directory() {
    let roots: Vec<_> = (0..16)
        .map(|_| thread::spawn(|| TempRoot::new("same")))
        .collect::<Vec<_>>()
        .into_iter()
        .map(|t| t.join().unwrap())
        .collect();
    let paths: std::collections::HashSet<_> = roots.iter().map(TempRoot::path).collect();
    assert_eq!(paths.len(), roots.len());
}

#[test]
fn dropping_another_fixture_preserves_workflow_files() {
    let root = TempRoot::new("rust");
    let path = root.path().join("process-success.json");
    std::fs::write(&path, b"retained").unwrap();
    drop(TempRoot::new("rust"));
    assert_eq!(std::fs::read(path).unwrap(), b"retained");
}

#[test]
fn repeated_host_runs_start_with_empty_storage() {
    for _ in 0..8 {
        let root = TempRoot::new("rust");
        assert!(std::fs::read_dir(root.path()).unwrap().next().is_none());
        std::fs::write(root.path().join("state"), b"written").unwrap();
    }
}
