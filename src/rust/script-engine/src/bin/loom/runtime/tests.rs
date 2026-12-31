use super::*;

#[test]
fn stable_and_beta_cli_and_mcp_always_select_rust() {
    for version in ["0.5.27", "0.5.27-beta"] {
        for module in [None, Some("skill"), Some("agent")] {
            let pkg = select(version, None, module).unwrap();
            assert_eq!(pkg.implementation, "rust");
            assert_eq!(
                pkg.id,
                format!("Techne.Loom.Runtime.Rust.{}", rid().unwrap())
            );
            assert_eq!(pkg.version, version);
        }
    }
}

#[test]
fn preserve_recorded_owners_and_reject_wrong_version_or_module() {
    for owner in ["rust", "dotnet"] {
        for (kind, module, other) in [("ao", "agent", "skill"), ("so", "skill", "agent")] {
            for version in ["0.5.14", "0.5.14-beta"] {
                let w = json!({"instanceId":"saved","runtimeBinding":format!("{owner}-{kind}"),"runtimeVersion":version,"activeWaitGroups":[{"waitId":"pending"}]});
                assert_eq!(
                    select(version, Some(&w), Some(module))
                        .unwrap()
                        .implementation,
                    owner
                );
                assert!(select(version, Some(&w), Some(other)).is_err());
                assert!(select("0.5.15", Some(&w), None).is_err());
            }
        }
    }
}

#[test]
fn old_sessions_before_runtime_binding_require_history_and_an_explicit_version() {
    let w = json!({"instanceId":"old","executionEvents":[{"event":"started"}]});
    assert_eq!(
        select("0.5.1", Some(&w), None).unwrap().implementation,
        "dotnet"
    );
    for v in [
        json!({}),
        json!({"instanceId":"old"}),
        json!({"instanceId":"old","history":[]}),
        json!({"instanceId":"old","history":[{}],"runtimeBinding":null}),
        json!({"instanceId":"old","history":[{}],"runtimeVersion":"0.5.1"}),
    ] {
        assert!(select("0.5.1", Some(&v), None).is_err());
    }
}

#[test]
fn templates_or_incomplete_sessions_never_select_managed() {
    let w = json!({"instanceId":"old","runtimeBinding":"dotnet-so","runtimeVersion":"0.5.1","history":[{"event":"started"}]});
    for (field, value) in [
        ("history", json!([])),
        ("instanceId", json!(" ")),
        ("runtimeVersion", V::Null),
        ("status", json!("readyToStart")),
        ("runtimeBinding", json!("other")),
    ] {
        let mut bad = w.clone();
        bad[field] = value;
        assert!(select("0.5.1", Some(&bad), None).is_err());
    }
}

#[test]
fn no_floating_versions_or_paths() {
    for v in [
        "",
        "1",
        "latest",
        "1.2.03",
        "0.5.27-rc",
        "0.5.27/../",
        "-beta",
        "0.5.27-beta-beta",
    ] {
        assert!(select(v, None, None).is_err());
    }
}

#[test]
fn either_shipping_skill_fails_closed_on_missing_or_mixed_pins() {
    for slug in ["loom-skill-enhancement", "loom-plan-execution"] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../.agents/skills")
            .join(slug)
            .join("assets/so-workflow/so-package-lock.json");
        let lock: V = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        validate_selection(&lock).unwrap();
        for (key, value) in [
            ("new_cli_and_mcp", json!("dotnet")),
            ("beta_new_cli_and_mcp", json!("auto")),
            (
                "rust_package_id_template",
                json!("Techne.Loom.Runtime.{rid}"),
            ),
            ("failure_is_absence", json!(true)),
            ("rust_absence_fallback", json!("dotnet")),
            (
                "new_beta_so_workflow",
                json!({"runtime_binding":"dotnet-so"}),
            ),
        ] {
            for invalid in [value, V::Null] {
                let mut candidate = lock.clone();
                candidate["runtime_implementation_selection"][key] = invalid;
                assert!(validate_selection(&candidate).is_err());
            }
        }
    }
}
