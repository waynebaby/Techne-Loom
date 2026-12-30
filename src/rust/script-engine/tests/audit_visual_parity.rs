use serde_json::{Value as V, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};
struct Case(PathBuf);
impl Drop for Case {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
impl Case {
    fn new() -> Self {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!(
            "Loom Folder With Spaces # % {}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        let case = Self(p.canonicalize().unwrap());
        fs::write(
            case.path("objective.md"),
            "Review a native audit generation.",
        )
        .unwrap();
        case.write("context.json", &json!({}));
        case.write("workflow.json", &workflow());
        case
    }
    fn path(&self, n: &str) -> PathBuf {
        self.0.join(n)
    }
    fn write(&self, name: &str, value: &V) {
        fs::write(self.path(name), value.to_string()).unwrap();
    }
    fn command(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_loom"));
        c.env("LOOM_NO_COMPAT_HINT", "1");
        c.current_dir(&self.0)
            .env("PATH", "")
            .env("TMPDIR", &self.0)
            .env("TEMP", &self.0)
            .env("TMP", &self.0)
            .args(args);
        c
    }
    fn run(&self, args: &[&str], code: i32) -> Output {
        let out = self.command(args).output().unwrap();
        assert_eq!(
            out.status.code(),
            Some(code),
            "{args:?}: {} {}",
            String::from_utf8_lossy(&out.stdout)
                .chars()
                .take(1200)
                .collect::<String>(),
            String::from_utf8_lossy(&out.stderr)
        );
        out
    }
    fn json(&self, args: &[&str]) -> V {
        serde_json::from_slice(&self.run(args, 0).stdout).unwrap()
    }
}
fn workflow() -> V {
    json!({"instanceId":"sample","runtimeBinding":"rust-so","runtimeVersion":option_env!("LOOM_PACKAGE_VERSION").unwrap_or(env!("CARGO_PKG_VERSION")),
        "expressionBinding":{"language":"lua","languageVersion":"5.4","contractId":"loom.expression.lua","contractVersion":"1"},
        "status":"readyToStart","context":{},"version":0,"history":[],"activeWaitGroups":[],"fanoutCancellationSignals":[],
        "currentNodeId":"state.start","startNodeId":"state.start","endNodeId":"state.done","nodes":{
            "state.start":{"$kind":"state","id":"state.start","name":"Start","workflowPhase":"Intake","groups":[{"id":"group.start","transitionIds":["transition.run"]}]},
            "transition.run":{"$kind":"expr","id":"transition.run","name":"Go","targetNodeId":"state.done","stepKind":"conditionBranch",
                "guardExpression":{"source":"return (true) == true"},"passExpression":{"source":"return (true) == true"}},
            "state.done":{"$kind":"state","id":"state.done","name":"Done","workflowPhase":"Complete","groups":[]}}})
}
fn frames(out: &Output) -> Vec<V> {
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}
fn text(out: &Output) -> String {
    format!(
        "{} {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
}
fn from_url(url: &V) -> PathBuf {
    let s = url.as_str().unwrap();
    assert!(s.starts_with("file:///"));
    assert!(!s.contains(' '));
    let mut bytes = s.strip_prefix("file://").unwrap().bytes();
    let mut decoded = Vec::new();
    while let Some(b) = bytes.next() {
        if b == b'%' {
            let mut n = 0;
            for _ in 0..2 {
                n = n * 16 + (bytes.next().unwrap() as char).to_digit(16).unwrap() as u8;
            }
            decoded.push(n)
        } else {
            decoded.push(b)
        }
    }
    let path = String::from_utf8(decoded).unwrap();
    #[cfg(windows)]
    let path = path.trim_start_matches('/');
    PathBuf::from(path).canonicalize().unwrap()
}
fn files(dir: &Path, name: &str) -> Vec<PathBuf> {
    let mut paths = vec![];
    for entry in fs::read_dir(dir).unwrap().flatten() {
        let file = entry.path();
        if file.is_dir() {
            paths.extend(files(&file, name))
        } else if entry.file_name() == name {
            paths.push(file)
        }
    }
    paths
}
fn read(file: &Path) -> V {
    serde_json::from_slice(&fs::read(file).unwrap()).unwrap()
}
#[test]
fn compile_refuses_collisions_and_skill_roots_but_isolates_defaults() {
    for module in ["skill", "agent"] {
        let c = Case::new();
        if module == "agent" {
            c.write("workflow.json",&json!({"objective":"Audit","context":{},"status":"drafting","currentNodeId":"boundary.clarification","auditStepSequence":0}));
        }
        let defaults = [module, "compile", "--workflow-file", "workflow.json"];
        assert_ne!(
            c.json(&defaults)["compile_audit_path"],
            c.json(&defaults)["compile_audit_path"]
        );
        let args = [
            module,
            "compile",
            "--workflow-file",
            "workflow.json",
            "--audit-output",
            "audit",
        ];
        let first = c.json(&args);
        let step = Path::new(first["compile_audit_path"].as_str().unwrap());
        let backup = fs::read(step.join("workflow.json")).unwrap();
        let m = fs::read_to_string(step.join("workflow.mermaid.md")).unwrap();
        assert!(m.starts_with("```mermaid\n\nflowchart TD"));
        if module == "skill" {
            assert!(m.contains("\n\n```\n\n## Workflow Business Summary / 工作流业务说明"));
            assert!(m.contains("state.start -->|Go| state.done"));
        } else {
            assert!(m.ends_with("\n\n```\n\n"));
        }
        let failed = c.run(&args, 2);
        for needle in [
            "\"type\":\"error\"",
            "Refusing to overwrite existing audit artifacts",
            "workflow.html",
            "workflow.mermaid.md",
            "Choose a different audit output root",
        ] {
            assert!(
                text(&failed).contains(needle),
                "{needle}: {}",
                text(&failed)
            );
        }
        assert_eq!(backup, fs::read(step.join("workflow.json")).unwrap());
        let owned = c.path("demo-skill");
        fs::create_dir(&owned).unwrap();
        fs::write(owned.join("SKILL.md"), "# Demo").unwrap();
        let failed = c.run(
            &[
                module,
                "compile",
                "--workflow-file",
                "workflow.json",
                "--audit-output",
                "demo-skill/audit",
            ],
            2,
        );
        assert!(text(&failed).contains("skill-owned directory"));
        assert!(text(&failed).contains("--audit-output"));
        assert!(!owned.join("audit").exists());
    }
}
#[test]
fn invalid_plan_and_malformed_workflow_publish_only_failure_evidence() {
    for module in ["agent", "skill"] {
        let c = Case::new();
        if module == "agent" {
            let mut w = workflow();
            w["runtimeBinding"] = json!("rust-ao");
            let t = &mut w["nodes"]["transition.run"];
            t["$kind"] = json!("command");
            t["stepKind"] = json!("plan");
            t["command"] = json!({"kind":"tool","name":"noop"});
            t["plan"] = json!({"inputPaths":[""],"resultFile":"","requiredEvidence":[""],"applyMode":"manual"});
            c.write("workflow.json", &w);
        } else {
            fs::write(c.path("workflow.json"), "{broken").unwrap();
        }
        let out = c.run(
            &[
                module,
                "compile",
                "--workflow-file",
                "workflow.json",
                "--audit-output",
                "audit",
            ],
            2,
        );
        if module == "agent" {
            for key in ["inputPaths", "resultFile", "requiredEvidence", "applyMode"] {
                assert!(
                    String::from_utf8_lossy(&out.stdout).contains(&format!("plan/{key}")),
                    "{}",
                    text(&out)
                );
            }
        }
        let audit = c.path("audit");
        let feedback = files(&audit, "workflow.compile-feedback.json");
        assert_eq!(feedback.len(), 1);
        assert_eq!(read(&feedback[0])["status"], "failed");
        let backups = files(&audit, "workflow.json");
        assert_eq!(backups.len(), 1);
        assert_eq!(
            fs::read(&backups[0]).unwrap(),
            fs::read(c.path("workflow.json")).unwrap()
        );
        for name in ["workflow.mermaid.md", "workflow.html"] {
            assert!(files(&audit, name).is_empty())
        }
    }
}
#[test]
fn inspect_large_workflow_returns_only_its_location_and_size() {
    let c = Case::new();
    let mut w = workflow();
    w["nodes"]["state.start"]["description"] = json!("i".repeat(256 * 1024));
    c.write("workflow.json", &w);
    let file = c.path("workflow.json");
    let bytes = fs::read(&file).unwrap();
    let out = c.run(
        &[
            "skill",
            "inspect-workflow",
            "--workflow-file",
            "workflow.json",
        ],
        0,
    );
    assert!(out.stdout.len() < 4096);
    assert!(!text(&out).contains(&"i".repeat(1024)));
    let response: V = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(response["status"], "succeeded");
    assert_eq!(response["workflow_json_file"], json!(file));
    assert_eq!(response["workflow_json_bytes"], bytes.len());
    assert_eq!(bytes, fs::read(file).unwrap());
}
fn delivery(a: &V, workspace: &Path, generation: &str, mirror: bool) {
    let d = &a["mermaid_delivery"];
    assert_eq!(
        d["status"],
        if mirror {
            "workspace_mirror"
        } else {
            "runtime_path_only"
        }
    );
    assert_eq!(d["generation_status"], generation);
    assert_eq!(d["artifact_generated"], true);
    assert_eq!(d["link_resolvable"], mirror);
    assert_eq!(d["visual_preview_rendered"], false);
    assert_eq!(d["card_display_available"], false);
    assert!(d["card_fallback"].is_null());
    assert_eq!(d["preview_status"], "html_available");
    if mirror {
        assert_eq!(d["mirror_status"], "copied");
    }
    for key in ["mermaid", "html", "analysis", "dataflow"] {
        let uri = &a[format!("{key}_file")];
        let source = from_url(uri);
        assert!(source.is_file());
        for escaped in ["Folder%20With%20Spaces", "%23", "%25"] {
            assert!(uri.as_str().unwrap().contains(escaped));
        }
        assert_eq!(d[format!("{key}_sha256")].as_str().unwrap().len(), 64);
        if matches!(key, "mermaid" | "html") {
            assert_eq!(d[format!("{key}_exists")], true);
            assert_eq!(d[format!("{key}_readable")], true);
        }
        if matches!(key, "mermaid" | "html") {
            assert_eq!(
                d[format!("{key}_size_bytes")],
                fs::metadata(&source).unwrap().len()
            );
            assert_eq!(d[format!("{key}_file")], *uri);
        }
        let target = &d[format!("workspace_{key}_file")];
        let relative = &d[format!("workspace_relative_{key}_file")];
        if mirror {
            assert!(target.as_str().unwrap().contains("%20"));
            let path = from_url(target);
            assert_eq!(
                path.strip_prefix(workspace)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/"),
                relative.as_str().unwrap()
            );
            assert_eq!(fs::read(source).unwrap(), fs::read(path).unwrap());
        } else {
            assert!(target.is_null());
            assert!(relative.is_null());
        }
    }
    assert!(Path::new(a["workflow_backup_file"].as_str().unwrap()).is_file());
}
#[test]
fn native_progress_mirrors_all_links_and_falls_back_per_generation() {
    for module in ["agent", "skill"] {
        for mode in ["ok", "block", "nested", "file"] {
            let c = Case::new();
            let workspace = c.path("visible artifacts");
            fs::create_dir_all(&workspace).unwrap();
            let ws = match mode {
                "block" => {
                    fs::write(workspace.join("temp"), "not a directory").unwrap();
                    workspace.clone()
                }
                "nested" => {
                    fs::write(workspace.join("temp"), "blocked").unwrap();
                    workspace.join("temp").join("next")
                }
                "file" => {
                    fs::write(workspace.join("file"), "blocked").unwrap();
                    workspace.join("file")
                }
                _ => workspace.clone(),
            };
            let out = if module == "agent" {
                c.run(
                    &[
                        "agent",
                        "run",
                        "--objective-file",
                        "objective.md",
                        "--context-file",
                        "context.json",
                        "--session-dir",
                        "session",
                        "--audit-output",
                        "audit",
                        "--workspace-root",
                        ws.to_str().unwrap(),
                    ],
                    3,
                )
            } else {
                let mut w = workflow();
                let t = &mut w["nodes"]["transition.run"];
                t["$kind"] = json!("command");
                t["stepKind"] = json!("modelThink");
                t["command"] =
                    json!({"kind":"tool","name":"draft","parameters":{"resumeOutputKey":"answer"}});
                c.write("workflow.json", &w);
                c.run(
                    &[
                        "skill",
                        "run",
                        "--workflow-file",
                        "workflow.json",
                        "--audit-output",
                        "audit",
                        "--workspace-root",
                        ws.to_str().unwrap(),
                    ],
                    3,
                )
            };
            let frames = frames(&out);
            assert!(
                frames.iter().any(|f| f["type"]
                    == if module == "agent" {
                        "progress"
                    } else {
                        "boundary"
                    }),
                "{}",
                text(&out).chars().take(450).collect::<String>()
            );
            let p = frames
                .iter()
                .filter_map(|x| x.get("payload"))
                .find(|p| p["audit_artifacts"].is_object())
                .unwrap();
            let a = &p["audit_artifacts"];
            assert_eq!(a["output_root"], json!(c.path("audit")));
            delivery(a, &workspace, "fresh", mode == "ok");
            let d = &a["mermaid_delivery"];
            if mode != "ok" {
                assert_eq!(d["mirror_status"], "failed");
                assert!(!d["mirror_error"].as_str().unwrap().is_empty());
            }
            for (index, key) in ["mermaid", "html", "analysis", "dataflow"]
                .iter()
                .enumerate()
            {
                let expected = if mode == "ok" {
                    &d[format!("workspace_{key}_file")]
                } else {
                    &a[format!("{key}_file")]
                };
                assert_eq!(p["must_show_to_user_files"][index], *expected);
                assert!(
                    p["must_show_to_user_files"]
                        .as_array()
                        .unwrap()
                        .contains(&a[format!("{key}_file")])
                );
            }
            assert!(
                p["must_show_to_user_files"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|url| json!(from_url(url)) == a["workflow_backup_file"])
            );
            if module == "agent" {
                assert_eq!(p["status"], "blocked");
                assert!(
                    p["workflow_location_summary"]
                        .as_str()
                        .unwrap()
                        .contains("AO workflow is blocked")
                );
                let id = p["session_id"].as_str().unwrap();
                let sidecar = c.path(&format!("session/session_{id}_runtime.workflow.json"));
                assert_eq!(p["workflow_instance_file"], json!(sidecar));
                assert!(sidecar.is_file());
                let body = fs::read_to_string(from_url(&a["mermaid_file"])).unwrap();
                assert!(body.starts_with("```mermaid\n\n"));
                assert!(body.contains("\n```"));
                assert!(!files(&c.path("audit"), "workflow.mermaid.md").is_empty());
                assert!(!files(&c.path("audit"), "workflow.html").is_empty());
            } else {
                assert!(
                    p["workflow_location_summary"]
                        .as_str()
                        .unwrap()
                        .contains("SO workflow is")
                );
            }
        }
    }
}

#[test]
fn successful_skill_run_emits_progress_pair_and_encoded_file_urls() {
    let c = Case::new();
    let out = c.run(
        &[
            "skill",
            "run",
            "--workflow-file",
            "workflow.json",
            "--context-file",
            "context.json",
            "--audit-output",
            "audit",
        ],
        0,
    );
    let f = frames(&out);
    assert!(f.iter().any(|x| x["type"] == "result"));
    let p = &f.iter().find(|x| x["type"] == "progress").unwrap()["payload"];
    let a = &p["audit_artifacts"];
    delivery(a, &c.0, "fresh", false);
    assert!(
        p["workflow_location_summary"]
            .as_str()
            .unwrap()
            .contains("SO workflow is")
    );
    let restored: V = serde_json::from_slice(&serde_json::to_vec(a).unwrap()).unwrap();
    for (i, name) in ["mermaid", "html", "analysis", "dataflow"]
        .iter()
        .enumerate()
    {
        let url = &p["must_show_to_user_files"][i];
        assert_eq!(restored[format!("{name}_file")], *url);
        let path = from_url(url);
        assert!(path.starts_with(c.path("audit")));
        assert!(path.is_file());
    }
}
fn compile(c: &Case) -> PathBuf {
    PathBuf::from(
        c.json(&[
            "skill",
            "compile",
            "--workflow-file",
            "workflow.json",
            "--audit-output",
            "source",
        ])["compile_audit_path"]
            .as_str()
            .unwrap(),
    )
}
fn copy<'a>(s: &'a Path, workspace: &'a Path) -> Vec<&'a str> {
    vec![
        "skill",
        "copy-audit-step",
        "--source-step",
        s.to_str().unwrap(),
        "--workflow-id",
        "audit-reuse-target",
        "--sequence",
        "1",
        "--action",
        "verified",
        "--audit-output",
        "copied",
        "--reason",
        "verified inputs",
        "--verified-by",
        "test-reviewer",
        "--workspace-root",
        workspace.to_str().unwrap(),
    ]
}
#[test]
fn verified_copy_hashes_every_file_and_marks_non_execution_evidence() {
    let c = Case::new();
    let mut w = workflow();
    w["instanceId"] = json!("audit-reuse-source");
    c.write("workflow.json", &w);
    let s = compile(&c);
    let workspace = c.path("workspace");
    let args = copy(&s, &workspace);
    let out = c.run(&args, 0);
    assert!(out.stderr.is_empty());
    let a: V = serde_json::from_slice(&out.stdout).unwrap();
    let dir = Path::new(a["step_directory"].as_str().unwrap());
    let manifest = Path::new(a["reuse_manifest_file"].as_str().unwrap());
    let m = read(manifest);
    assert_eq!(a["output_root"], json!(c.path("copied")));
    assert_eq!(a["workflow_id"], "audit-reuse-target");
    assert_eq!(a["reuse_verified_by"], "test-reviewer");
    assert_eq!(a["reuse_reason"], "verified inputs");
    assert_eq!(a["reused_from_step_directory"], json!(s));
    assert_eq!(a["mermaid_delivery"]["source_step_directory"], json!(s));
    assert_eq!(
        a["compile_feedback_file"],
        json!(dir.join("workflow.compile-feedback.json"))
    );
    assert_eq!(manifest, dir.join("audit-reuse.json"));
    assert_eq!(m["source_step_directory"], json!(s));
    assert_eq!(m["destination_step_directory"], json!(dir));
    assert_eq!(m["source_workflow_id"], "audit-reuse-source");
    assert_eq!(m["verified_by"], "test-reviewer");
    for v in [&a, &m] {
        assert_eq!(v["artifact_origin"], "verified-copy");
        assert_eq!(v["official_execution_evidence"], false);
    }
    let hashes = m["source_file_sha256"].as_object().unwrap();
    assert_eq!(hashes.len(), 6);
    for (name, hash) in hashes {
        assert_eq!(hash.as_str().unwrap().len(), 64);
        assert_eq!(
            fs::read(s.join(name)).unwrap(),
            fs::read(dir.join(name)).unwrap()
        );
    }
    for (key, file) in [
        ("mermaid", "workflow.mermaid.md"),
        ("html", "workflow.html"),
        ("analysis", "workflow.analysis.json"),
        ("dataflow", "workflow.dataflow.json"),
    ] {
        assert_eq!(a["mermaid_delivery"][format!("{key}_sha256")], hashes[file]);
    }
    delivery(&a, &workspace, "reused", true);
    let err = c.run(&args, 2);
    assert!(text(&err).contains("already contains files or directories"));
    assert_eq!(m, read(manifest));
}
#[test]
fn copy_refuses_missing_malformed_or_unverifiable_sources_without_partial_evidence() {
    for invalid in ["missing", "{", "null", "{}", "empty"] {
        let c = Case::new();
        let source = c.path("source");
        fs::create_dir_all(&source).unwrap();
        fs::write(source.join("workflow.mermaid.md"), "flowchart TD").unwrap();
        if invalid != "missing" {
            fs::write(
                source.join("workflow.html"),
                if invalid == "empty" {
                    ""
                } else {
                    "<html></html>"
                },
            )
            .unwrap();
            fs::write(source.join("workflow.json"), invalid).unwrap();
        }
        let err = c.run(&copy(&source, &c.path("workspace")), 2);
        let msg = text(&err);
        match invalid {
            "missing" => {
                for needle in ["Missing required files", "workflow.html", "workflow.json"] {
                    assert!(msg.contains(needle), "{msg}");
                }
            }
            "empty" => assert!(msg.contains("empty audit artifact"), "{msg}"),
            _ => assert!(msg.contains("invalid workflow.json"), "{msg}"),
        }
        assert!(
            !c.path("copied/wf-audit-reuse-target/step-0001-verified")
                .exists()
        );
    }
}
#[test]
fn reuse_records_fresh_runtime_only_after_execution_and_updated_renders() {
    let c = Case::new();
    let source = compile(&c);
    let out = c.run(
        &[
            "skill",
            "run",
            "--workflow-file",
            "workflow.json",
            "--audit-output",
            "dest",
            "--reuse-audit-step",
            source.to_str().unwrap(),
            "--reuse-audit-reason",
            "verified inputs",
            "--reuse-audit-verified-by",
            "reviewer",
        ],
        0,
    );
    assert!(out.stderr.is_empty());
    let msg = text(&out);
    assert!(msg.contains("audit-reuse.json"));
    assert!(msg.contains("Mermaid render updated in this call."));
    assert!(
        fs::read_to_string(c.path("workflow.json.events.jsonl"))
            .unwrap()
            .contains("transition.run")
    );
    assert!(files(&c.path("dest"), "workflow.mermaid.md").len() >= 2);
    let manifests = files(&c.path("dest"), "audit-reuse.json");
    assert_eq!(manifests.len(), 1);
    let manifest = &manifests[0];
    let step = manifest.parent().unwrap();
    let m = read(manifest);
    let w = read(&step.join("workflow.json"));
    let persisted = read(&c.path("workflow.json"));
    assert_eq!(w["instanceId"], "sample");
    assert_ne!(w["status"], "readyToStart");
    assert_eq!(w["currentNodeId"], "state.done");
    assert!(w["version"].as_u64().unwrap() > 0);
    assert_eq!(persisted["status"], "succeeded");
    assert_eq!(persisted["currentNodeId"], w["currentNodeId"]);
    assert!(
        fs::read_to_string(step.join("workflow.mermaid.md"))
            .unwrap()
            .contains("state.done")
    );
    let html = fs::read_to_string(step.join("workflow.html")).unwrap();
    assert!(html.contains("wf-state-active"));
    assert!(html.contains("Done"));
    for file in ["workflow.json", "workflow.mermaid.md", "workflow.html"] {
        assert!(
            m["replaced_file_names"]
                .as_array()
                .unwrap()
                .contains(&json!(file))
        );
    }
    assert_eq!(m["copied_file_names"], json!([]));
    let f = frames(&out);
    let a = &f
        .iter()
        .find(|x| !x["payload"]["audit_artifacts"]["reuse_manifest_file"].is_null())
        .unwrap()["payload"]["audit_artifacts"];
    delivery(a, &c.0, "fresh", false);
    let returned = &f
        .iter()
        .find(|x| x["payload"]["audit_artifacts"]["reuse_manifest_file"] == json!(manifest))
        .unwrap()["payload"];
    let links = returned["must_show_to_user_files"].as_array().unwrap();
    for (i, key) in [
        "mermaid",
        "html",
        "analysis",
        "dataflow",
        "workflow_backup",
        "reuse_manifest",
    ]
    .iter()
    .enumerate()
    {
        let link = from_url(&links[i]);
        assert!(link.is_file());
        let file = &a[format!("{key}_file")];
        if i < 4 {
            assert_eq!(from_url(file), link)
        } else {
            assert_eq!(*file, json!(link));
        }
    }
    assert_eq!(
        returned["workflow_location_summary"]
            .as_str()
            .unwrap()
            .matches("Mermaid render updated in this call.")
            .count(),
        1
    );
    for v in [&m, a] {
        assert_eq!(v["artifact_origin"], "fresh-runtime");
        assert_eq!(v["official_execution_evidence"], true);
    }
}
