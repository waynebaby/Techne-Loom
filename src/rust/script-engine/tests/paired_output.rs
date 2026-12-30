//! The paired job supplies independent workflow copies from compare_subtitle.py.
//! Both executables must satisfy the same Rust assertions, including the .NET
//! CliLifecycleFlagsBehaviorTests contract for a completed instance.
use serde_json::Value;
use std::path::PathBuf;
use std::process::Command;

fn required(name: &str) -> PathBuf {
    std::env::var_os(name)
        .unwrap_or_else(|| panic!("missing {name}"))
        .into()
}

#[test]
#[ignore = "requires both apphosts and the paired subtitle job's workflow copies"]
fn status_after_rejection_and_completion_is_read_only_on_both_hosts() {
    let root = required("LOOM_SUBTITLE_ARTIFACTS");
    for (host, app) in [
        ("dotnet", required("LOOM_DOTNET_APPHOST")),
        ("rust", required("LOOM_RUST_APPHOST")),
    ] {
        for (case, status, resumable, fresh) in [
            ("rejections/wrong-boolean", "blocked", true, false),
            ("valid", "completed", false, true),
        ] {
            let path = root.join(host).join(case).join("run.json");
            let before = std::fs::read(&path).unwrap();
            let result = Command::new(&app)
                .env("LOOM_NO_COMPAT_HINT", "1")
                .args(["skill", "status", "--workflow-file"])
                .arg(&path)
                .output()
                .unwrap();
            assert_eq!(result.status.code(), Some(0), "{host}/{case}: {result:?}");
            assert!(result.stderr.is_empty(), "{host}/{case}: {result:?}");
            assert_eq!(std::fs::read(&path).unwrap(), before, "{host}/{case}");
            let text = std::str::from_utf8(&result.stdout).unwrap();
            let frame: Value = serde_json::from_str(
                text.trim()
                    .strip_prefix("<so_property>")
                    .and_then(|s| s.strip_suffix("</so_property>"))
                    .unwrap_or_else(|| panic!("{host}/{case}: expected one SO frame")),
            )
            .unwrap();
            let payload = &frame["payload"];
            assert_eq!(frame["type"], "status", "{host}/{case}");
            assert_eq!(payload["status"], status, "{host}/{case}");
            assert_eq!(payload["can_resume"], resumable, "{host}/{case}");
            assert_eq!(payload["fresh_instance_required"], fresh, "{host}/{case}");
            assert_eq!(payload["instance_id"], "published");
            assert_eq!(payload["run_id"], "published");
            assert_eq!(payload["workflow_file"], path.to_str().unwrap());
            assert_eq!(
                payload["event_log_file"],
                format!("{}.events.jsonl", path.display())
            );
        }
    }
}

#[test]
#[ignore = "requires both apphosts"]
fn file_diagnostics_agree_on_both_hosts() {
    let root = required("LOOM_SUBTITLE_ARTIFACTS");
    let missing = root.join("there-is-no-workflow.json");
    assert!(root.is_dir() && !missing.exists());
    for app in [
        required("LOOM_DOTNET_APPHOST"),
        required("LOOM_RUST_APPHOST"),
    ] {
        for (path, code, expected, actual) in [
            (&root, "EXPECTED_FILE", "file", "directory"),
            (&missing, "FILE_NOT_FOUND", "existing file", "missing"),
        ] {
            let result = Command::new(&app)
                .env("LOOM_NO_COMPAT_HINT", "1")
                .args(["skill", "run", "--workflow-file"])
                .arg(path)
                .output()
                .unwrap();
            assert_eq!(result.status.code(), Some(2), "{app:?}: {result:?}");
            let text = std::str::from_utf8(&result.stdout).unwrap();
            let frame: Value = serde_json::from_str(
                text.trim()
                    .strip_prefix("<so_property>")
                    .and_then(|s| s.strip_suffix("</so_property>"))
                    .unwrap_or_else(|| panic!("{app:?}: {text}")),
            )
            .unwrap();
            assert_eq!(frame["type"], "error");
            assert_eq!(
                frame["payload"]["diagnostic"],
                serde_json::json!({
                    "code":code, "field":"--workflow-file", "expected":expected, "actual":actual
                }),
                "{app:?}: {text}"
            );
        }
    }
}
