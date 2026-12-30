//! Exercise the packaged native code paths against an isolated loopback store.
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    net::TcpStream,
    path::PathBuf,
    process::{Command, Output},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

struct Run(PathBuf);
impl Drop for Run {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Run {
    fn new() -> Self {
        static SEQUENCE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "loom-ask-{}-{}-{}",
            SEQUENCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        Self(root)
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_loom"));
        cmd.env("LOOM_NO_COMPAT_HINT", "1");
        cmd.current_dir(&self.0)
            .env("TECHNE_LOOM_ASK_STORE_ROOT", self.0.join("store"))
            .env("PATH", "")
            .args(args);
        cmd
    }

    fn cli(&self, args: &[&str], exit: i32) -> Vec<Value> {
        let output = self.command(args).output().unwrap();
        frames(output, exit)
    }

    fn path(&self, name: &str) -> String {
        self.0.join(name).to_str().unwrap().to_owned()
    }
    fn read(&self, name: &str) -> Value {
        serde_json::from_slice(&fs::read(self.0.join(name)).unwrap()).unwrap()
    }
    fn write(&self, name: &str, v: &Value) {
        fs::write(self.0.join(name), serde_json::to_vec(v).unwrap()).unwrap();
    }
    fn standalone(&self, c: &Value) -> Value {
        self.write("contract.json", c);
        let mut cmd = self.command(&["ask", "start", "--contract-file", "contract.json"]);
        let (tx, rx) = std::sync::mpsc::channel();
        thread::spawn(move || {
            let _ = tx.send(cmd.output());
        });
        let output = rx
            .recv_timeout(Duration::from_secs(15))
            .expect("worker kept the caller's pipes open")
            .unwrap();
        let start = frames(output, 0);
        let payload = &start[0]["payload"];
        assert_eq!(payload["action"], "start");
        assert!(!payload["askId"].as_str().unwrap().is_empty());
        assert!(!payload.to_string().contains("workflowInstanceId"));
        payload.clone()
    }
    fn workflow(&self, module: &str) -> Value {
        let version: Value =
            serde_json::from_slice(&self.command(&["--version"]).output().unwrap().stdout).unwrap();
        let guard =
            json!({"kind":"predicate","source":"return (true) == true","resultType":"bool"});
        json!({
            "instanceId":"ask.parity","caseId":"ask.parity","runId":"ask.parity",
            "runtimeBinding":if module=="skill" {"rust-so"} else {"rust-ao"},"runtimeVersion":version["version"],
            "expressionBinding":{"language":"lua","languageVersion":"5.4","contractId":"loom.expression.lua","contractVersion":"1","requiredExpressionCapabilities":[],"compileFeedbackContract":"detailedCompileFeedbackV1"},
            "startNodeId":"start","currentNodeId":"start","endNodeId":"end","status":"readyToStart","version":0,
            "context":{},"history":[],"activeWaitGroups":[],
            "nodes":{
                "start":{"$kind":"state","id":"start","name":"Start","groups":[{"id":"first","strategy":"firstPass","transitionIds":["ask"]}]},
                "ask":{"$kind":"command","id":"ask","name":"Collect name","description":"Keep the business description.","stepKind":"askUser","targetNodeId":"end","outputPath":"answers",
                    "command":{"kind":"tool","name":"collect_name","parameters":{"requiredInputs":["answers.displayName"],"skillHint":"Keep the authored instruction."}},
                    "guardExpression":guard,"passExpression":guard,"userInput":contract()},
                "end":{"$kind":"state","id":"end","name":"End","groups":[]}
            }
        })
    }
    fn start(&self, module: &str) -> Value {
        let file = self.path("workflow.json");
        let mut workflow = self.workflow(module);
        workflow["nodes"]["ask"]["command"]["parameters"]["resumeOutputKey"] = json!("answers");
        self.write("workflow.json", &workflow);
        let response = self.cli(
            &[
                module,
                "run",
                "--workflow-file",
                &file,
                "--operation-id",
                "start",
            ],
            3,
        );
        let boundary = response.iter().find(|v| v["type"] == "boundary").unwrap();
        let payload = &boundary["payload"];
        assert_eq!(payload["status"], "blocked");
        assert_eq!(payload["workflow_file"], file);
        assert_eq!(payload["event_log_file"], format!("{file}.events.jsonl"));
        assert_eq!(payload["current_step_kind"], "AskUser");
        let hint = payload["skill_hint"].as_str().unwrap();
        for expected in [
            "Keep the authored instruction.",
            "Keep the business description.",
            "AO ask_user_endpoints or SO ask_user envelope endpoints",
            "do not submit an agent-generated approval via HTTP or result-file",
            "Do not submit one through an offline submission",
            "never mutate an active contract",
        ] {
            assert!(hint.contains(expected), "missing {expected}");
        }
        let endpoints = if module == "skill" {
            &response.last().unwrap()["payload"]["endpoints"]
        } else {
            &payload["ask_user_endpoints"]
        };
        assert_eq!(endpoints.as_array().unwrap().len(), 1);
        let ask = &endpoints[0];
        let (_, code) = pair_info(ask);
        assert!(!hint.contains(code));
        let status = self.cli(&[module, "status", "--workflow-file", &file], 0);
        assert_eq!(status[0]["payload"]["skill_hint"], hint);
        assert!(!status[0].to_string().contains(code));
        let persisted = self.read("workflow.json");
        assert_eq!(
            persisted["activeWaitGroups"][0]["entries"][0]["askId"],
            ask["askId"]
        );
        assert_eq!(persisted["status"], "waitingExternal");
        assert!(!persisted.to_string().contains(code));
        assert!(
            !persisted["nodes"]
                .to_string()
                .contains("AO ask_user_endpoints")
        );
        assert!(
            !fs::read_to_string(format!("{file}.events.jsonl"))
                .unwrap()
                .contains(code)
        );
        assert!(!self.read(&state_path(ask)).to_string().contains(code));
        let replay = self.cli(
            &[
                module,
                "run",
                "--workflow-file",
                &file,
                "--operation-id",
                "start",
            ],
            3,
        );
        assert!(!json!(replay).to_string().contains(code));
        assert_eq!(self.read("workflow.json"), persisted);
        ask.clone()
    }
}

fn frames(o: Output, expected: i32) -> Vec<Value> {
    let s = String::from_utf8(o.stdout).unwrap();
    let err = String::from_utf8(o.stderr).unwrap();
    let rows = s
        .lines()
        .filter(|l| l.starts_with('{'))
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        o.status.code(),
        Some(expected),
        "{err} {}",
        rows.first()
            .map(|r| &r["payload"]["message"])
            .unwrap_or(&Value::Null)
    );
    if expected == 0 {
        assert!(err.trim().is_empty(), "{err}");
    }
    assert!(!rows.is_empty(), "{err}");
    rows
}

fn contract() -> Value {
    json!({"version":1,"questionGroups":[{"id":"identity","title":"Report","questions":[{"id":"name","type":"text","context":"Report","intent":"Show name","prompt":"Name","required":true,"contextPath":"answers.displayName","defaultValue":"Test","constraints":{"minLength":1,"maxLength":80}}]}]})
}
fn state_path(ask: &Value) -> String {
    format!("store/{}/state.json", ask["askId"].as_str().unwrap())
}
fn pair_info(ask: &Value) -> (&str, &str) {
    let (host, code) = ask["url"]
        .as_str()
        .unwrap()
        .strip_prefix("http://")
        .unwrap()
        .split_once("/#pair=")
        .unwrap();
    assert!(host.starts_with("127.0.0.1:"));
    assert_eq!(code.len(), 64);
    (host, code)
}

fn request(
    host: &str,
    method: &str,
    path: &str,
    token: &str,
    extra: &str,
    body: &[u8],
) -> (u16, Vec<u8>) {
    let mut stream = TcpStream::connect(host).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    write!(stream,"{method} {path} HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {token}\r\n{extra}Content-Length: {}\r\n\r\n",body.len()).unwrap();
    stream.write_all(body).unwrap();
    let mut bytes = vec![];
    stream.read_to_end(&mut bytes).unwrap();
    let n = bytes.windows(4).position(|b| b == b"\r\n\r\n").unwrap();
    let status = std::str::from_utf8(&bytes[..n])
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    (status, bytes[n + 4..].to_vec())
}

fn api(host: &str, method: &str, path: &str, token: &str, body: &Value, status: u16) -> Value {
    let (actual, response) = request(
        host,
        method,
        path,
        token,
        &format!("Origin: http://{host}\r\nContent-Type: application/json\r\n"),
        &serde_json::to_vec(body).unwrap(),
    );
    assert_eq!(actual, status, "{method} {path}");
    serde_json::from_slice(&response).unwrap()
}

fn pair(ask: &Value) -> String {
    let (host, code) = pair_info(ask);
    let session = api(
        host,
        "POST",
        "/api/session",
        "",
        &json!({"pairingCode":code}),
        200,
    );
    let token = session["token"].as_str().unwrap();
    assert!(!token.is_empty());
    token.to_owned()
}

fn wait_stopped(host: &str) {
    let start = Instant::now();
    while TcpStream::connect(host).is_ok() {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "worker remained active"
        );
        thread::sleep(Duration::from_millis(25));
    }
}

fn submission(ask: &Value, value: &str, generation: u64) -> Value {
    json!({"schemaVersion":1,"askId":ask["askId"],"expectedGeneration":generation,"operationId":"send","answers":{"name":{"value":value}}})
}

#[test]
fn standalone_start_wait_result_use_one_live_worker_and_typed_receipt() {
    let dir = Run::new();
    let ask = dir.standalone(&contract());
    let id = ask["askId"].as_str().unwrap();
    let state = dir.read(&state_path(&ask));
    assert_eq!(state["consumerKind"], 1);
    assert!(state.get("workflowInstanceId").is_none() && state.get("transitionId").is_none());
    assert!(
        state["contract"]["questionGroups"][0]["questions"][0]
            .get("contextPath")
            .is_none()
    );
    let (host, code) = pair_info(&ask);
    let (code_index, html) = request(host, "GET", "/", "", "", b"");
    assert_eq!(code_index, 200);
    assert!(
        String::from_utf8(html)
            .unwrap()
            .contains("/answer-validator.js")
    );
    let (code_js, js) = request(host, "GET", "/answer-validator.js", "", "", b"");
    assert_eq!(code_js, 200);
    assert!(
        String::from_utf8(js)
            .unwrap()
            .contains("AskUserAnswerValidator")
    );
    api(host, "GET", "/api/offline", "", &Value::Null, 401);
    api(host, "GET", "/api/ask", "", &Value::Null, 401);
    let token = pair(&ask);
    api(
        host,
        "POST",
        "/api/session",
        "",
        &json!({"pairingCode":code}),
        409,
    );
    api(host, "GET", "/api/ask?query=1", &token, &Value::Null, 400);
    assert_eq!(request(host, "PUT", "/api/draft", &token, "", b"{}").0, 403);
    let status = api(host, "GET", "/api/status", &token, &Value::Null, 200);
    assert_eq!(status["status"], "pending");
    let value = "Return typed answers and a receipt.";
    let mut wait = dir.command(&[
        "ask",
        "wait",
        "--ask-id",
        id,
        "--wait-timeout-seconds",
        "10",
    ]);
    let waiting = thread::spawn(move || wait.output().unwrap());
    let draft = submission(&ask, value, 0);
    let saved = api(host, "PUT", "/api/draft", &token, &draft, 200);
    assert_eq!(saved["generation"], 1);
    assert_eq!(saved["draftAnswers"], draft["answers"]);
    assert_eq!(
        dir.read(&state_path(&ask))["draftAnswers"],
        draft["answers"]
    );
    api(host, "PUT", "/api/draft", &token, &draft, 409);
    api(host, "POST", "/api/submit", &token, &draft, 409);
    api(
        host,
        "POST",
        "/api/submit",
        &token,
        &submission(&ask, "", 1),
        422,
    );
    let receipt = api(
        host,
        "POST",
        "/api/submit",
        &token,
        &submission(&ask, value, 1),
        200,
    );
    assert_eq!(receipt["generation"], 2);
    assert_eq!(receipt["previousGeneration"], 1);
    assert_eq!(receipt["answers"][0]["value"], value);
    api(host, "GET", "/api/status", "", &Value::Null, 401);
    api(host, "PUT", "/api/draft", &token, &draft, 410);
    api(host, "POST", "/api/submit", &token, &draft, 410);
    let status = api(host, "GET", "/api/status", &token, &Value::Null, 200);
    assert_eq!(
        status,
        json!({"status":"submitted","generation":2,"receipt":receipt})
    );
    wait_stopped(host);
    for (action, frames) in [
        ("wait", frames(waiting.join().unwrap(), 0)),
        ("result", dir.cli(&["ask", "result", "--ask-id", id], 0)),
    ] {
        let p = &frames[0]["payload"];
        assert_eq!(p["action"], action);
        assert_eq!(p["result"]["submitted"], true);
        assert_eq!(p["result"]["consumerKind"], 1);
        assert_eq!(p["result"]["answers"][0]["value"], value);
        assert_eq!(p["result"]["receipt"], receipt);
        assert!(p["result"].get("workflowInstanceId").is_none());
        assert!(receipt.get("transitionId").is_none());
    }
}

#[test]
fn invalid_contracts_on_run_and_resume_leave_workflow_events_and_ledger_untouched() {
    let dir = Run::new();
    let file = dir.path("workflow.json");
    dir.write("result.json", &json!({}));
    for (key, value, diagnostic) in [
        (
            "/nodes/ask/userInput/version",
            json!(2),
            "userInput/version",
        ),
        (
            "/nodes/ask/command/parameters/skillHint",
            json!(42),
            "string skillHint",
        ),
        (
            "/nodes/ask/userInput/questionGroups/0/questions/0/contextPath",
            json!("wrong"),
            "contextPath",
        ),
        (
            "/nodes/ask/userInput/questionGroups/0/questions/0/defaultValue",
            json!(42),
            "defaultValue",
        ),
    ] {
        let mut w = dir.workflow("skill");
        *w.pointer_mut(key)
            .unwrap_or_else(|| panic!("missing {key}")) = value;
        dir.write("workflow.json", &w);
        let bytes = fs::read(&file).unwrap();
        for cmd in ["run", "resume"] {
            let mut args = vec![
                "skill",
                cmd,
                "--workflow-file",
                &file,
                "--operation-id",
                "invalid",
            ];
            if cmd == "resume" {
                args.extend(["--result-file", "result.json"]);
            }
            let err = dir.cli(&args, 2);
            assert!(json!(err).to_string().contains(diagnostic), "{err:?}");
            assert_eq!(fs::read(&file).unwrap(), bytes);
            assert!(!dir.0.join("workflow.json.events.jsonl").exists());
            assert!(!dir.0.join("store").exists());
        }
    }
}

fn workflow_receipt(module: &str, offline: bool) {
    let d = Run::new();
    let path = d.path("workflow.json");
    let ask = d.start(module);
    let (host, _) = pair_info(&ask);
    let waiting = fs::read(&path).unwrap();
    let events = fs::read(format!("{path}.events.jsonl")).unwrap();
    let state = state_path(&ask);
    let original = d.read(&state);
    d.write("raw.json",&json!({"transition_id":"ask","wait_id":d.read("workflow.json")["activeWaitGroups"][0]["entries"][0]["waitId"],"payload":{"answers":{"displayName":"Ada"}}}));
    d.cli(
        &[
            module,
            "resume",
            "--workflow-file",
            &path,
            "--result-file",
            "raw.json",
        ],
        2,
    );
    assert_eq!(fs::read(&path).unwrap(), waiting);
    assert_eq!(fs::read(format!("{path}.events.jsonl")).unwrap(), events);
    let mut args = vec![module, "resume", "--workflow-file", &path];
    if offline {
        args.extend(["--offline-submission-file", "response.json"]);
        d.write("response.json", &submission(&ask, "", 0));
        d.cli(&args, 2);
        d.write("response.json", &submission(&ask, "Ada", 0));
        let mut invalid = d.read("workflow.json");
        invalid["nodes"]["ask"]["command"]["parameters"]["skillHint"] = json!(42);
        d.write("workflow.json", &invalid);
        let error = d.cli(&args, 2);
        assert!(json!(error).to_string().contains("string skillHint"));
        assert_eq!(d.read("workflow.json"), invalid);
        fs::write(&path, &waiting).unwrap();
        assert_eq!(d.read(&state), original);
    } else {
        let token = pair(&ask);
        let snapshot = api(host, "GET", "/api/ask", &token, &Value::Null, 200);
        assert_eq!(snapshot["askId"], ask["askId"]);
        assert!(snapshot["receipt"].is_null());
        assert_eq!(
            snapshot["contract"]["questionGroups"][0]["questions"][0]["contextPath"],
            "answers.displayName"
        );
        assert!(
            original["contract"]["questionGroups"][0]["questions"][0]
                .get("contextPath")
                .is_none()
        );
        let receipt = api(
            host,
            "POST",
            "/api/submit",
            &token,
            &submission(&ask, "Ada", 0),
            200,
        );
        assert_eq!(receipt["consumerKind"], 0);
        assert_eq!(receipt["generation"], 1);
        args.extend(["--ask-id", ask["askId"].as_str().unwrap()]);
    }
    let applied = d.cli(&args, 0);
    wait_stopped(host);
    assert_eq!(applied.last().unwrap()["payload"]["status"], "completed");
    let done = d.read("workflow.json");
    assert_eq!(done["status"], "succeeded");
    assert_eq!(done["context"]["answers"]["displayName"], "Ada");
    let result = d.read(&state);
    assert_eq!(result["receipt"]["generation"], 1);
    assert!(result["appliedAtUtc"].is_string());
    assert!(
        done["operationLedger"]
            .as_object()
            .unwrap()
            .keys()
            .any(|k| k.starts_with("ask-"))
    );
    let replay = d.cli(&args, 0);
    assert_eq!(replay, applied);
    assert_eq!(done, d.read("workflow.json"));
    assert_eq!(d.read(&state), result);
    if offline {
        for (field, v) in [
            ("answers", json!({"name":{"value":"Grace"}})),
            ("operationId", json!("another")),
            ("expectedGeneration", json!(1)),
        ] {
            let mut changed = submission(&ask, "Ada", 0);
            changed[field] = v;
            d.write("response.json", &changed);
            d.cli(&args, 2);
            assert_eq!(done, d.read("workflow.json"));
            assert_eq!(d.read(&state), result);
        }
    }
}

#[test]
fn skill_ask_id_resumes_a_validated_http_submission() {
    workflow_receipt("skill", false)
}
#[test]
fn agent_ask_id_resumes_a_validated_http_submission() {
    workflow_receipt("agent", false)
}
#[test]
fn skill_offline_import_applies_and_replays_once() {
    workflow_receipt("skill", true)
}
#[test]
fn agent_offline_import_applies_and_replays_once() {
    workflow_receipt("agent", true)
}

#[test]
fn standalone_receipt_cannot_replace_a_workflow_receipt() {
    let d = Run::new();
    let file = d.path("workflow.json");
    let owned = d.start("skill");
    let solo = d.standalone(&contract());
    let token = pair(&solo);
    let (host, _) = pair_info(&solo);
    api(
        host,
        "POST",
        "/api/submit",
        &token,
        &submission(&solo, "Other", 0),
        200,
    );
    wait_stopped(host);
    let state = d.read(&state_path(&solo));
    let before = fs::read(&file).unwrap();
    let events = fs::read(format!("{file}.events.jsonl")).unwrap();
    d.write("foreign.json", &submission(&solo, "Other", 0));
    for (arg, id) in [
        ("--ask-id", solo["askId"].as_str().unwrap()),
        ("--offline-submission-file", "foreign.json"),
        ("--ask-id", "unknown-id"),
    ] {
        d.cli(&["skill", "resume", "--workflow-file", &file, arg, id], 2);
        assert_eq!(fs::read(&file).unwrap(), before);
        assert_eq!(fs::read(format!("{file}.events.jsonl")).unwrap(), events);
        assert_eq!(d.read(&state_path(&solo)), state);
        assert!(d.read(&state_path(&owned))["receipt"].is_null());
    }
    d.write("owned.json", &submission(&owned, "Ada", 0));
    d.cli(
        &[
            "skill",
            "resume",
            "--workflow-file",
            &file,
            "--offline-submission-file",
            "owned.json",
        ],
        0,
    );
    wait_stopped(pair_info(&owned).0);
}

#[test]
fn expired_unsubmitted_wait_reports_the_ask_id() {
    let d = Run::new();
    let ask = d.standalone(&contract());
    let id = ask["askId"].as_str().unwrap();
    let state = state_path(&ask);
    let mut expired = d.read(&state);
    expired["expiresAtUtc"] = json!("2000-01-01T00:00:00Z");
    d.write(&state, &expired);
    let error = d.cli(
        &["ask", "wait", "--ask-id", id, "--wait-timeout-seconds", "1"],
        2,
    );
    let message = error[0]["payload"]["message"].as_str().unwrap();
    assert!(message.contains(id) && message.contains("expired"));
    assert_eq!(d.read(&state), expired);
}

#[test]
fn http_upload_and_draft_bind_the_attachment_to_the_original_question() {
    let d = Run::new();
    let mut c = contract();
    let prompt = "File {{APP_SCRIPT}} </script> & <report>";
    c["questionGroups"][0]["questions"][0]["prompt"] = json!(prompt);
    let mut q = c["questionGroups"][0]["questions"][0].clone();
    q["type"] = json!("file");
    q["id"] = json!("file");
    q["constraints"] = json!({"maxAttachmentBytes":4,"allowedMediaTypes":["application/pdf"]});
    q.as_object_mut().unwrap().remove("defaultValue");
    c["questionGroups"][0]["questions"]
        .as_array_mut()
        .unwrap()
        .push(q);
    let ask = d.standalone(&c);
    let (host, _) = pair_info(&ask);
    let token = pair(&ask);
    let upload = |q: &str, m: &str, data: &[u8]| {
        request(
            host,
            "POST",
            &format!("/api/attachments/{q}"),
            &token,
            &format!(
                "Origin: http://{host}\r\nContent-Type: {m}\r\nX-Ask-Generation: 0\r\nX-File-Name: report.pdf\r\n"
            ),
            data,
        )
    };
    for (q, m, b) in [
        ("file", "text/plain", b"data".as_slice()),
        ("file", "application/pdf", b"extra"),
        ("name", "application/pdf", b"data"),
    ] {
        assert_eq!(upload(q, m, b).0, 422);
    }
    let (status, body) = upload("file", "application/pdf", b"data");
    assert_eq!(status, 201);
    let meta: Value = serde_json::from_slice(&body).unwrap();
    let id = meta["attachmentId"].as_str().unwrap();
    assert_eq!(meta["fileName"], "report.pdf");
    let (offline_status, bytes) = request(host, "GET", "/api/offline", &token, "", b"");
    assert_eq!(offline_status, 200);
    let html = String::from_utf8(bytes).unwrap();
    for expected in [
        "AskUserAnswerValidator",
        "Download answers",
        "ask-user-bootstrap",
        "report.pdf",
        "{{APP_SCRIPT}}",
        "connect-src 'none'",
    ] {
        assert!(html.contains(expected), "{expected}");
    }
    for forbidden in [
        "Save offline copy",
        "{{BOOTSTRAP}}",
        "{{STYLE}}",
        "{{VALIDATOR_SCRIPT}}",
        prompt,
        &token,
        pair_info(&ask).1,
    ] {
        assert!(
            !html.contains(forbidden),
            "unexpected private field or placeholder in offline form"
        );
    }
    let serialized = html
        .split_once("id=\"ask-user-bootstrap\">")
        .unwrap()
        .1
        .split_once("</script>")
        .unwrap()
        .0;
    let snapshot: Value = serde_json::from_str(serialized).unwrap();
    assert_eq!(
        snapshot["contract"]["questionGroups"][0]["questions"][0]["prompt"],
        prompt
    );
    assert_eq!(snapshot["attachments"], json!([meta]));
    assert!(snapshot.get("owner").is_none() && snapshot.get("receipt").is_none());
    assert_eq!(
        request(
            host,
            "GET",
            &format!("/api/attachments/{id}"),
            &token,
            "",
            b""
        ),
        (200, b"data".to_vec())
    );
    let wrong =
        json!({"expectedGeneration":0,"answers":{"name":{"value":"Ada","attachmentIds":[id]}}});
    api(host, "PUT", "/api/draft", &token, &wrong, 422);
    let mut body = submission(&ask, "Ada", 0);
    body["answers"]["file"] = json!({"attachmentIds":[id],"freeText":"note"});
    let draft = api(host, "PUT", "/api/draft", &token, &body, 200);
    assert_eq!(draft["generation"], 1);
    assert_eq!(draft["draftAnswers"], body["answers"]);
    assert_eq!(draft["attachments"], json!([meta]));
    assert_eq!(upload("file", "application/pdf", b"next").0, 409);
    body["expectedGeneration"] = json!(1);
    let receipt = api(host, "POST", "/api/submit", &token, &body, 200);
    assert_eq!(receipt["previousGeneration"], 1);
    assert_eq!(receipt["generation"], 2);
    assert_eq!(receipt["answers"][1]["attachments"], json!([meta]));
    wait_stopped(host);
    let result = d.cli(
        &["ask", "result", "--ask-id", ask["askId"].as_str().unwrap()],
        0,
    );
    assert_eq!(result[0]["payload"]["result"]["receipt"], receipt);
}

#[test]
fn nested_workflow_projection_preserves_optional_skips_and_draft_revision() {
    let d = Run::new();
    let file = d.path("workflow.json");
    let mut w = d.workflow("skill");
    w["nodes"]["start"]["correlationKeyPath"] = json!("request.key");
    w["context"]["request"]["key"] = json!("receipt-correlation");
    let tr = &mut w["nodes"]["ask"];
    let mut note = tr["userInput"]["questionGroups"][0]["questions"][0].clone();
    note["id"] = json!("note");
    note["required"] = json!(false);
    note["contextPath"] = json!("answers.note");
    tr["userInput"]["questionGroups"][0]["questions"]
        .as_array_mut()
        .unwrap()
        .push(note);
    tr["command"]["parameters"]["requiredInputs"] = json!(["answers.displayName", "answers.note"]);
    d.write("workflow.json", &w);
    let run = d.cli(&["skill", "run", "--workflow-file", &file], 3);
    let ask = &run.last().unwrap()["payload"]["endpoints"][0];
    let token = pair(ask);
    let (host, _) = pair_info(ask);
    api(
        host,
        "PUT",
        "/api/draft",
        &token,
        &submission(ask, "Ada", 0),
        200,
    );
    let mut input = submission(ask, "Ada", 1);
    input["answers"]["note"] =
        json!({"skipped":true,"value":null,"freeText":null,"attachmentIds":[]});
    d.write("answers.json", &input);
    let args = [
        "skill",
        "resume",
        "--workflow-file",
        &file,
        "--offline-submission-file",
        "answers.json",
    ];
    let waiting = d.read("workflow.json");
    let group = &waiting["activeWaitGroups"][0];
    assert_eq!(group["correlationKey"], "receipt-correlation");
    let state = d.read(&state_path(ask));
    assert_eq!(state["owner"]["correlationKey"], group["correlationKey"]);
    assert_eq!(state["owner"]["waitId"], group["entries"][0]["waitId"]);
    assert_eq!(state["owner"]["transitionId"], "ask");
    for key in [json!("changed"), Value::Null, json!(42)] {
        let mut changed = waiting.clone();
        changed["activeWaitGroups"][0]["correlationKey"] = key;
        d.write("workflow.json", &changed);
        d.cli(&args, 2);
        assert_eq!(d.read(&state_path(ask)), state);
        assert_eq!(d.read("workflow.json"), changed);
    }
    d.write("workflow.json", &waiting);
    let first = d.cli(&args, 0);
    wait_stopped(host);
    let applied = d.read("workflow.json");
    assert_eq!(
        applied["context"]["answers"]["answers"],
        json!({"displayName":"Ada","note":null})
    );
    let state = d.read(&state_path(ask));
    assert_eq!(state["receipt"]["previousGeneration"], 1);
    assert_eq!(state["receipt"]["generation"], 2);
    assert_eq!(state["receipt"]["answers"][1]["skipped"], true);
    assert_eq!(state["receipt"]["owner"], state["owner"]);
    assert_eq!(state["receipt"]["operationId"], input["operationId"]);
    assert_eq!(d.cli(&args, 0), first);
    assert_eq!(d.read("workflow.json"), applied);
    assert_eq!(d.read(&state_path(ask)), state);
}

#[test]
fn compile_rejects_unsupported_user_input_versions() {
    let d = Run::new();
    for version in [json!(2), json!(-1), json!("1"), Value::Null] {
        let mut w = d.workflow("skill");
        w["nodes"]["ask"]["userInput"]["version"] = version;
        d.write("workflow.json", &w);
        let result = d.cli(&["skill", "compile", "--workflow-file", "workflow.json"], 2);
        assert!(json!(result).to_string().contains("userInput/version"));
        assert_eq!(d.read("workflow.json"), w);
    }
}

fn mcp(dir: &Run, module: &str, tool: &str, arguments: Value) -> Value {
    use std::process::Stdio;
    let mut child = dir
        .command(&[module, "mcp", "stdio"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    for request in [
        json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","clientInfo":{"name":"ask-parity","version":"1"},"capabilities":{}}}),
        json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":tool,"arguments":arguments}}),
    ] {
        writeln!(stdin, "{request}").unwrap();
    }
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let lines = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str::<Value>(l).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[1]["id"], 2);
    assert!(lines[1].get("error").is_none(), "{}", lines[1]["error"]);
    let result = &lines[1]["result"];
    assert_ne!(result["isError"], true, "{}", result["content"][0]["text"]);
    serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
}

#[test]
fn native_mcp_resumes_live_ask_receipts_and_offline_imports() {
    for (module, prefix) in [("skill", "so"), ("agent", "ao")] {
        for offline in [false, true] {
            let dir = Run::new();
            let ask = dir.start(module);
            let file = dir.path("workflow.json");
            let status = mcp(
                &dir,
                module,
                &format!("{prefix}_get_workflow_status"),
                json!({"workflow_file":file,"operation_id":"current"}),
            );
            assert_eq!(status["pending_step_kind"], "AskUser");
            assert_eq!(status["ask_user_endpoints"], json!([]));
            let hint = status["skill_hint"].as_str().unwrap();
            for expected in [
                "AO ask_user_endpoints or SO ask_user envelope endpoints",
                "do not submit an agent-generated approval via HTTP",
                "--wait-for-ask",
                "wait_for_ask=true",
            ] {
                assert!(hint.contains(expected), "{expected}");
            }
            let (host, _) = pair_info(&ask);
            let mut args = json!({"operation_id":"mcp-resume","workflow_file":file});
            let value = if offline { "Grace" } else { "Ada" };
            let data = submission(&ask, value, 0);
            if offline {
                dir.write("input.json", &data);
                args["offline_submission_file"] = json!(dir.path("input.json"));
            } else {
                let token = pair(&ask);
                let receipt = api(host, "POST", "/api/submit", &token, &data, 200);
                assert_eq!(receipt["consumerKind"], 0);
                assert_eq!(receipt["owner"]["instanceId"], "ask.parity");
                assert_eq!(receipt["owner"]["transitionId"], "ask");
                args["ask_id"] = ask["askId"].clone();
                args["wait_for_ask"] = json!(true);
                args["wait_timeout_seconds"] = json!(5);
            }
            let applied = mcp(&dir, module, &format!("{prefix}_resume_workflow"), args);
            assert_eq!(applied["status"], "completed");
            assert!(applied.get("skill_hint").is_none());
            wait_stopped(host);
            let persisted = dir.read("workflow.json");
            assert_eq!(persisted["status"], "succeeded");
            assert_eq!(persisted["context"]["answers"]["displayName"], value);
            let state = dir.read(&state_path(&ask));
            assert!(state["appliedAtUtc"].is_string());
            assert_eq!(state["receipt"]["answers"][0]["value"], value);
        }
    }
}

#[test]
fn standalone_false_values_survive_receipt_round_trip_without_workflow_fields() {
    let dir = Run::new();
    let c = json!({"version":1,"questionGroups":[{"id":"g","title":"Inputs","questions":[{"id":"enabled","context":"Report","intent":"Display controls","prompt":"Show details?","type":"boolean","contextPath":"settings.enabled","required":true}]}]});
    let ask = dir.standalone(&c);
    let (host, _) = pair_info(&ask);
    let token = pair(&ask);
    let receipt = api(
        host,
        "POST",
        "/api/submit",
        &token,
        &json!({"expectedGeneration":0,"operationId":"submit","answers":{"enabled":{"value":false}}}),
        200,
    );
    assert_eq!(receipt["consumerKind"], 1);
    assert!(receipt.get("workflowInstanceId").is_none());
    assert!(receipt.get("transitionId").is_none());
    assert!(receipt["answers"][0].get("contextPath").is_none());
    assert_eq!(receipt["answers"][0]["value"], false);
    wait_stopped(host);
    let restored = dir.cli(
        &["ask", "result", "--ask-id", ask["askId"].as_str().unwrap()],
        0,
    );
    assert_eq!(restored[0]["payload"]["result"]["receipt"], receipt);
}

#[test]
fn skill_wire_frames_use_timestamp_utc_and_explicit_false_status_flags() {
    let dir = Run::new();
    dir.write("workflow.json", &dir.workflow("skill"));
    let path = dir.path("workflow.json");
    let out = dir.cli(&["skill", "status", "--workflow-file", &path], 0);
    let status = &out[0];
    assert_eq!(status["type"], "status");
    assert!(status["timestampUtc"].as_str().unwrap().ends_with("+00:00"));
    assert!(status.get("timestamp_utc").is_none());
    let payload = &status["payload"];
    assert_eq!(payload["workflow_file"], path);
    assert_eq!(payload["can_resume"], false);
    assert_eq!(payload["fresh_instance_required"], false);
    for legacy in ["workflowFile", "canResume", "freshInstanceRequired"] {
        assert!(payload.get(legacy).is_none());
    }
}

#[test]
fn mcp_and_so_result_file_envelopes_preserve_snake_case_fields() {
    for failed in [true, false] {
        let dir = Run::new();
        let mut w = dir.workflow("skill");
        let tr = &mut w["nodes"]["ask"];
        tr["stepKind"] = json!("waitResume");
        tr.as_object_mut().unwrap().remove("userInput");
        tr["command"]["parameters"] = json!({"requiredInputs":[]});
        if failed {
            tr["maxRetries"] = json!(1);
            w["nodes"]["start"]["groups"][0]["strategy"] = json!("whenAnyResponse");
        }
        dir.write("workflow.json", &w);
        let path = dir.path("workflow.json");
        dir.cli(&["skill", "run", "--workflow-file", &path], 3);
        let wait = dir.read("workflow.json")["activeWaitGroups"][0]["entries"][0]["waitId"].clone();
        let mut result = json!({"transition_id":"ask","wait_id":wait,"correlation_key":"corr-1","result_id":"result-1"});
        if failed {
            result["execution_error"] = json!("failed");
        } else {
            result["payload"] = json!({"ok":true});
        }
        dir.write("response.json", &result);
        if failed {
            dir.cli(
                &[
                    "skill",
                    "resume",
                    "--workflow-file",
                    &path,
                    "--result-file",
                    "response.json",
                    "--operation-id",
                    "typed",
                ],
                3,
            );
        } else {
            let response = mcp(
                &dir,
                "skill",
                "so_resume_workflow",
                json!({"workflow_file":path,"result_file":dir.path("response.json"),"operation_id":"typed"}),
            );
            assert_eq!(response["status"], "completed");
        }
        let persisted = dir.read("workflow.json");
        assert_eq!(
            persisted["status"],
            if failed {
                "waitingExternal"
            } else {
                "succeeded"
            }
        );
        if failed {
            assert_ne!(
                persisted["activeWaitGroups"][0]["entries"][0]["waitId"],
                wait
            );
        }
        let saved = &persisted["operationLedger"]["typed"]["request"]["result"];
        assert_eq!(saved, &result);
        assert!(saved.get("transitionId").is_none());
    }
}

#[test]
fn active_wait_launches_only_one_structured_unsubmitted_worker() {
    let dir = Run::new();
    let path = dir.path("workflow.json");
    let mut unstructured = dir.workflow("skill");
    unstructured["nodes"]["ask"]
        .as_object_mut()
        .unwrap()
        .remove("userInput");
    dir.write("unstructured.json", &unstructured);
    let run = dir.cli(&["skill", "run", "--workflow-file", "unstructured.json"], 3);
    assert!(!run.iter().any(|f| f["type"] == "ask_user"));
    assert!(!dir.0.join("store").exists());
    let ask = dir.start("skill");
    let count = || {
        fs::read_dir(dir.0.join("store"))
            .unwrap()
            .flatten()
            .filter(|e| e.path().join("state.json").is_file())
            .count()
    };
    assert_eq!(count(), 1);
    let repeat = || {
        let frames = dir.cli(&["skill", "run", "--workflow-file", &path], 3);
        assert!(!frames.iter().any(|f| f["type"] == "ask_user"));
        assert_eq!(count(), 1);
    };
    repeat();
    let token = pair(&ask);
    let (host, _) = pair_info(&ask);
    api(
        host,
        "POST",
        "/api/submit",
        &token,
        &submission(&ask, "Ada", 0),
        200,
    );
    wait_stopped(host);
    repeat();
    dir.cli(
        &[
            "skill",
            "resume",
            "--workflow-file",
            &path,
            "--ask-id",
            ask["askId"].as_str().unwrap(),
        ],
        0,
    );
    assert_eq!(count(), 1);
}

fn assert_private_record(d: &Run, ask: &Value, token: &str) {
    let path = d.0.join(state_path(ask));
    let bytes = fs::read_to_string(&path).unwrap();
    assert!(!bytes.contains(pair_info(ask).1));
    assert!(!bytes.contains(token));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode =
            |path: &std::path::Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&d.0.join("store")), 0o700);
        assert_eq!(mode(path.parent().unwrap()), 0o700);
        assert_eq!(mode(&path), 0o600);
    }
}

#[test]
fn two_workers_keep_drafts_private_across_fresh_cli_reads() {
    let dir = Run::new();
    let mut handle = fs::File::create(dir.0.join("unrelated")).unwrap();
    writeln!(handle, "before").unwrap();
    let a = dir.standalone(&contract());
    let b = dir.standalone(&contract());
    writeln!(handle, "running").unwrap();
    let ta = pair(&a);
    let tb = pair(&b);
    assert_ne!(a["askId"], b["askId"]);
    assert!(ta != tb);
    let original = dir.read(&state_path(&b));
    let body = submission(&a, "Ada", 0);
    let saved = api(pair_info(&a).0, "PUT", "/api/draft", &ta, &body, 200);
    assert_eq!(saved["generation"], 1);
    assert_eq!(saved["draftAnswers"], body["answers"]);
    assert_eq!(dir.read(&state_path(&b)), original);
    for (ask, own, other, value, generation) in
        [(&a, &ta, &tb, "Ada", 1), (&b, &tb, &ta, "Grace", 0)]
    {
        let host = pair_info(ask).0;
        let id = ask["askId"].as_str().unwrap();
        let view = dir.cli(&["ask", "result", "--ask-id", id], 0);
        let result = &view[0]["payload"]["result"];
        assert_eq!(result["askId"], id);
        assert_eq!(result["generation"], generation);
        assert_eq!(result["submitted"], false);
        assert_private_record(&dir, ask, own);
        let previous = dir.read(&state_path(ask));
        let answers = if generation == 1 {
            body["answers"].clone()
        } else {
            json!({})
        };
        assert_eq!(previous["draftAnswers"], answers);
        let input = submission(ask, value, generation);
        for (method, endpoint) in [
            ("GET", "/api/ask"),
            ("GET", "/api/offline"),
            ("PUT", "/api/draft"),
            ("POST", "/api/submit"),
        ] {
            api(host, method, endpoint, other, &input, 401);
            assert_eq!(dir.read(&state_path(ask)), previous);
        }
        let restored = api(host, "GET", "/api/ask", own, &Value::Null, 200);
        assert_eq!(restored["draftAnswers"], answers);
        assert_eq!(restored["generation"], generation);
    }
    for (ask, own, value, generation) in [(&a, &ta, "Ada", 1), (&b, &tb, "Grace", 0)] {
        let host = pair_info(ask).0;
        let receipt = api(
            host,
            "POST",
            "/api/submit",
            own,
            &submission(ask, value, generation),
            200,
        );
        assert_eq!(receipt["answers"][0]["value"], value);
        assert_eq!(receipt["previousGeneration"], generation);
        wait_stopped(host);
        assert_private_record(&dir, ask, own);
    }
    writeln!(handle, "after").unwrap();
    drop(handle);
    assert_eq!(
        fs::read_to_string(dir.0.join("unrelated")).unwrap(),
        "before\nrunning\nafter\n"
    );
}

#[test]
fn reopened_workflow_uses_the_original_wait_and_rejects_another_owner() {
    let d = Run::new();
    let mut records = Vec::new();
    for (version, file) in [(0, "first.json"), (1, "second.json")] {
        let mut w = d.workflow("skill");
        w["version"] = json!(version);
        w["nodes"]["start"]["correlationKeyPath"] = json!("request.key");
        w["context"]["request"]["key"] = json!("ask-correlation");
        d.write(file, &w);
        let run = ["skill", "run", "--workflow-file", file];
        let response = d.cli(&run, 3);
        let ask = response.last().unwrap()["payload"]["endpoints"][0].clone();
        let token = pair(&ask);
        let waiting = d.read(file);
        let entry = &waiting["activeWaitGroups"][0]["entries"][0];
        let state = d.read(&state_path(&ask));
        assert_eq!(entry["askId"], ask["askId"]);
        assert_eq!(entry["waitId"], state["owner"]["waitId"]);
        assert_eq!(state["owner"]["correlationKey"], "ask-correlation");
        assert_eq!(state["owner"]["transitionId"], "ask");
        assert_private_record(&d, &ask, &token);
        let again = d.cli(&run, 3);
        assert!(!again.iter().any(|row| row["type"] == "ask_user"));
        assert_eq!(d.read(file), waiting);
        assert_eq!(d.read(&state_path(&ask)), state);
        let host = pair_info(&ask).0;
        api(
            host,
            "POST",
            "/api/submit",
            &token,
            &submission(&ask, file, 0),
            200,
        );
        wait_stopped(host);
        assert_private_record(&d, &ask, &token);
        records.push((file, waiting, ask));
    }
    assert_ne!(records[0].2["askId"], records[1].2["askId"]);
    assert_ne!(
        records[0].1["activeWaitGroups"][0]["entries"][0]["waitId"],
        records[1].1["activeWaitGroups"][0]["entries"][0]["waitId"]
    );
    for (i, (file, waiting, ask)) in records.iter().enumerate() {
        let other = &records[1 - i].2;
        let state = d.read(&state_path(ask));
        let resume = |id: &str, exit| {
            d.cli(
                &["skill", "resume", "--workflow-file", file, "--ask-id", id],
                exit,
            )
        };
        let original = ask["askId"].as_str().unwrap();
        resume(other["askId"].as_str().unwrap(), 2);
        assert_eq!(d.read(file), *waiting);
        for (path, replacement) in [
            ("/activeWaitGroups/0/correlationKey", json!("other")),
            (
                "/activeWaitGroups/0/entries/0/waitId",
                json!("another-wait"),
            ),
            (
                "/activeWaitGroups/0/entries/0/askId",
                other["askId"].clone(),
            ),
        ] {
            let mut mismatch = waiting.clone();
            *mismatch.pointer_mut(path).unwrap() = replacement;
            d.write(file, &mismatch);
            resume(
                mismatch["activeWaitGroups"][0]["entries"][0]["askId"]
                    .as_str()
                    .unwrap(),
                2,
            );
            assert_eq!(d.read(file), mismatch);
            assert_eq!(d.read(&state_path(ask)), state);
        }
        d.write(file, waiting);
        resume(original, 0);
        let completed = d.read(file);
        assert_eq!(completed["status"], "succeeded");
        assert_eq!(
            completed["context"]["answers"]["answers"]["displayName"],
            *file
        );
        assert!(d.read(&state_path(ask))["appliedAtUtc"].is_string());
    }
}
