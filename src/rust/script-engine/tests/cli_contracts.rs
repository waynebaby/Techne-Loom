//! Direct apphost tests, independent of a managed installation and shell tools.
mod support;
use serde_json::{Value as V, json};
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
};
const APP: &str = env!("CARGO_BIN_EXE_loom");
struct Root(PathBuf);
impl Root {
    fn new(label: &str) -> Self {
        let path = support::isolated_dir(&format!("parity-{label}"));
        Self(path.canonicalize().unwrap())
    }
    fn write(&self, file: &str, value: impl AsRef<[u8]>) {
        fs::write(self.0.join(file), value).unwrap();
    }
    fn read(&self, file: &str) -> String {
        fs::read_to_string(self.0.join(file)).unwrap()
    }
    fn json(&self, file: &str) -> V {
        serde_json::from_str(&self.read(file)).unwrap()
    }
    fn cli(&self, code: i32, args: &[&str]) -> Output {
        let out = Command::new(APP)
            .env("LOOM_NO_COMPAT_HINT", "1")
            .args(args)
            .current_dir(&self.0)
            .env("PATH", "")
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(code), "{args:?}: {out:?}");
        out
    }
    fn out(&self, code: i32, args: &[&str]) -> String {
        String::from_utf8(self.cli(code, args).stdout).unwrap()
    }
    fn sample(&self, module: &str) {
        self.cli(0, &[module, "--schema-demo-output", "demo"]);
    }
}
impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn module_help_and_unified_guide_surfaces_have_separate_owners() {
    let f = Root::new("help");
    for module in ["agent", "skill"] {
        for args in [vec![module, "--help"], vec![module, "compile", "--help"]] {
            let text = f.out(0, &args);
            for token in [
                &format!("Usage: loom {module} --help"),
                "compile --workflow-file <path>",
                "mcp stdio",
                "--max-bytes <n>",
                "--schema-demo-output <directory>",
                "--patch --patch-content-file <path>",
                "--from-line <n>",
                "--to-line <n>",
                "262,144 bytes (256 KiB)",
                "--max-bytes 524288",
                "inspect-workflow-fragment --workflow-file <path>",
            ] {
                assert!(text.contains(token), "{token}");
            }
            assert_eq!(
                text.matches("B+ diagnostic: inspect-contract-fragment")
                    .count(),
                1
            );
            for token in [
                "--guide",
                "ask start --contract-file",
                "Usage: ao",
                "Usage: so",
                "dotnet ao.dll",
                "dotnet so.dll",
            ] {
                assert!(!text.contains(token));
            }
        }
        for args in [
            vec![module, "--guide"],
            vec![module, "--guide", "--help"],
            vec![module, "--guide", "--export", "guide.md"],
            vec![module, "--guide", "--lang", "zh-cn"],
            vec![module, "--guide", "--section", "Overview"],
        ] {
            let out = f.cli(2, &args);
            assert!(String::from_utf8_lossy(&out.stderr).contains("top-level 'loom --guide'"));
        }
        let out = f.cli(2, &[module, "ask", "start"]);
        assert!(String::from_utf8_lossy(&out.stderr).contains("top-level 'loom ask'"));
    }
    assert!(!f.0.join("guide.md").exists());
}

#[test]
fn ask_progress_and_version_are_standalone_without_installed_docs() {
    let f = Root::new("version");
    for args in [
        vec!["ask"],
        vec!["ask", "--help"],
        vec!["ask", "start", "--help"],
    ] {
        let out = f.out(0, &args);
        assert!(out.contains("Usage: loom ask <start|result|wait>"));
        assert!(!out.contains("Usage: ao"));
    }
    let bad = f.cli(2, &["ask", "unknown"]);
    let err = String::from_utf8_lossy(&bad.stderr);
    assert!(err.contains("Unknown ask command 'unknown'.") && err.contains("Usage: loom ask"));
    let progress = f.out(0, &["progress", "--help"]);
    assert!(
        progress.contains("Usage: loom progress append")
            && progress.contains("--entry-file <path> --output-root <path>")
    );
    let version = f.cli(0, &["--version"]);
    assert!(version.stderr.is_empty());
    let data: V = serde_json::from_slice(&version.stdout).unwrap();
    assert_eq!(data["implementation"], "rust");
    assert_eq!(data["abi"], 1);
    assert_eq!(data["lua"], "5.4");
    assert!(!data["version"].as_str().unwrap().is_empty());
}

#[test]
fn progress_appends_exact_utf8_and_preserves_target_on_failure() {
    let f = Root::new("progress");
    let args = [
        "progress",
        "append",
        "--entry-file",
        "entry.md",
        "--output-root",
        "Folder With Spaces",
    ];
    f.write("entry.md", "## Update\nDetails.\n");
    f.cli(1, &args);
    let folder = f.0.join("Folder With Spaces");
    assert!(!folder.exists());
    fs::create_dir(&folder).unwrap();
    let target = "Folder With Spaces/progress-report.md";
    f.write(target, "Previous bytes.");
    let uri = f.out(0, &args);
    assert!(
        uri.starts_with("file:///")
            && uri
                .trim()
                .ends_with("/Folder%20With%20Spaces/progress-report.md")
    );
    let before = f.read(target);
    assert_eq!(before, "Previous bytes.\n## Update\nDetails.\n");
    for bad in ["without a line feed", "end\r", ""] {
        f.write("entry.md", bad);
        assert!(String::from_utf8_lossy(&f.cli(1, &args).stderr).contains("line feed"));
        assert_eq!(f.read(target), before);
    }
}

#[test]
fn patch_replaces_deletes_and_preserves_bom_and_unaffected_mixed_lines() {
    let f = Root::new("patch");
    for module in ["agent", "skill"] {
        let apply = |start, end| {
            [
                module,
                "--patch",
                "--patch-target",
                "data",
                "--patch-content-file",
                "patch",
                "--from-line",
                start,
                "--to-line",
                end,
            ]
        };
        for (data, patch, expected) in [
            ("a\r\nb\r\nc\r\n", "X\nY", "a\r\nX\r\nY\r\nc\r\n"),
            ("a\r\nb\nc\r", "", "a\r\nc\r"),
            ("a\r\nb\nc\rd\n", "X", "a\r\nX\r\nc\rd\n"),
            ("\u{feff}a\nb\nc", "文", "\u{feff}a\n文\nc"),
        ] {
            f.write("data", data);
            f.write("patch", patch);
            f.cli(0, &apply("2", "2"));
            assert_eq!(f.read("data"), expected);
        }
        let before = f.read("data");
        for (from, to) in [("5", "6"), ("2", "1"), ("0", "3"), ("NaN", "3")] {
            let out = f.out(2, &apply(from, to));
            assert!(out.contains("\"type\":\"error\""));
            assert_eq!(f.read("data"), before);
        }
        let out = f.out(
            2,
            &[
                module,
                "--patch",
                "--patch-content",
                "replacement",
                "--patch-target",
                "data",
                "--from-line",
                "1",
                "--to-line",
                "1",
            ],
        );
        assert!(out.contains("inline content"));
        assert_eq!(f.read("data"), before);
    }
}

#[test]
fn missing_options_and_unknown_commands_emit_module_error_frames() {
    let f = Root::new("required");
    for (module, tag) in [("agent", "<ao_property>"), ("skill", "<so_property>")] {
        let mut cases = vec![
            ("--patch", "--patch-content-file"),
            ("compile", "--workflow-file"),
            ("inspect-workflow-fragment", "--workflow-file"),
        ];
        if module == "agent" {
            cases.extend([
                ("run", "--objective-file"),
                ("resume", "--session-dir"),
                ("prompt-plan", "--objective-file"),
                ("prompt-replan", "--session-dir"),
            ]);
        } else {
            for cmd in [
                "run",
                "resume",
                "status",
                "inspect-events",
                "inspect-workflow",
            ] {
                cases.push((cmd, "--workflow-file"));
            }
        }
        for (cmd, key) in cases {
            let text = f.out(2, &[module, cmd]);
            for token in [tag, "\"type\":\"error\"", "Missing required option", key] {
                assert!(text.contains(token), "{text}");
            }
        }
        for cmd in ["host", "planner"] {
            let text = f.out(2, &[module, cmd]);
            assert!(text.contains(tag) && text.contains("\"type\":\"error\""));
        }
    }
}

#[test]
fn invalid_mcp_arguments_and_failed_bindings_never_write_property_frames() {
    let f = Root::new("mcp-failure");
    for (module, prefix) in [("agent", "AO"), ("skill", "SO")] {
        let out = f.cli(2, &[module, "mcp", "stdio", "--unsupported"]);
        assert!(out.stdout.is_empty());
        assert!(
            String::from_utf8_lossy(&out.stderr).contains(&format!("{prefix} MCP stdio failed"))
        );
        let done = f.cli(0, &[module, "mcp", "stdio"]);
        assert!(done.stdout.is_empty());
        let failed = Command::new(APP)
            .env("LOOM_NO_COMPAT_HINT", "1")
            .args([module, "mcp", "stdio"])
            .env("TECHNE_LOOM_MCP_BINDING_REQUIRED", "true")
            .env_remove("TECHNE_LOOM_MCP_BINDING_PRODUCT")
            .output()
            .unwrap();
        assert_eq!(failed.status.code(), Some(2));
        assert!(failed.stdout.is_empty());
    }
}

#[test]
fn mcp_configuration_preserves_neighbors_and_rejects_changed_identity() {
    let f = Root::new("config");
    let args = [
        "skill",
        "mcp",
        "generate-config",
        "--format",
        "vscode",
        "--output-file",
        "mcp.json",
    ];
    f.write(
        "mcp.json",
        json!({"servers":{"existing":{"command":"keep"}}}).to_string(),
    );
    f.cli(0, &args);
    let doc = f.json("mcp.json");
    assert_eq!(doc["servers"]["existing"]["command"], "keep");
    let server = doc["servers"]
        .as_object()
        .unwrap()
        .iter()
        .find(|(k, _)| k.starts_with("loom-so-"))
        .unwrap()
        .1;
    assert_eq!(server["args"], json!(["skill", "mcp", "stdio"]));
    assert_eq!(
        PathBuf::from(server["command"].as_str().unwrap())
            .canonicalize()
            .unwrap(),
        PathBuf::from(APP).canonicalize().unwrap()
    );
    let config = server["env"].as_object().unwrap();
    for key in [
        "PRODUCT",
        "RID",
        "VERSION",
        "LAUNCH_FILE",
        "LAUNCH_COMMAND",
        "EXECUTABLE_SHA256",
        "LAUNCH_ARGUMENTS_SHA256",
    ] {
        let out = Command::new(APP)
            .env("LOOM_NO_COMPAT_HINT", "1")
            .args(["skill", "mcp", "stdio"])
            .envs(config.iter().map(|(k, v)| (k, v.as_str().unwrap())))
            .env(format!("TECHNE_LOOM_MCP_BINDING_{key}"), "changed.dll")
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());
    }
    let mut force = args.to_vec();
    force.push("--force");
    f.cli(0, &force);
    assert_eq!(f.json("mcp.json"), doc);
}

#[test]
fn builder_rejects_inline_missing_reference_hardlinks_and_wrong_version_before_writing() {
    for module in ["agent", "skill"] {
        let f = Root::new(module);
        f.sample(module);
        let args = [
            module,
            "--workflow-script",
            "--input-file",
            "demo/workflow.input.json",
            "--script-file",
            "demo/workflow.demo.lua",
            "--output-file",
            "new.json",
        ];
        let mut inline = args.to_vec();
        inline.extend(["--script-content", "inline"]);
        assert!(f.out(2, &inline).contains("inline content"));
        let mut verify = args.to_vec();
        verify.extend([
            "--verify-script",
            "demo/workflow.demo.verify.lua",
            "--reference-workflow-file",
            "missing.json",
            "--verification-output-file",
            "result.json",
        ]);
        assert!(f.out(2, &verify).contains("--reference-workflow-file"));
        assert!(!f.0.join("new.json").exists() && !f.0.join("result.json").exists());
        let source = "demo/workflow.input.json";
        let original = f.read(source);
        fs::hard_link(f.0.join(source), f.0.join("new.json")).unwrap();
        assert!(f.out(2, &args).contains("same file"));
        assert_eq!(f.read(source), original);
        fs::remove_file(f.0.join("new.json")).unwrap();
        let mut input = f.json(source);
        input["runtimeVersion"] = json!("0.0.0");
        f.write(source, input.to_string());
        f.write("demo/workflow.demo.lua", "not valid Lua");
        assert!(f.out(2, &args).contains("runtimeVersion"));
        assert!(!f.0.join("new.json").exists());
    }
}

#[test]
fn export_to_lua_and_verified_edit_round_trip_real_ao_and_so_drafts() {
    for module in ["agent", "skill"] {
        let f = Root::new(module);
        f.sample(module);
        let demo = "demo/workflow.demo.json";
        let original = f.read(demo);
        let base = f.json(demo);
        let export = [
            module,
            "--workflow-script",
            "--mode",
            "export",
            "--input-file",
            demo,
            "--output-file",
            "edit.lua",
        ];
        let mut overwrite = export;
        overwrite[7] = demo;
        f.cli(2, &overwrite);
        assert_eq!(f.read(demo), original);
        assert!(
            f.out(0, &export)
                .contains(base["instanceId"].as_str().unwrap())
        );
        assert!(f.read("edit.lua").contains("function Edit(workflow,input)"));
        f.write("verify.lua","local function Verify(actual,reference,model) return loom.object({passed=true,testCases=loom.array({loom.object({id='lua-verifier',passed=actual.instanceId==reference.instanceId})})}) end");
        let edit = [
            module,
            "--workflow-script",
            "--mode",
            "edit",
            "--base-workflow-file",
            demo,
            "--input-file",
            "demo/workflow.input.json",
            "--output-file",
            "edited.json",
            "--script-file",
            "edit.lua",
            "--verify-script",
            "verify.lua",
            "--reference-workflow-file",
            demo,
            "--verification-output-file",
            "verification.json",
        ];
        f.cli(0, &edit);
        assert_eq!(f.json("edited.json"), base);
        assert_eq!(f.read(demo), original);
        let report = f.json("verification.json");
        assert_eq!(report["passed"], true);
        assert_eq!(report["failedChecks"], 0);
        assert!(report["totalChecks"].as_u64().unwrap() >= 20);
        assert_eq!(report["testCases"][0]["id"], "lua-verifier");
        assert_eq!(report["runtimeEvidenceObserved"], false);
        let mut owned = base;
        owned["ownerSkillSlug"] = json!("sample-skill");
        f.write("owned.json", owned.to_string());
        let mut export_owned = export;
        export_owned[5] = "owned.json";
        export_owned[7] = "owned.lua";
        f.cli(0, &export_owned);
        let mut args = edit[..12].to_vec();
        args[11] = "owned.lua";
        args[9] = "invalid.json";
        assert!(f.out(2, &args).contains("must begin with"));
        assert!(!f.0.join("invalid.json").exists());
        args[9] = "sample-skill--owned.json";
        f.cli(0, &args);
        assert_eq!(f.json(args[9]), owned);
    }
}

#[test]
fn lua_verifier_failures_and_fabricated_evidence_do_not_publish_candidates() {
    for module in ["agent", "skill"] {
        let f = Root::new(module);
        f.sample(module);
        let args = [
            module,
            "--workflow-script",
            "--input-file",
            "demo/workflow.input.json",
            "--output-file",
            "candidate.json",
            "--script-file",
            "demo/workflow.demo.lua",
            "--verify-script",
            "verify.lua",
            "--reference-workflow-file",
            "demo/workflow.demo.json",
            "--verification-output-file",
            "report.json",
        ];
        for field in [
            "runtimeEvidenceObserved=true",
            "runtimeEvidenceObserved=1",
            "runtime_evidence_observed=true",
        ] {
            f.write("verify.lua",format!("local function Verify(a,b,c) return loom.object({{passed=true,{field},testCases=loom.array({{loom.object({{passed=true}})}})}}) end"));
            assert!(f.out(2, &args).contains("cannot claim runtime evidence"));
            assert!(!f.0.join("candidate.json").exists() && !f.0.join("report.json").exists());
        }
        f.write("verify.lua","local function Verify(a,b,c) return loom.object({passed=false,testCases=loom.array({loom.object({id='fail',message='expected failure',passed=false})})}) end");
        assert!(
            f.out(2, &args)
                .contains("Workflow script verification failed")
        );
        assert_eq!(f.json("report.json")["passed"], false);
        assert!(f.read("report.json").contains("fail: expected failure"));
        assert!(!f.0.join("candidate.json").exists());
    }
}

#[test]
fn builder_output_metadata_must_be_produced_by_the_script() {
    for module in ["agent", "skill"] {
        let f = Root::new(module);
        f.sample(module);
        for key in ["runtimeBinding", "runtimeVersion"] {
            f.write("bad.lua",format!("{}\nlocal original=Build\nBuild=function(input) local v=original(input) v.{key}=nil return v end",f.read("demo/workflow.demo.lua")));
            let out = f.out(
                2,
                &[
                    module,
                    "--workflow-script",
                    "--input-file",
                    "demo/workflow.input.json",
                    "--output-file",
                    "invalid.json",
                    "--script-file",
                    "bad.lua",
                ],
            );
            assert!(out.contains(key), "{out}");
            assert!(!f.0.join("invalid.json").exists());
        }
    }
}

#[test]
fn draft_import_rejects_lossy_and_started_workflows_with_pointers() {
    let f = Root::new("draft");
    f.sample("skill");
    let args = [
        "skill",
        "--workflow-script",
        "--mode",
        "export",
        "--input-file",
        "draft.json",
        "--output-file",
        "out.lua",
    ];
    let draft = f.json("demo/workflow.demo.json");
    for (key, value, pointer) in [
        (
            "/nodes/state.start",
            json!({"$kind":"state","future/~":1}),
            "/nodes/state.start/future~1~0",
        ),
        ("/nodes", V::Null, "/nodes"),
        ("/status", json!("succeeded"), "execution state"),
        (
            "/nodes/state.start/groups/0",
            json!({"abc":1}),
            "/nodes/state.start/groups/0/abc",
        ),
        ("/history", json!([{}]), "execution state"),
    ] {
        let mut value_copy = draft.clone();
        *value_copy.pointer_mut(key).unwrap() = value;
        f.write("draft.json", value_copy.to_string());
        let out = f.out(2, &args);
        assert!(out.contains(pointer), "{out}");
        assert!(!f.0.join("out.lua").exists());
    }
    for (ctx, pointer) in [
        (r#"{"a/b":1,"a/b":2}"#, "/context/a~1b"),
        (r#"{"amount":1e0}"#, "/context/amount"),
    ] {
        let mut copy = draft.clone();
        copy["context"] = json!("REPLACE");
        f.write("draft.json", copy.to_string().replace("\"REPLACE\"", ctx));
        assert!(f.out(2, &args).contains(pointer));
    }
    for pointer in ["lastGateEvaluation", "executionEvents", "entranceTime"] {
        let mut w = draft.clone();
        match pointer {
            "entranceTime" => w["nodes"]["state.start"][pointer] = json!("2025-01-01T00:00:00Z"),
            "executionEvents" => w[pointer] = json!([{}]),
            _ => w[pointer] = json!({"passed":true}),
        }
        f.write("draft.json", w.to_string());
        assert!(f.out(2, &args).contains("execution state"));
    }
}

#[test]
fn compilation_is_read_only_and_uses_the_recorded_file_path() {
    for module in ["agent", "skill"] {
        let f = Root::new(module);
        f.sample(module);
        let demo = "demo/workflow.demo.json";
        let path = f.0.join(demo);
        let before = f.read(demo);
        let original = fs::metadata(&path).unwrap().permissions();
        let mut locked = original.clone();
        locked.set_readonly(true);
        fs::set_permissions(&path, locked).unwrap();
        let args = [module, "compile", "--workflow-file", demo];
        let out = f.cli(0, &args);
        fs::set_permissions(&path, original).unwrap();
        assert!(String::from_utf8_lossy(&out.stderr).contains("Validation artifacts:"));
        let response: V = serde_json::from_slice(&out.stdout).unwrap();
        let recorded = PathBuf::from(response["workflow_json_file"].as_str().unwrap());
        assert_eq!(
            serde_json::from_slice::<V>(&fs::read(&recorded).unwrap()).unwrap(),
            f.json(demo)
        );
        assert_eq!(f.read(demo), before);
        let mut invalid = args.to_vec();
        invalid.extend(["--description-file", "description.md"]);
        f.cli(2, &invalid);
        assert_eq!(f.read(demo), before);
        let mut w = f.json(demo);
        w["nodes"]["state.start"]
            .as_object_mut()
            .unwrap()
            .remove("workflowPhase");
        f.write("broken.json", w.to_string());
        let out = f.out(2, &[module, "compile", "--workflow-file", "broken.json"]);
        assert!(out.contains("workflowPhase"), "{out}");
    }
}

#[test]
fn guide_resolves_only_nonempty_direct_english_package_assets() {
    let f = Root::new("guide");
    let app = f.0.join(std::path::Path::new(APP).file_name().unwrap());
    fs::copy(APP, &app).unwrap();
    let call = || {
        // Another thread can briefly inherit the write descriptor across fork.
        for _ in 0..20 {
            match Command::new(&app)
                .env("LOOM_NO_COMPAT_HINT", "1")
                .arg("--guide")
                .output()
            {
                Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy => {
                    std::thread::sleep(std::time::Duration::from_millis(10))
                }
                output => return output.unwrap(),
            }
        }
        Command::new(&app)
            .env("LOOM_NO_COMPAT_HINT", "1")
            .arg("--guide")
            .output()
            .unwrap()
    };
    let docs = f.0.join("docs/en");
    fs::create_dir_all(docs.join("contracts")).unwrap();
    for file in [
        "loom-guide.md",
        "contracts/index.md",
        "contracts/workflow-builder.lua",
    ] {
        assert!(!call().status.success());
        fs::write(docs.join(file), "document").unwrap();
    }
    let output = call();
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(
        text.contains("guide_path")
            && text.contains("contract_index_path")
            && text.contains("builder_template_path")
    );
    assert!(
        text.contains("workflow-builder.lua")
            && text.contains("loom-guide.md")
            && !text.contains("zh-cn")
    );
    let index = docs.join("contracts/index.md");
    fs::write(&index, "  \n").unwrap();
    assert!(!call().status.success());
    #[cfg(unix)]
    {
        fs::remove_file(&index).unwrap();
        std::os::unix::fs::symlink(APP, &index).unwrap();
        assert!(!call().status.success());
    }
}

#[test]
fn builder_accepts_only_the_supported_lua_script_contract() {
    for module in ["agent", "skill"] {
        let f = Root::new(module);
        f.sample(module);
        let original = f.json("demo/workflow.input.json");
        let args = [
            module,
            "--workflow-script",
            "--input-file",
            "input.json",
            "--script-file",
            "demo/workflow.demo.lua",
            "--output-file",
            "new.json",
        ];
        for (field, value) in [
            ("language", "csharp"),
            ("languageVersion", "5.3"),
            ("contractId", "loom.expression.lua"),
            ("contractVersion", "2"),
        ] {
            let mut input = original.clone();
            input["scriptBinding"][field] = json!(value);
            f.write("input.json", input.to_string());
            assert!(f.out(2, &args).contains("LOOM.SCRIPT.BINDING.UNSUPPORTED"));
            assert!(!f.0.join("new.json").exists());
        }
        f.write("input.json", original.to_string());
        f.cli(0, &args);
        assert!(f.0.join("new.json").is_file());
    }
}

#[test]
fn catalog_limits_identify_the_exact_dimension_and_accept_the_boundary() {
    let f = Root::new("catalog-limits");
    for (option, dimension, limit, at, over) in [
        (
            "--max-bytes",
            "bytes",
            "128",
            json!("a".repeat(126)),
            json!("b".repeat(127)),
        ),
        (
            "--max-array-items",
            "array items",
            "2",
            json!([1, 2]),
            json!([1, 2, 3]),
        ),
        (
            "--max-object-properties",
            "object properties",
            "1",
            json!({"a": 1}),
            json!({"a":1,"b":2}),
        ),
        (
            "--max-depth",
            "depth",
            "2",
            json!({"a":{"b":1}}),
            json!({"a":{"b":{"c":1}}}),
        ),
    ] {
        for module in ["agent", "skill"] {
            let args = [
                module,
                "inspect-contract-fragment",
                "--contract-file",
                "contract.json",
                "--json-pointer",
                "/context_fields",
                option,
                limit,
            ];
            let write = |fields: &V| {
                f.write(
                    "contract.json",
                    json!({"name":"probe","inputs":{},"outputs":{},
                    "default_assumptions":{},"context_fields":fields})
                    .to_string(),
                );
            };
            write(&at);
            let ok: V = serde_json::from_str(&f.out(0, &args)).unwrap();
            assert_eq!(ok["fragments"]["/context_fields"], at);
            write(&over);
            let error = f.out(2, &args);
            assert!(
                error.contains(&format!("exceeds max {dimension} {limit}.")),
                "{error}"
            );
        }
    }
}

#[test]
fn contract_byte_budget_uses_source_text_including_whitespace_escapes_and_utf8() {
    let f = Root::new("contract-bytes");
    for raw in [
        r#"{ "x" : [1,  2] }"#,
        r#""\u4e2d\u6587""#,
        r#""中文""#,
        "1.000e+2",
    ] {
        let text = format!(
            r#"{{"name":"probe","inputs":{{}},"outputs":{{}},"default_assumptions":{{}},"a/b":[{{"~":{raw}}}]}}"#
        );
        f.write("contract.json", text);
        let out = f.out(
            0,
            &[
                "skill",
                "inspect-contract-fragment",
                "--contract-file",
                "contract.json",
                "--json-pointer",
                "/a~1b/0/~0",
            ],
        );
        let payload: V = serde_json::from_str(&out).unwrap();
        assert_eq!(payload["returnedBytes"], raw.len());
    }
    let args = [
        "skill",
        "inspect-contract-fragment",
        "--contract-file",
        "contract.json",
        "--json-pointer",
        "/inputs",
        "--max-bytes",
        "128",
    ];
    for n in [125, 126, 127, 128, 256] {
        f.write(
            "contract.json",
            format!(
                r#"{{"name":"probe","inputs":{{{}}},"outputs":{{}},"default_assumptions":{{}}}}"#,
                " ".repeat(n)
            ),
        );
        let output = f.out(if n + 2 > 128 { 2 } else { 0 }, &args);
        assert_eq!(output.contains("exceeds max bytes 128"), n + 2 > 128);
    }
}

#[test]
fn contract_depth_counts_children_instead_of_rejecting_empty_containers() {
    let f = Root::new("contract-depth");
    for leaf in [json!([]), json!({}), json!(null), json!("ok"), json!(false)] {
        f.write(
            "contract.json",
            json!({"name":"probe","inputs":{"x":leaf},"outputs":{},"default_assumptions":{}})
                .to_string(),
        );
        let raw = f.out(
            0,
            &[
                "agent",
                "inspect-contract-fragment",
                "--contract-file",
                "contract.json",
                "--json-pointer",
                "/inputs",
                "--max-depth",
                "1",
            ],
        );
        let body: V = serde_json::from_str(&raw).unwrap();
        assert_eq!(body["fragments"]["/inputs"]["x"], leaf);
    }
}
