use super::*;

fn question(kind: &str) -> Value {
    json!({"id":kind,"type":kind,"context":"Project input","intent":"Collect input","prompt":"Choose","contextPath":format!("answers.{kind}"),"required":true})
}

fn choice(kind: &str, values: &[&str]) -> Value {
    let mut q = question(kind);
    q["options"] = json!(
        values
            .iter()
            .map(|v| json!({"value":v,"label":v}))
            .collect::<Vec<_>>()
    );
    q
}

fn contract(items: Vec<Value>) -> Value {
    json!({"version":1,"questionGroups":[{"id":"g","title":"Questions","questions":items}]})
}

fn transition(q: Value) -> Value {
    json!({"stepKind":"askUser","command":{"parameters":{"requiredInputs":[q["contextPath"]]}},"userInput":contract(vec![q])})
}

fn validate_one(q: Value, answer: Value) -> super::super::Result<Value> {
    let answers = json!({(q["id"].as_str().unwrap()):answer});
    Ok(validate_answers_with_attachments(&contract(vec![q]), &answers, &json!([]))?.remove(0))
}

fn upload_metadata(kind: &str) -> Value {
    json!({"questionId":kind,"attachmentId":format!("{kind}-1"),"length":1,"sha256":"a".repeat(64),"mediaType":if kind=="audio" {"audio/wav"} else {"application/pdf"}})
}

#[test]
fn typed_and_unstructured_contracts_round_trip_independently() {
    let schema: Value =
        serde_json::from_str(include_str!("../native/workflow.schema.json")).unwrap();
    assert!(
        schema["nodeFields"]["command"]
            .as_array()
            .unwrap()
            .contains(&json!("userInput"))
    );
    assert_eq!(
        schema["allowedValues"]["userInputQuestionType"],
        json!([
            "singleChoice",
            "multipleChoice",
            "text",
            "number",
            "boolean",
            "file",
            "audio"
        ])
    );
    assert_eq!(
        schema["userInputQuestionMarkdownFields"],
        json!(["prompt", "context", "intent", "helpText"])
    );
    assert_eq!(
        schema["userInputQuestionOptionalDisplayFieldTypes"],
        json!({
            "helpText":"string|null",
            "mermaidContent":"string|null",
            "svgContent":"string|null",
            "imageUrl":"string|null",
            "imageAlt":"string|null"
        })
    );
    let mut text = question("text");
    text["defaultValue"] = json!("Ada");
    text["constraints"] = json!({"minLength":1,"maxLength":80,"allowedMediaTypes":[]});
    text["helpText"] = json!("## Extra context");
    text["mermaidContent"] = json!("flowchart LR\nA[Start] --> B[Done]");
    text["svgContent"] = json!("<svg xmlns=\"http://www.w3.org/2000/svg\"/>");
    text["imageUrl"] = json!("file:///tmp/reference.png");
    text["imageAlt"] = json!("Reference image");
    let mut tr = transition(text);
    tr["command"]["parameters"]["requiredInputs"] = json!(["answers.text", "answers.singleChoice"]);
    tr["userInput"]["questionGroups"][0]["questions"]
        .as_array_mut()
        .unwrap()
        .push(choice("singleChoice", &["Blue"]));
    let source = json!([tr,{"stepKind":"askUser","command":{}}]);
    let decoded: Value = serde_json::from_slice(&serde_json::to_vec(&source).unwrap()).unwrap();
    assert_eq!(decoded, source);
    for tr in decoded.as_array().unwrap() {
        validate_workflow_contract(tr).unwrap();
    }
    let mut clone = decoded[0]["userInput"].clone();
    validate_contract(&mut clone).unwrap();
    let qs = &mut clone["questionGroups"][0]["questions"];
    assert!(qs[0].get("contextPath").is_none());
    qs[0]["prompt"] = json!("Changed");
    qs[0]["constraints"]["allowedMediaTypes"] = json!(["audio/*"]);
    qs[1]["options"][0]["label"] = json!("Changed");
    let original = &decoded[0]["userInput"]["questionGroups"][0]["questions"];
    assert_eq!(original[0]["contextPath"], "answers.text");
    assert_eq!(original[0]["defaultValue"], "Ada");
    assert_eq!(original[0]["prompt"], "Choose");
    assert_eq!(original[0]["constraints"]["allowedMediaTypes"], json!([]));
    assert_eq!(original[0]["helpText"], "## Extra context");
    assert_eq!(
        original[0]["mermaidContent"],
        "flowchart LR\nA[Start] --> B[Done]"
    );
    assert_eq!(
        original[0]["svgContent"],
        "<svg xmlns=\"http://www.w3.org/2000/svg\"/>"
    );
    assert_eq!(original[0]["imageUrl"], "file:///tmp/reference.png");
    assert_eq!(original[0]["imageAlt"], "Reference image");
    assert_eq!(original[1]["options"][0]["label"], "Blue");
}

#[test]
fn optional_display_fields_accept_only_strings_or_null() {
    for field in [
        "helpText",
        "mermaidContent",
        "svgContent",
        "imageUrl",
        "imageAlt",
    ] {
        let mut q = question("text");
        q[field] = Value::Null;
        validate_contract(&mut contract(vec![q.clone()])).unwrap();
        q[field] = json!(17);
        assert!(
            validate_contract(&mut contract(vec![q]))
                .unwrap_err()
                .to_string()
                .contains(field),
            "{field}"
        );
    }
}

#[test]
fn rich_content_policies_allow_offline_local_images_but_block_network_images() {
    assert!(LIVE_CSP.contains("img-src 'self' data: file: http: https:"));
    assert!(OFFLINE_CSP.contains("img-src data: file:"));
    assert!(!OFFLINE_CSP.contains("http:"));
}

#[test]
fn offline_document_uses_local_image_policy_and_escapes_question_markup() {
    let mut q = question("text");
    q["context"] = json!("</script><img src=x>");
    let html = offline_document(&json!({
        "askId":"offline-smoke",
        "generation":1,
        "contract":contract(vec![q])
    }));
    assert!(html.contains(&format!("content=\"{OFFLINE_CSP}\"")));
    assert!(html.contains(r"\u003c/script\u003e\u003cimg"));
    assert!(!html.contains("</script><img"));
}

#[test]
fn wrong_step_version_and_hint_types_fail_validation() {
    let mut tr = transition(question("text"));
    for kind in ["plan", "waitResume", "subagentCall", "modelThink"] {
        tr["stepKind"] = json!(kind);
        assert!(
            validate_workflow_contract(&tr)
                .unwrap_err()
                .to_string()
                .contains("/userInput")
        );
    }
    tr["stepKind"] = json!("askUser");
    for version in [json!(2), json!(0), json!("1"), Value::Null] {
        tr["userInput"]["version"] = version;
        assert!(
            validate_workflow_contract(&tr)
                .unwrap_err()
                .to_string()
                .contains("/userInput/version")
        );
    }
    tr["userInput"]["version"] = json!(1);
    for hint in [json!(42), json!(false), json!({}), json!([])] {
        tr["command"]["parameters"]["skillHint"] = hint;
        assert!(
            validate_workflow_contract(&tr)
                .unwrap_err()
                .to_string()
                .contains("command/parameters/skillHint")
        );
    }
}

#[test]
fn groups_questions_and_paths_have_distinct_identities() {
    let mut tr = transition(question("text"));
    let g = tr["userInput"]["questionGroups"][0].clone();
    tr["userInput"]["questionGroups"]
        .as_array_mut()
        .unwrap()
        .push(g);
    assert!(
        validate_workflow_contract(&tr)
            .unwrap_err()
            .to_string()
            .contains("group")
    );
    tr["userInput"]["questionGroups"][1]["id"] = json!("next");
    assert!(
        validate_workflow_contract(&tr)
            .unwrap_err()
            .to_string()
            .contains("question id")
    );
    tr["userInput"]["questionGroups"][1]["questions"][0]["id"] = json!("next");
    for path in [
        "answers.text",
        "answers",
        "answers.text.sub",
        "answers..empty",
        "",
        "unbound",
    ] {
        tr["command"]["parameters"]["requiredInputs"] = if path == "unbound" {
            json!(["answers.text"])
        } else {
            json!(["answers.text", path])
        };
        tr["userInput"]["questionGroups"][1]["questions"][0]["contextPath"] = json!(path);
        assert!(
            validate_workflow_contract(&tr)
                .unwrap_err()
                .to_string()
                .contains("contextPath"),
            "{path}"
        );
    }
}

#[test]
fn choice_defaults_must_match_kind_selection_bounds_and_declared_values() {
    let mut q = choice("multipleChoice", &["red", "blue"]);
    q["multiple"] = json!(false);
    assert!(validate_contract(&mut contract(vec![q.clone()])).is_err());
    q["multiple"] = json!(true);
    q["constraints"] = json!({"minSelections":2,"maxSelections":1});
    assert!(validate_contract(&mut contract(vec![q.clone()])).is_err());
    q["constraints"] = json!({"minSelections":1,"maxSelections":1});
    for v in [
        json!(["missing"]),
        json!(["blue", "blue"]),
        json!(["red", "blue"]),
        json!("red"),
        json!([]),
    ] {
        q["defaultValue"] = v;
        assert!(
            validate_contract(&mut contract(vec![q.clone()]))
                .unwrap_err()
                .to_string()
                .contains("defaultValue")
        );
    }
    q["defaultValue"] = json!(["red"]);
    validate_contract(&mut contract(vec![q])).unwrap();
}

#[test]
fn typed_defaults_are_bound_checked_but_never_answer_a_question() {
    for (kind, c, d) in [
        ("text", json!({"maxLength":1}), json!("😀")),
        ("number", json!({"maximum":5}), json!(6)),
        ("boolean", json!({}), json!("true")),
        ("file", json!({}), json!("file-1")),
        ("audio", json!({}), json!([])),
    ] {
        let mut q = question(kind);
        q["defaultValue"] = d;
        q["constraints"] = c;
        assert!(
            validate_workflow_contract(&transition(q)).is_err(),
            "{kind}"
        );
    }
    let mut required = question("text");
    required["defaultValue"] = json!("prefill");
    let mut optional = question("boolean");
    optional["required"] = json!(false);
    let c = contract(vec![required, optional]);
    let validate = |v| validate_answers_with_attachments(&c, &v, &json!([]));
    for v in [
        json!({}),
        json!({"text":{"value":"typed"}}),
        json!({"boolean":{"skipped":true}}),
        json!({"text":{"skipped":true},"boolean":{"skipped":true}}),
    ] {
        assert!(validate(v).is_err());
    }
    let rows = validate(json!({"text":{"value":"typed"},"boolean":{"skipped":true}})).unwrap();
    assert_eq!(rows[0]["value"], "typed");
    assert_eq!(rows[1]["skipped"], true);
    assert!(project_answer("boolean", &rows[1]).is_null());
}

#[test]
fn choice_limits_count_other_exactly_once() {
    for (kind, values, n) in [
        ("multipleChoice", vec!["red"], 3),
        ("multipleChoice", vec![], 2),
        ("multipleChoice", vec!["red", "blue"], 4),
        ("singleChoice", vec!["red", "blue"], 2),
    ] {
        for k in ["minSelections", "maxSelections"] {
            let mut q = choice(kind, &values);
            q["constraints"] = json!({(k):n});
            assert!(
                validate_workflow_contract(&transition(q))
                    .unwrap_err()
                    .to_string()
                    .contains("distinct options")
            );
        }
    }
    let mut q = choice("multipleChoice", &[]);
    q["constraints"] = json!({"minSelections":1,"maxSelections":1});
    validate_workflow_contract(&transition(q.clone())).unwrap();
    for other in [
        json!({"freeText":"other"}),
        json!({"value":null,"freeText":"other"}),
        json!({"value":[],"freeText":"other"}),
    ] {
        let row = validate_one(q.clone(), other).unwrap();
        assert_eq!(project_answer("multipleChoice", &row), json!(["other"]));
    }
}

#[test]
fn all_seven_typed_answers_follow_question_order_and_bind_uploads() {
    let mut qs = vec![
        choice("singleChoice", &["red", "blue"]),
        choice("multipleChoice", &["a", "b", "c"]),
    ];
    qs.extend(["text", "number", "boolean", "file", "audio"].map(question));
    for (q, c) in qs[1..4].iter_mut().zip([
        json!({"minSelections":1,"maxSelections":2}),
        json!({"minLength":1,"maxLength":20}),
        json!({"minimum":1,"maximum":10}),
    ]) {
        q["constraints"] = c;
    }
    let mut c = contract(qs);
    validate_contract(&mut c).unwrap();
    let a = json!({"audio":{"attachmentIds":["audio-1"]},"file":{"attachmentIds":["file-1"]},"singleChoice":{"value":"blue"},"multipleChoice":{"value":["a","b"]},"text":{"value":"Ada"},"number":{"value":5},"boolean":{"value":true}});
    let rows = validate_answers_with_attachments(
        &c,
        &a,
        &json!([upload_metadata("file"), upload_metadata("audio")]),
    )
    .unwrap();
    for (row, kind) in rows.iter().zip([
        "singleChoice",
        "multipleChoice",
        "text",
        "number",
        "boolean",
        "file",
        "audio",
    ]) {
        assert_eq!(row["questionId"], kind);
        if matches!(kind, "file" | "audio") {
            let attachment = project_answer(kind, row);
            assert_eq!(attachment, upload_metadata(kind));
            assert_eq!(attachment["sha256"].as_str().unwrap().len(), 64);
        } else {
            assert_eq!(row["value"], a[kind]["value"]);
        }
    }
    assert_eq!(rows.len(), 7);
}

#[test]
fn typed_and_free_text_overrides_project_by_type() {
    for (kind, value) in [("number", json!(5)), ("boolean", json!(false))] {
        let note = json!({"value":value,"freeText":"measured manually"});
        let row = validate_one(question(kind), note.clone()).unwrap();
        assert_eq!(project_answer(kind, &row), note);
    }
    for kind in ["number", "boolean", "singleChoice", "audio", "file"] {
        let row = validate_one(question(kind), json!({"freeText":"unknown"})).unwrap();
        assert!(row["value"].is_null());
        assert_eq!(project_answer(kind, &row), "unknown");
    }
    let mut q = choice("multipleChoice", &["a", "b"]);
    q["constraints"] = json!({"minSelections":2,"maxSelections":2});
    let row = validate_one(q, json!({"value":["a"],"freeText":"custom"})).unwrap();
    assert_eq!(row["value"], json!(["a"]));
    assert_eq!(
        project_answer("multipleChoice", &row),
        json!(["a", "custom"])
    );
    for kind in ["file", "audio"] {
        let attachment = upload_metadata(kind);
        let rows = validate_answers_with_attachments(
            &contract(vec![question(kind)]),
            &json!({(kind):{"attachmentIds":[attachment["attachmentId"]],"freeText":"note"}}),
            &json!([attachment]),
        )
        .unwrap();
        assert_eq!(
            project_answer(kind, &rows[0]),
            json!({"attachment":attachment,"freeText":"note"})
        );
    }
}

#[test]
fn invalid_answers_are_rejected_independently_including_in_drafts() {
    let mut q = question("text");
    q["constraints"] = json!({"minLength":3});
    let mut n = question("number");
    n["constraints"] = json!({"minimum":1,"maximum":10});
    let c = contract(vec![
        choice("singleChoice", &["yes", "no"]),
        q,
        n,
        question("file"),
    ]);
    for a in [
        json!({"singleChoice":{"value":"maybe"}}),
        json!({"text":{"value":"x"}}),
        json!({"file":{"attachmentIds":["unknown"]}}),
        json!({"unknown":{"value":true}}),
        json!({"number":{"value":0,"freeText":"outside"}}),
        json!({"number":{"value":11}}),
    ] {
        assert!(validate_answers(&c, &a, &json!([]), false).is_err(), "{a}");
    }
    let mut mismatch = upload_metadata("file");
    mismatch["questionId"] = json!("text");
    assert!(
        validate_answers(
            &c,
            &json!({"file":{"attachmentIds":["file-1"]}}),
            &json!([mismatch]),
            false
        )
        .is_err()
    );
}

#[test]
fn malformed_upload_ids_hashes_lengths_and_media_are_rejected() {
    for value in [Value::Null, json!([null]), json!([1]), json!([""])] {
        assert!(validate_one(question("file"), json!({"attachmentIds":value})).is_err());
    }
    let c = contract(vec![question("file")]);
    let a = json!({"file":{"attachmentIds":["file-1"]}});
    assert!(validate_answers_with_attachments(&c, &a, &json!([null])).is_err());
    for (key, v) in [
        ("sha256", Value::Null),
        ("sha256", json!("x".repeat(64))),
        ("sha256", json!("1".repeat(63))),
        ("length", json!(0)),
        ("mediaType", json!("text/")),
        ("mediaType", json!("no slash")),
    ] {
        let mut m = upload_metadata("file");
        m[key] = v;
        assert!(
            validate_answers_with_attachments(&c, &a, &json!([m])).is_err(),
            "{key}"
        );
    }
    for (kind, v) in [
        ("text", json!("Ada")),
        ("number", json!(1)),
        ("boolean", json!(true)),
    ] {
        for ids in [Value::Null, json!(["file-1"])] {
            assert!(
                validate_one(question(kind), json!({"value":v,"attachmentIds":ids})).is_err(),
                "{kind}"
            );
        }
    }
}

#[test]
fn other_cannot_conflict_with_selected_values_or_blank_out_required_types() {
    for kind in [
        "number",
        "boolean",
        "singleChoice",
        "multipleChoice",
        "file",
        "audio",
    ] {
        assert!(
            validate_one(question(kind), json!({"freeText":"  "})).is_err(),
            "{kind}"
        );
    }
    let mut q = choice("multipleChoice", &["a", "b"]);
    q["constraints"] = json!({"maxSelections":1});
    assert!(validate_one(q, json!({"value":["a"],"freeText":"b"})).is_err());
    assert!(
        validate_one(
            choice("singleChoice", &["a"]),
            json!({"value":"a","freeText":"b"})
        )
        .is_err()
    );
    for other in ["a", "b", "c"] {
        assert!(
            validate_one(
                choice("multipleChoice", &["a", "b", "c"]),
                json!({"value":[other],"freeText":other})
            )
            .is_err()
        );
    }
}

struct TempStore(PathBuf);
impl TempStore {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("ask-parity-{}", random_hex(12).unwrap()));
        apply_private_directory(&dir).unwrap();
        Self(dir)
    }
    fn bootstrap(&self, id: &str, owner: Value) -> WorkerBootstrap {
        WorkerBootstrap {
            ask_id: id.into(),
            root: self.0.clone(),
            contract: contract(vec![question("text")]),
            owner,
            created_at: now_seconds(),
            expires_at: now_seconds() + 60,
            pairing_code: random_hex(32).unwrap(),
        }
    }
    fn state(&self, id: &str, owner: Value) -> Value {
        apply_private_directory(&self.0.join(id)).unwrap();
        make_initial_state(&self.bootstrap(id, owner))
    }
    fn create(&self, id: &str, owner: Value) -> Value {
        let state = self.state(id, owner);
        store::save(&self.0, &state, true, &store::DEFAULT).unwrap();
        state
    }
    fn read(&self, id: &str) -> Value {
        read_state(&self.0, id).unwrap()
    }
}
impl Drop for TempStore {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn native_worker_command_and_startup_failure_cleanup() {
    for app in ["loom", "loom.exe"] {
        let absolute = std::env::temp_dir().join(app);
        let command = worker_command(&absolute);
        assert_eq!(command.get_program(), absolute.as_os_str());
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            ["--ask-user-worker"]
        );
    }
    let root = TempStore::new();
    let missing = root.0.join("missing");
    let bootstrap = root.bootstrap("failed", Value::Null);
    for bad in [&missing, &root.0, &root.0.join("other").join("missing")] {
        assert!(launch_worker(&bootstrap, bad).is_err());
        assert_eq!(fs::read_dir(&root.0).unwrap().count(), 0);
    }
    let existing = root.create("failed", Value::Null);
    assert!(launch_worker(&bootstrap, &missing).is_err());
    assert_eq!(root.read("failed"), existing);
}

#[test]
fn isolated_drafts_survive_restart_and_reject_stale_unknown_and_invalid_writes() {
    let dir = TempStore::new();
    let mut a = dir.create("first", Value::Null);
    let b = dir.create("second", Value::Null);
    let answers = json!({"text":{"value":"Ada"}});
    store::draft(&dir.0, &mut a, 0, &answers).unwrap();
    let mut restored = dir.read("first");
    assert_eq!(restored["generation"], 1);
    assert_eq!(restored["draftAnswers"], answers);
    assert_eq!(dir.read("second"), b);
    assert_eq!(b["draftAnswers"], json!({}));
    for (generation, values) in [
        (0, answers),
        (2, json!({})),
        (1, json!({"bad":{"value":true}})),
        (1, json!({"text":{"value":42}})),
    ] {
        assert!(store::draft(&dir.0, &mut restored, generation, &values).is_err());
        assert_eq!(dir.read("first"), a);
    }
}

#[test]
fn active_limits_count_unapplied_workflows_and_release_submitted_standalone_sessions() {
    let limits = store::Limits {
        active: 1,
        ..store::DEFAULT
    };
    for owner in [Value::Null, json!({"waitId":"first"})] {
        let dir = TempStore::new();
        let state = dir.create("first", owner.clone());
        let next = dir.state("next", Value::Null);
        let create = || store::save(&dir.0, &next, true, &limits);
        assert!(
            create()
                .unwrap_err()
                .to_string()
                .contains("active ask limit")
        );
        let receipt =
            store::submit(&dir.0, &state, 0, "send", &json!({"text":{"value":"Ada"}})).unwrap();
        assert_eq!(dir.read("first")["receipt"], receipt);
        if owner.is_null() {
            assert!(store::mark_applied(&dir.0, "first").is_err());
        } else {
            assert!(
                create()
                    .unwrap_err()
                    .to_string()
                    .contains("active ask limit")
            );
            store::mark_applied(&dir.0, "first").unwrap();
            let applied = dir.read("first");
            assert!(applied["appliedAtUtc"].is_string());
            store::mark_applied(&dir.0, "first").unwrap();
            assert_eq!(dir.read("first"), applied);
        }
        create().unwrap();
        assert_eq!(dir.read("next"), next);
        assert!(store::save(&dir.0, &dir.state("third", Value::Null), true, &limits).is_err());
    }
}

#[test]
fn replay_is_bound_to_generation_operation_and_payload() {
    let dir = TempStore::new();
    let state = dir.create("session", json!({"waitId":"first"}));
    let a = json!({"text":{"value":"Ada"}});
    let receipt = store::submit(&dir.0, &state, 0, "send", &a).unwrap();
    let saved = dir.read("session");
    let replay = store::submit(&dir.0, &saved, 0, "send", &a).unwrap();
    assert_eq!(replay, receipt);
    for (expected, op, values) in [
        (1, "send", a.clone()),
        (0, "send-again", a),
        (0, "send", json!({"text":{"value":"Grace"}})),
    ] {
        assert!(store::submit(&dir.0, &saved, expected, op, &values).is_err());
        assert_eq!(dir.read("session"), saved);
    }
    let mut snapshot = saved.clone();
    assert!(store::draft(&dir.0, &mut snapshot, 1, &json!({})).is_err());
    for field in [
        "integrityHash",
        "requestHash",
        "previousGeneration",
        "operationId",
        "askId",
        "generation",
        "consumerKind",
    ] {
        let mut altered = saved.clone();
        altered["receipt"][field] = json!("changed");
        write_private_atomic(&state_path(&dir.0, "session").unwrap(), &altered).unwrap();
        assert!(read_state(&dir.0, "session").is_err(), "{field}");
    }
}

#[test]
fn competing_submissions_have_a_single_winner() {
    let dir = TempStore::new();
    dir.create("shared", Value::Null);
    let barrier = std::sync::Barrier::new(2);
    let results = std::thread::scope(|scope| {
        let handles = ["Ada", "Grace"].map(|name| {
            let barrier = &barrier;
            let dir = &dir;
            scope.spawn(move || {
                barrier.wait();
                let Ok(_guard) = lock_submission(&dir.0, "shared") else {
                    return false;
                };
                let state = dir.read("shared");
                store::submit(&dir.0, &state, 0, name, &json!({"text":{"value":name}})).is_ok()
            })
        });
        handles.map(|h| h.join().unwrap())
    });
    assert_eq!(results.into_iter().filter(|ok| *ok).count(), 1);
    let saved = dir.read("shared");
    assert_eq!(saved["generation"], 1);
    assert!(matches!(
        saved["receipt"]["answers"][0]["value"].as_str(),
        Some("Ada" | "Grace")
    ));
}

#[test]
fn attachment_metadata_is_persisted_verified_and_bound_to_the_question() {
    let dir = TempStore::new();
    let mut state = dir.state("files", Value::Null);
    state["contract"] = contract(vec![question("file"), question("audio")]);
    let bytes = b"local example";
    let file = attachments::store(
        &dir.0,
        "files",
        &state["contract"],
        "file",
        "a.pdf",
        "application/pdf",
        bytes,
    )
    .unwrap();
    state["attachments"] = json!([file]);
    store::save(&dir.0, &state, true, &store::DEFAULT).unwrap();
    let id = file["attachmentId"].as_str().unwrap();
    let (metadata, restored) = attachments::read(&dir.0, "files", id).unwrap();
    assert_eq!(metadata, file);
    assert_eq!(restored, bytes);
    assert_eq!(dir.read("files")["attachments"], json!([file]));
    assert!(
        store::draft(
            &dir.0,
            &mut state,
            0,
            &json!({"audio":{"attachmentIds":[id]}})
        )
        .is_err()
    );
    let answers = json!({"file":{"attachmentIds":[id]},"audio":{"freeText":"unavailable"}});
    let receipt = store::submit(&dir.0, &state, 0, "send", &answers).unwrap();
    assert_eq!(receipt["answers"][0]["attachments"], json!([file]));
    assert_eq!(dir.read("files")["receipt"], receipt);
    let path = dir.0.join("files").join("attachments").join(id);
    for replacement in [b"short".as_slice(), b"changed bytes", b"longer replacement"] {
        fs::write(&path, replacement).unwrap();
        assert!(attachments::verified_bytes(&dir.0, "files", &file).is_err());
        assert!(read_state(&dir.0, "files").is_err());
    }
}

#[test]
fn attachment_store_accepts_fifty_mib_while_http_keeps_its_documented_limit() {
    let dir = TempStore::new();
    let mut state = dir.state("files", Value::Null);
    state["contract"] = contract(vec![question("file")]);
    let size = 50 * 1024 * 1024;
    let bytes = vec![0u8; size + 1];
    let upload = |b: &[u8]| {
        attachments::store(
            &dir.0,
            "files",
            &state["contract"],
            "file",
            "large.bin",
            "application/octet-stream",
            b,
        )
    };
    assert!(upload(&bytes).is_err());
    assert!(upload(&[]).is_err());
    let attachment = upload(&bytes[..size]).unwrap();
    assert_eq!(attachment["length"], size);
    state["attachments"] = json!([attachment]);
    store::save(&dir.0, &state, true, &store::DEFAULT).unwrap();
    assert_eq!(dir.read("files")["attachments"], json!([attachment]));
    assert_eq!(MAX_HTTP_BODY_BYTES, 16 * 1024 * 1024);
    for length in [MAX_HTTP_BODY_BYTES + 1, size, size + 1] {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        write!(
            client,
            "POST /api/attachments/file HTTP/1.1\r\nContent-Length: {length}\r\n\r\n"
        )
        .unwrap();
        let (mut stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        assert_eq!(
            read_http_request(&mut stream).err().unwrap(),
            "HTTP body exceeds limit"
        );
    }
}

#[test]
fn upload_limits_check_types_bounds_and_media_patterns() {
    let dir = TempStore::new();
    let mut file = question("file");
    file["constraints"] = json!({"allowedMediaTypes":["application/pdf"],"maxAttachmentBytes":3});
    let mut audio = question("audio");
    audio["constraints"] = json!({"allowedMediaTypes":["audio/*"],"maxAttachmentBytes":3});
    let c = contract(vec![file, audio, question("text")]);
    let upload = |q, m, b: &[u8]| attachments::store(&dir.0, "files", &c, q, "example", m, b);
    for (q, m) in [
        ("audio", "image/png"),
        ("audio", "audio/"),
        ("file", "text/plain"),
        ("text", "audio/aac"),
        ("missing", "application/pdf"),
    ] {
        assert!(upload(q, m, b"123").is_err(), "{q}/{m}");
    }
    for (q, m) in [("audio", "audio/wav"), ("file", "application/pdf")] {
        assert!(upload(q, m, b"1234").is_err());
        assert_eq!(upload(q, m, b"123").unwrap()["mediaType"], m);
    }
    for allowed in [
        json!(["bad/"]),
        json!(["text/plain", "Text/Plain"]),
        json!(["bad/type/extra"]),
        json!(["text /plain"]),
    ] {
        let mut q = question("file");
        q["constraints"] = json!({"allowedMediaTypes":allowed});
        assert!(validate_contract(&mut contract(vec![q])).is_err());
    }
    assert!(attachments::media_matches("audio/wav", &json!([])));
    assert!(attachments::media_matches("audio/wav", &json!(["*/wav"])));
    assert!(!attachments::media_matches("audio/wav", &json!(["*/ogg"])));
}

#[test]
fn store_limits_reject_excess_attachments_and_ask_or_store_bytes_without_mutation() {
    let dir = TempStore::new();
    let base = dir.create("files", Value::Null);
    let second = dir.create("second", Value::Null);
    let mut state = base.clone();
    state["attachments"] = json!([upload_metadata("file")]);
    let bytes = serde_json::to_vec(&state).unwrap().len() as u64 + 2;
    let other = serde_json::to_vec(&second).unwrap().len() as u64 + 1;
    for limit in [
        store::Limits {
            ask_bytes: bytes - 1,
            ..store::DEFAULT
        },
        store::Limits {
            store_bytes: bytes + other - 1,
            ..store::DEFAULT
        },
        store::Limits {
            attachments: 0,
            ..store::DEFAULT
        },
    ] {
        assert!(store::save(&dir.0, &state, false, &limit).is_err());
        assert_eq!(dir.read("files"), base);
    }
    let exact = store::Limits {
        ask_bytes: bytes,
        store_bytes: bytes + other,
        attachments: 1,
        ..store::DEFAULT
    };
    store::save(&dir.0, &state, false, &exact).unwrap();
    assert_eq!(dir.read("files"), state);
    let mut extra = state.clone();
    extra["attachments"]
        .as_array_mut()
        .unwrap()
        .push(upload_metadata("audio"));
    assert!(
        store::save(
            &dir.0,
            &extra,
            false,
            &store::Limits {
                attachments: 1,
                ..store::DEFAULT
            }
        )
        .is_err()
    );
    assert_eq!(dir.read("files"), state);
}

#[test]
fn additional_ask_hint_preserves_primary_selection_and_all_pending_pairs() {
    let mut w = json!({"context":{},"nodes":{"first":{"id":"first","stepKind":"toolCall","description":"Primary guidance"},"other":{"id":"other","stepKind":"askUser","command":{"parameters":{"skillHint":"Additional guidance"}}}},"activeWaitGroups":[{"entries":[{"transitionId":"first","waitId":"one"}]},{"entries":[{"transitionId":"other","waitId":"two"}]}]});
    let meta = super::super::handoff::metadata(&w, "skill").unwrap();
    assert_eq!(meta["pending_transition_id"], "first");
    assert_eq!(meta["pending_step_kind"], "ToolCall");
    let hint = meta["skill_hint"].as_str().unwrap();
    for expected in [
        "Primary guidance",
        "Additional active AskUser transition 'other'",
        "Additional guidance",
        "do not call a blocking user-input tool",
    ] {
        assert!(hint.contains(expected), "{hint}");
    }
    assert_eq!(
        super::super::cli::pending_waits(&w),
        vec![
            json!({"transition_id":"first","wait_id":"one"}),
            json!({"transition_id":"other","wait_id":"two"})
        ]
    );
    w["activeWaitGroups"].as_array_mut().unwrap().pop();
    let meta = super::super::handoff::metadata(&w, "skill").unwrap();
    assert_eq!(meta["skill_hint"], "Primary guidance");
}

#[test]
fn explicit_cleanup_distinguishes_drafts_unapplied_and_applied_receipts() {
    const DAY: u64 = 86400;
    let dir = TempStore::new();
    let draft = random_hex(16).unwrap();
    dir.create(&draft, Value::Null);
    let abandoned = dir.0.join(random_hex(16).unwrap());
    fs::create_dir(&abandoned).unwrap();
    let ask = random_hex(16).unwrap();
    let mut submitted = dir.state(&ask, json!({"waitId":"wait"}));
    submitted["contract"] = contract(vec![question("file")]);
    let file = attachments::store(
        &dir.0,
        &ask,
        &submitted["contract"],
        "file",
        "retained.pdf",
        "application/pdf",
        b"abc",
    )
    .unwrap();
    let id = file["attachmentId"].as_str().unwrap();
    let upload = dir.0.join(&ask).join("attachments").join(id);
    submitted["attachments"] = json!([file]);
    store::save(&dir.0, &submitted, true, &store::DEFAULT).unwrap();
    let receipt = store::submit(
        &dir.0,
        &submitted,
        0,
        "send",
        &json!({"file":{"attachmentIds":[id]}}),
    )
    .unwrap();
    let standalone = random_hex(16).unwrap();
    let state = dir.create(&standalone, Value::Null);
    let solo = store::submit(&dir.0, &state, 0, "send", &json!({"text":{"value":"Ada"}})).unwrap();
    let now = now_seconds();
    assert_eq!(store::cleanup_expired(&dir.0, now).unwrap(), 0);
    assert_eq!(store::cleanup_expired(&dir.0, now + DAY + 1).unwrap(), 2);
    assert!(!abandoned.exists());
    assert!(read_state(&dir.0, &draft).is_err());
    assert_eq!(dir.read(&ask)["receipt"], receipt);
    assert!(upload.is_file());
    store::mark_applied(&dir.0, &ask).unwrap();
    let applied = parse_utc(&dir.read(&ask)["appliedAtUtc"]).unwrap();
    assert_eq!(
        store::cleanup_expired(&dir.0, applied + 7 * DAY - 1).unwrap(),
        0
    );
    assert_eq!(
        store::cleanup_expired(&dir.0, applied + 7 * DAY).unwrap(),
        1
    );
    assert!(!upload.exists());
    assert!(read_state(&dir.0, &ask).is_err());
    let expires = parse_utc(&solo["submittedAtUtc"]).unwrap() + 30 * DAY;
    assert_eq!(store::cleanup_expired(&dir.0, expires - 1).unwrap(), 0);
    assert_eq!(store::cleanup_expired(&dir.0, expires).unwrap(), 1);
    assert_eq!(store::cleanup_expired(&dir.0, expires).unwrap(), 0);
}

#[test]
fn cleanup_preserves_locked_unrecognized_and_damaged_sessions() {
    let dir = TempStore::new();
    let names = [
        random_hex(16).unwrap(),
        random_hex(16).unwrap(),
        random_hex(16).unwrap(),
        "old-runtime".to_owned(),
    ];
    for id in &names {
        dir.create(id, Value::Null);
    }
    let _guard = lock_submission(&dir.0, &names[0]).unwrap();
    fs::write(dir.0.join(&names[1]).join("notes.txt"), "retain").unwrap();
    fs::write(dir.0.join(&names[2]).join("state.json"), "invalid").unwrap();
    assert_eq!(
        store::cleanup_expired(&dir.0, now_seconds() + 86400).unwrap(),
        0
    );
    for id in &names {
        assert!(dir.0.join(id).join("state.json").is_file());
    }
}

#[test]
fn attachment_uri_names_preserve_unicode_plus_and_raw_legacy_percent() {
    for (encoded, raw) in [
        ("%E6%8A%A5%E5%91%8A%20%2B%20a.pdf", "报告 + a.pdf"),
        ("question%2Fdetail+1", "question/detail+1"),
        ("100%", "100%"),
        ("%2520", "%20"),
    ] {
        assert_eq!(attachments::decode_component(encoded).as_deref(), Some(raw));
    }
    assert!(attachments::decode_component("%FF").is_none());
}

#[test]
fn worker_pipe_isolation_preserves_unrelated_kernel_objects() {
    // The Rust launcher clears standard-pipe inheritance before spawning. It
    // does not accept a list of handle numbers or close arbitrary handles.
    let dir = TempStore::new();
    let mut a = fs::File::create(dir.0.join("unrelated")).unwrap();
    let mut b = fs::File::create(dir.0.join("verification")).unwrap();
    #[cfg(windows)]
    {
        use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn CreateEventW(
                attributes: *const std::ffi::c_void,
                manual_reset: i32,
                initial_state: i32,
                name: *const u16,
            ) -> RawHandle;
            fn SetEvent(event: RawHandle) -> i32;
            fn WaitForSingleObject(handle: RawHandle, milliseconds: u32) -> u32;
        }
        let make_event = || {
            // SAFETY: No attributes or name. A successful call transfers one
            // newly allocated auto-reset event to this OwnedHandle.
            let handle = unsafe { CreateEventW(std::ptr::null(), 0, 0, std::ptr::null()) };
            assert!(!handle.is_null(), "{}", io::Error::last_os_error());
            unsafe { OwnedHandle::from_raw_handle(handle) }
        };
        let unrelated = make_event();
        let verification = make_event();
        assert_ne!(unrelated.as_raw_handle(), verification.as_raw_handle());
        isolate_caller_pipes().unwrap();
        const SIGNALED: u32 = 0;
        const TIMEOUT: u32 = 258;
        // SAFETY: Both events remain exclusively owned in this scope.
        unsafe {
            assert_ne!(SetEvent(unrelated.as_raw_handle()), 0);
            assert_eq!(
                WaitForSingleObject(verification.as_raw_handle(), 0),
                TIMEOUT
            );
            assert_eq!(WaitForSingleObject(unrelated.as_raw_handle(), 0), SIGNALED);
            assert_eq!(WaitForSingleObject(unrelated.as_raw_handle(), 0), TIMEOUT);
            assert_ne!(SetEvent(verification.as_raw_handle()), 0);
            assert_eq!(
                WaitForSingleObject(verification.as_raw_handle(), 0),
                SIGNALED
            );
        }
    }
    // Exercise the same launcher locally, including cleanup of the failed
    // reservation, without relying on a test harness being a Loom apphost.
    let launch = dir.bootstrap("new-worker", Value::Null);
    assert!(launch_worker(&launch, &dir.0.join("missing-apphost")).is_err());
    assert!(!dir.0.join("new-worker").exists());
    a.write_all(b"first").unwrap();
    b.write_all(b"second").unwrap();
    assert_eq!(fs::read(dir.0.join("unrelated")).unwrap(), b"first");
    assert_eq!(fs::read(dir.0.join("verification")).unwrap(), b"second");
}
