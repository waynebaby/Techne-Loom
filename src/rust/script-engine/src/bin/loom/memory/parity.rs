//! Execute the same memoryRead path a native SO workflow uses, including
//! result projection and the terminal status, against isolated package files.
use super::*;
const DOCUMENT: &str = "assets/so-workflow/reference/so/runtime-contracts.md";
const MANIFEST: &str = "assets/so-workflow/reference/document-copy-manifest.json";
const MAP: &str = "assets/so-workflow/node-to-file-map.md";
const LOCK: &str = "assets/so-workflow/so-package-lock.json";
const GUIDE: &str = "docs/en/guides/so-guide-reference-contracts.md";
const RUNTIME: &str = "extracted-package/tools/win-x64";
const VERSION_ID: &str = "0.3.253-beta";
const SOURCE: &str = "# Package source";
struct Fixture {
    root: PathBuf,
    manifest: V,
    params: V,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
impl Fixture {
    fn new() -> Self {
        let root = super::tests::temp_root("document-parity")
            .canonicalize()
            .unwrap();
        let manifest = json!({"schema_version":"1","target_skill_root":"target","target_bound_product":"so","target_bound_channel":"beta","target_bound_version":VERSION_ID,"documents":[{
            "target_path":DOCUMENT,"source_path":GUIDE,"source_product":"so","source_channel":"beta","source_version":VERSION_ID,
            "source_package_id":"Techne.Loom.Runtime.win-x64","source_package_rid":"win-x64","source_package_path":format!("tools/win-x64/{GUIDE}"),
            "source_sha256":ask::sha256(SOURCE.as_bytes()),"authority_scope":"SO reference","refreshed_by":"native tests","artifact_origin":"verified-copy","content_mode":"full-document"}]});
        let params = json!({"assetRootInput":"target_skill_path","checkedInAssets":[MANIFEST,MAP,DOCUMENT],"documentCopyManifestPath":MANIFEST,"nodeToFileMapPath":MAP,"documentCopySourceRootPath":root.join("extracted-package")});
        let f = Self {
            root,
            manifest,
            params,
        };
        f.write("SKILL.md", "# Skill\n");
        f.write(LOCK, &json!({"resolved_version":VERSION_ID}).to_string());
        f.write(DOCUMENT, &format!("# Contract reference\n{SOURCE}\n"));
        f.write(&format!("{RUNTIME}/{GUIDE}"), &format!("{SOURCE}\r\n\r\n"));
        f.write(&format!("{RUNTIME}/runtime.json"),&json!({"schema":"techne-loom-runtime-v1","product":"loom","package_id":"Techne.Loom.Runtime.win-x64","version":VERSION_ID,"rid":"win-x64","docs_root":"tools/win-x64/docs/en"}).to_string());
        // The unpacked root must win over a file at the same relative path
        // under the target skill, even when that unrelated file exists.
        f.write(GUIDE, "# Unrelated local document\n");
        f.map(DOCUMENT);
        f
    }
    fn write(&self, relative: &str, text: &str) {
        let p = self.root.join(relative);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap()
    }
    fn map(&self, path: &str) {
        self.write(MAP,&format!("Paths are relative to the target skill root.\n| node | file |\n| inspect | `{MANIFEST}` and `{path}` |\n"));
    }
    fn advance(&self) -> V {
        self.write(MANIFEST, &self.manifest.to_string());
        let target = self.params.get("targetContractPath").is_some();
        let output = if target {
            "internal_document_evidence"
        } else {
            "inspection"
        };
        let mut fields = vec![
            json!({"path":"target_skill_path","owner":"caller","type":"string","nullable":false,"description":"Fixture root."}),
            json!({"path":output,"owner":"runtime","type":"object","nullable":false,"description":"Internal evidence."}),
        ];
        if target {
            for (path, kind) in [
                (
                    "internal_document_evidence.target_skill_contract_evidence",
                    "object",
                ),
                ("internal_document_evidence.checkedInAssetRoot", "string"),
                ("internal_document_evidence.checkedInAssets", "array"),
                ("target_skill_contract_evidence", "object"),
            ] {
                let mut spec = json!({"path":path,"type":kind,"owner":"runtime","nullable":false,"description":path});
                if kind == "array" {
                    spec["itemType"] = json!("object")
                }
                fields.push(spec);
            }
        }
        self.write("owner.json",&json!({"name":"owner","inputs":{},"outputs":{},"default_assumptions":{},"context_fields":{"schemaVersion":"loom.context-fields.v1","fields":fields}}).to_string());
        let mut w = json!({"instanceId":"memory-check","runtimeBinding":"rust-so","runtimeVersion":VERSION,"status":"readyToStart",
            "contractBinding":{"assetRootPath":self.root,"path":"owner.json","format":"json"},"context":{"target_skill_path":self.root},
            "expressionBinding":{"language":"lua","languageVersion":"5.4","contractId":"loom.expression.lua","contractVersion":"1"},
            "startNodeId":"state.start","endNodeId":"state.done","currentNodeId":"state.start","history":[],"activeWaitGroups":[],"version":0,
            "nodes":{
                "state.start":{"$kind":"state","id":"state.start","groups":[{"id":"group.inspect","transitionIds":["transition.inspect"]}]},
                "transition.inspect":{"$kind":"command","id":"transition.inspect","stepKind":"memoryRead","name":"Read","outputPath":output,"targetNodeId":"state.done",
                    "guardExpression":{"source":"return (true) == true"},"passExpression":{"source":"return (true) == true"},
                    "command":{"kind":"nativeCode","name":"workflow.inspectExistingWorkflowAssets","parameters":self.params}},
                "state.done":{"$kind":"state","id":"state.done","groups":[]}}});
        let catalog = workflow::validate(&w, "rust-so").unwrap();
        workflow::advance(&mut w, catalog, None, false, &mut |_| Ok(())).unwrap();
        w
    }
    fn success(&self) -> V {
        let w = self.advance();
        assert_eq!(w["status"], "succeeded", "{}", w["lastError"]);
        assert_eq!(w["currentNodeId"], "state.done");
        assert_eq!(w["history"][0]["passed"], true);
        w["context"].clone()
    }
    fn failure(&self, expected: &[&str]) {
        let w = self.advance();
        assert_eq!(w["status"], "failed", "{}", w["lastError"]);
        assert_eq!(w["history"][0]["passed"], false);
        assert!(w["context"].get("inspection").is_none());
        for part in expected {
            assert!(
                w["lastError"].as_str().is_some_and(|e| e.contains(part)),
                "expected {part}: {}",
                w["lastError"]
            );
        }
    }
}
#[test]
fn asset_root_required_and_platform_paths_confined() {
    let mut f = Fixture::new();
    f.params = json!({"checkedInAssets":["SKILL.md"]});
    f.failure(&["requires assetRootInput or assetRootPath"]);
    f.params["assetRootInput"] = json!("target_skill_path");
    for path in [
        "/absolute.md",
        "C:\\docs\\guide.md",
        "D:/doc.md",
        "\\\\server\\share\\file",
    ] {
        f.params["checkedInAssets"] = json!([path]);
        f.failure(&["does not allow absolute asset path"]);
    }
    for path in [
        "../outside.md",
        "..\\outside.md",
        "nested/../../outside.md",
        "a/../b",
    ] {
        f.params["checkedInAssets"] = json!([path]);
        f.failure(&["escapes asset root"]);
    }
    f.params["checkedInAssets"] = json!(["SKILL.md"]);
    let context = f.success();
    let inspection = &context["inspection"];
    assert_eq!(inspection["checkedInAssetRoot"], json!(f.root));
    assert_eq!(
        inspection["checkedInAssets"],
        json!([{"path":"SKILL.md","resolvedPath":f.root.join("SKILL.md"),"content":"# Skill\n"}])
    );
}
#[test]
fn target_contract_evidence_projects_from_internal_snapshot() {
    let mut f = Fixture::new();
    let path = "assets/so-workflow/contract.json";
    f.params = json!({"assetRootInput":"target_skill_path","checkedInAssets":[path],"targetContractPath":path,"outputBindings":{"target_skill_contract_evidence":"$context:internal_document_evidence.target_skill_contract_evidence"}});
    for invalid in [
        json!({}),
        json!({"name":"x","inputs":{},"outputs":[]}),
        json!({"name":"x","inputs":{},"outputs":{}}),
    ] {
        f.write(path, &invalid.to_string());
        f.failure(&["contract"]);
    }
    f.write(path,&json!({"name":"target-contract","inputs":{},"outputs":{},"default_assumptions":{},"rules":{"ready":true}}).to_string());
    let context = f.success();
    let evidence = &context["internal_document_evidence"]["target_skill_contract_evidence"];
    assert_eq!(evidence["parsed"], true);
    assert_eq!(evidence["path"], path);
    assert_eq!(*evidence, context["target_skill_contract_evidence"]);
}
#[test]
fn document_copy_provenance_matches_only_verified_package_roots() {
    let mut f = Fixture::new();
    for root in ["extracted-package", RUNTIME] {
        f.params["documentCopySourceRootPath"] = json!(f.root.join(root));
        let actual = f.success();
        let inspection = &actual["inspection"];
        let evidence = &inspection["documentCopyManifest"];
        assert_eq!(evidence["targetBoundVersion"], VERSION_ID);
        assert_eq!(evidence["documentCount"], 1);
        let doc = &evidence["documents"][0];
        assert_eq!(doc["targetContainsCompleteSource"], true);
        assert_eq!(doc["sourceHashVerified"], true);
        assert_eq!(
            doc["sourceResolvedPath"],
            json!(f.root.join(RUNTIME).join(GUIDE))
        );
        assert_eq!(
            inspection["nodeToFileMap"]["pathPolicy"],
            "target-root-relative"
        );
    }
    f.params
        .as_object_mut()
        .unwrap()
        .remove("documentCopySourceRootPath");
    f.failure(&["not found for provenance verification"]);
    f.params["documentCopySourceRootPath"] = json!(f.root.join("extracted-package"));
    let path = format!("{RUNTIME}/runtime.json");
    let runtime: V = serde_json::from_slice(&fs::read(f.root.join(&path)).unwrap()).unwrap();
    for key in ["rid", "schema", "docs_root", "package_id", "version"] {
        let mut invalid = runtime.clone();
        invalid[key] = json!("unrelated");
        f.write(&path, &invalid.to_string());
        f.failure(&["not found for provenance verification"]);
    }
}
#[test]
fn document_copy_entry_diagnostics_are_field_specific() {
    let mut f = Fixture::new();
    let original = f.manifest.clone();
    for (key, values, expected) in [
        (
            "source_version",
            vec!["0.3.248-beta", "1", "0.3.253", "other"],
            "target_bound_version",
        ),
        (
            "source_package_rid",
            vec!["win-x64/../linux-x64", "../linux-x64", "win\\x", "x:y"],
            "unsafe",
        ),
        (
            "source_package_rid",
            vec!["bogus", "linux-ppc", "win", "osx"],
            "unsupported",
        ),
        (
            "source_package_id",
            vec![
                "Techne.Loom.Runtime.linux-x64",
                "other",
                "Techne.Loom.Runtime.",
                "win-x64",
            ],
            "does not match",
        ),
        (
            "source_package_path",
            vec![
                "tools/win-x64/lib/so-guide-reference-contracts.md",
                "tools/win-x64/docs/zh/guides/doc.md",
                "tools/osx-x64/docs/en/guides/doc.md",
                "tools/win-x64/docs/en/guides/doc.txt",
            ],
            "English package guide page",
        ),
        (
            "content_mode",
            vec!["controlled-excerpt", "excerpt", "short", "partial"],
            "full-document",
        ),
        (
            "target_path",
            vec![
                "assets/so-workflow/reference/so/so-guide.md",
                "assets/so-workflow/reference/so/ao-guide.md",
                "docs/so-guide.md",
                "../outside.md",
            ],
            "outside the target-local so reference policy",
        ),
    ] {
        for value in values {
            f.manifest = original.clone();
            f.manifest["documents"][0][key] = json!(value);
            let expected_key = if key == "target_path" {
                "reference policy"
            } else {
                key
            };
            f.failure(&[expected_key, expected]);
        }
    }
    for key in [
        "source_package_id",
        "source_package_rid",
        "source_package_path",
        "source_version",
    ] {
        f.manifest = original.clone();
        f.manifest["documents"][0]
            .as_object_mut()
            .unwrap()
            .remove(key);
        f.failure(&[key]);
    }
    for hash in [
        "a".repeat(64),
        "0".repeat(63),
        "m".repeat(64),
        "1".repeat(65),
    ] {
        f.manifest = original.clone();
        f.manifest["documents"][0]["source_sha256"] = json!(hash);
        f.failure(&["source_sha256", "does not match the source file"]);
    }
}
#[test]
fn document_copy_requires_complete_targets_lock_and_map() {
    let f = Fixture::new();
    for text in [
        "# Contract reference\n",
        "",
        "# Package",
        "# Unrelated local document",
    ] {
        f.write(DOCUMENT, text);
        f.failure(&["does not contain the complete source document"]);
    }
    f.write(DOCUMENT, SOURCE);
    for path in [
        "../outside.md",
        "..\\outside.md",
        "/root.md",
        "C:/outside.md",
    ] {
        f.map(path);
        f.failure(&["outside the target skill root"]);
    }
    f.map("SKILL.md");
    f.failure(&["does not list manifest document path"]);
    f.map(DOCUMENT);
    for version in ["0.3.248-beta", "1.0.0", "0.3.253", "unknown"] {
        f.write(LOCK, &json!({"resolved_version":version}).to_string());
        f.failure(&["does not match package lock"]);
    }
}

// Exercise the real maps as installed. The managed reader requires the same
// ownership declaration even if every path in the table happens to exist.
fn installed_map(slug: &str) -> (PathBuf, Vec<V>) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../.agents/skills")
        .join(slug)
        .canonicalize()
        .unwrap();
    let manifest: V = serde_json::from_slice(&fs::read(root.join(MANIFEST)).unwrap()).unwrap();
    let targets = manifest["documents"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["target_path"].clone())
        .collect();
    (root, targets)
}

#[test]
fn shipped_enhancer_map_declares_its_root_and_covers_its_manifest() {
    let (root, targets) = installed_map("loom-skill-enhancement");
    let result = validate_node_map(&root, &root.join(MAP), &targets).unwrap();
    assert_eq!(result["pathPolicy"], "target-root-relative");
    assert!(
        result["checkedInPaths"]
            .as_array()
            .unwrap()
            .contains(&json!("SKILL.md"))
    );
}

#[test]
fn shipped_target_map_is_read_independently_of_its_enhancer() {
    let (root, targets) = installed_map("loom-plan-execution");
    let result = validate_node_map(&root, &root.join(MAP), &targets).unwrap();
    assert_eq!(result["pathPolicy"], "target-root-relative");
    assert!(
        !result["checkedInPaths"]
            .as_array()
            .unwrap()
            .contains(&json!(DOCUMENT))
    );
}

#[test]
fn maps_from_other_skills_cannot_satisfy_the_local_manifest() {
    let (owner, a) = installed_map("loom-skill-enhancement");
    let (target, b) = installed_map("loom-plan-execution");
    for (root, foreign) in [(&owner, &b), (&target, &a)] {
        let error = validate_node_map(root, &root.join(MAP), foreign).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("does not list manifest document path")
        );
    }
}

#[test]
fn descriptive_headings_cannot_replace_the_required_root_declaration() {
    let fixture = Fixture::new();
    for heading in [
        "relative to the enhancer root",
        "relative to the root of the skill being enhanced",
        "relative to a different skill",
        "",
    ] {
        fixture.write(MAP, &format!("{heading}\n| node | `{DOCUMENT}` |\n"));
        let err = validate_node_map(&fixture.root, &fixture.root.join(MAP), &[json!(DOCUMENT)])
            .unwrap_err();
        assert!(
            err.to_string()
                .contains("must declare target-root-relative paths")
        );
    }
}

#[test]
fn shipped_manifest_coverage_requires_each_document_in_a_table_row() {
    let (root, targets) = installed_map("loom-skill-enhancement");
    assert!(targets.len() >= 2);
    let f = Fixture::new();
    for target in &targets {
        f.write(target.as_str().unwrap(), "reference");
    }
    let a = targets[0].as_str().unwrap();
    let b = targets[1].as_str().unwrap();
    let declaration = "Paths are relative to the target skill root.";
    for table in [
        format!("| n | `{a}` |"),
        format!("| n | `{b}` |"),
        format!("`{a}` and `{b}`"),
        format!("| n | `{a}` and `{a}` |"),
    ] {
        f.write(MAP, &format!("{declaration}\n{table}\n"));
        let error = validate_node_map(&f.root, &f.root.join(MAP), &targets).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("does not list manifest document path")
        );
    }
    f.write(MAP, &format!("{declaration}\n| n | `{a}` and `{b}` |\n"));
    validate_node_map(&f.root, &f.root.join(MAP), &targets).unwrap();
    validate_node_map(&root, &root.join(MAP), &[]).unwrap();
}
