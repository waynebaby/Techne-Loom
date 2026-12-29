//! Refresh the native-free .NET build input, never used by dual runtime packages.
fn main() -> std::io::Result<()> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("workflow-output.v1.json");
    let json = techne_loom_script_engine::workflow_output::catalog_v1();
    std::fs::write(path, format!("{json}\n"))?;
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("workflow-policy.v1.json");
    let json = techne_loom_script_engine::workflow_policy::catalog_v1();
    std::fs::write(path, format!("{json}\n"))
}
