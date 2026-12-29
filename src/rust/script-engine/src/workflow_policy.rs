//! Versioned rules shared with native and standalone managed hosts.
pub fn catalog_v1() -> String {
    serde_json::json!({
        "version": 1,
        "diagnostics": crate::diagnostic::catalog_v1(),
        "admission": crate::admission::catalog_v1(),
        "handoff": crate::handoff_policy::catalog_v1(),
        "decisions": crate::decisions::catalog_v1(),
        "journal": crate::journal::catalog_v1(),
    })
    .to_string()
}

#[test]
fn managed_snapshot_matches_the_native_abi() {
    let expected = catalog_v1();
    assert_eq!(expected, include_str!("../workflow-policy.v1.json").trim());
    let mut bytes = vec![0u8; 65536];
    let mut len = 0;
    let status = unsafe {
        crate::ffi::loom_workflow_policy_catalog_v1(bytes.as_mut_ptr(), bytes.len(), &mut len)
    };
    assert_eq!(status, 0);
    assert_eq!(&bytes[..len], expected.as_bytes());
}
