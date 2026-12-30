use std::process::{Command, Output};

fn cli(args: &[&str], suppression: Option<&str>) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_loom"));
    cmd.env_remove("LOOM_NO_COMPAT_HINT");
    if let Some(value) = suppression {
        cmd.env("LOOM_NO_COMPAT_HINT", value);
    }
    cmd.args(args).output().unwrap()
}

#[test]
fn first_line_uses_running_version_once_even_when_redirected() {
    let out = cli(&["--version"], None);
    assert!(out.status.success());
    let text = String::from_utf8(out.stdout).unwrap();
    let (line, body) = text.split_once('\n').unwrap();
    let identity: serde_json::Value = serde_json::from_str(body).unwrap();
    let v = identity["version"].as_str().unwrap();
    let branch = if v.contains('-') {
        "development"
    } else {
        "main"
    };
    assert_eq!(
        line.trim_end(),
        format!(
            "Skills + Designer {v} | Missing or mismatched? Update full skill: https://github.com/waynebaby/Techne-Loom/tree/{branch}/.agents/skills"
        )
    );
    assert!(out.stderr.is_empty());
}

#[test]
fn prefix_and_environment_preserve_raw_output() {
    for arg in [
        "--version",
        "--capabilities",
        "--help",
        "agent",
        "skill",
        "ask",
        "progress",
    ] {
        let prefixed = cli(&["--no-compat-hint", arg], None);
        let quiet = cli(&[arg], Some("1"));
        let shown = cli(&[arg], Some("0"));
        assert!(prefixed.status.success(), "{arg}");
        assert_eq!(prefixed.stdout, quiet.stdout);
        assert!(!quiet.stdout.is_empty());
        assert!(!quiet.stdout.starts_with(b"Skills"));
        assert!(shown.stdout.starts_with(b"Skills + Designer "));
        assert_eq!(
            shown.stdout.splitn(2, |c| *c == b'\n').nth(1).unwrap(),
            quiet.stdout
        );
    }
}

#[test]
fn suppression_is_exact_and_does_not_eat_command_arguments() {
    for value in ["", "true", "01", " 1"] {
        let out = cli(&["--version", "--no-compat-hint"], Some(value));
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.starts_with(b"Skills + Designer "));
    }
    let err = cli(&["--no-compat-hint", "unknown"], None);
    assert_eq!(err.status.code(), Some(2));
    assert!(err.stdout.is_empty());
    assert!(!err.stderr.is_empty());
}

#[test]
fn protocol_errors_never_emit_a_hint() {
    for module in ["agent", "skill"] {
        for route in ["mcp", "--mcp"] {
            let out = cli(&[module, route, "stdio", "invalid"], None);
            assert!(!out.status.success());
            assert!(out.stdout.is_empty());
        }
    }
    assert!(cli(&["--ask-user-worker"], None).stdout.is_empty());
}
