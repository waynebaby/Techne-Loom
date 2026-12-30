use super::*;
use std::path::{Component, PathBuf};

const RIDS: [&str; 8] = [
    "win-x64",
    "win-arm64",
    "linux-x64",
    "linux-arm64",
    "linux-musl-x64",
    "linux-musl-arm64",
    "osx-x64",
    "osx-arm64",
];

pub(super) fn read(t: &V, context: &V) -> Result<V> {
    let parameters = t["command"]["parameters"]
        .as_object()
        .ok_or("MemoryRead command parameters must be an object")?;
    let bounded = truthy(parameters.get("boundedContext"));
    let max_chars = parameters
        .get("maxContentCharacters")
        .and_then(as_text)
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(0);
    let context_kind = parameters
        .get("contextKind")
        .and_then(as_text)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "shared_enhancement_review_context".to_owned());
    let mut selected = serde_json::Map::new();
    let mut asset_root = None;

    if let Some(keys) = parameters.get("keys").and_then(V::as_array) {
        for key in keys
            .iter()
            .filter_map(as_text)
            .filter(|key| !key.trim().is_empty())
        {
            selected.insert(
                key.clone(),
                get_path(context, &key).cloned().unwrap_or(V::Null),
            );
        }
    }

    if let Some(assets) = parameters.get("checkedInAssets").and_then(V::as_array) {
        let root = resolve_asset_root(parameters, context)?;
        let mut snapshots = Vec::new();
        for asset in assets
            .iter()
            .filter_map(as_text)
            .filter(|path| !path.trim().is_empty())
        {
            let path = resolve_asset(&root, &asset)?;
            let content = snapshot::bounded(
                fs::read_to_string(&path)?,
                if bounded { max_chars } else { 0 },
            );
            snapshots.push(json!({"path":asset,"resolvedPath":path,"content":content}));
        }
        selected.insert("checkedInAssetRoot".into(), json!(root));
        selected.insert("checkedInAssets".into(), json!(snapshots));
        asset_root = Some(root);
        if bounded {
            selected.insert("context_kind".into(), json!(context_kind));
            selected.insert("bounded".into(), json!(true));
            let manifest = selected["checkedInAssets"]
                .as_array()
                .unwrap()
                .iter()
                .map(|asset| json!({"path":asset["path"],"resolvedPath":asset["resolvedPath"]}))
                .collect::<Vec<_>>();
            selected.insert("source_manifest".into(), json!(manifest));
            let digest = snapshot::hash(&selected, &t["command"]["parameters"]["keys"]);
            selected.insert("context_hash".into(), json!(digest));
        }
    }

    if let Some(contract) = parameters.get("targetContractPath").and_then(as_text)
        && !contract.trim().is_empty()
    {
        let root = match asset_root.clone() {
            Some(root) => root,
            None => resolve_asset_root(parameters, context)?,
        };
        let path = resolve_asset(&root, &contract)?;
        let bytes = fs::read(&path)?;
        let document: V = serde_json::from_slice(&bytes)?;
        validate_contract(&document)?;
        selected.insert(
            "target_skill_contract_evidence".into(),
            json!({
                "path":contract,"resolvedPath":path,"source_sha256":ask::sha256(&bytes),
                "parsed":true,"required_surfaces":["name","inputs","outputs","default_assumptions"]
            }),
        );
    }

    let manifest_targets = if let Some(manifest) = parameters
        .get("documentCopyManifestPath")
        .and_then(as_text)
        .filter(|path| !path.trim().is_empty())
    {
        let root = match asset_root.clone() {
            Some(root) => root,
            None => resolve_asset_root(parameters, context)?,
        };
        let path = resolve_asset(&root, &manifest)?;
        let evidence = validate_document_manifest(&root, &path, parameters)?;
        let targets = evidence["targetPaths"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        selected.insert("documentCopyManifest".into(), evidence);
        Some(targets)
    } else {
        None
    };

    if let Some(map) = parameters
        .get("nodeToFileMapPath")
        .and_then(as_text)
        .filter(|path| !path.trim().is_empty())
    {
        let root = match asset_root.clone() {
            Some(root) => root,
            None => resolve_asset_root(parameters, context)?,
        };
        let path = resolve_asset(&root, &map)?;
        let targets = manifest_targets.unwrap_or_default();
        selected.insert(
            "nodeToFileMap".into(),
            validate_node_map(&root, &path, &targets)?,
        );
    }
    Ok(V::Object(selected))
}

fn as_text(value: &V) -> Option<String> {
    value.as_str().map(str::to_owned).or_else(|| match value {
        V::Bool(value) => Some(value.to_string()),
        V::Number(value) => Some(value.to_string()),
        _ => None,
    })
}

fn truthy(value: Option<&V>) -> bool {
    value.is_some_and(|value| {
        value.as_bool().unwrap_or_else(|| {
            value
                .as_str()
                .is_some_and(|text| text.eq_ignore_ascii_case("true"))
        })
    })
}

fn get_path<'a>(root: &'a V, path: &str) -> Option<&'a V> {
    let mut current = root;
    for segment in path.split('.') {
        if segment.is_empty() {
            return None;
        }
        current = current.get(segment)?;
    }
    Some(current)
}

fn resolve_asset_root(parameters: &serde_json::Map<String, V>, context: &V) -> Result<PathBuf> {
    let value = if let Some(input) = parameters.get("assetRootInput").and_then(as_text) {
        get_path(context, &input)
            .and_then(as_text)
            .filter(|path| !path.trim().is_empty())
            .ok_or_else(|| {
                format!("MemoryRead assetRootInput '{input}' did not resolve to a path")
            })?
    } else if let Some(path) = parameters.get("assetRootPath").and_then(as_text) {
        if path.trim().is_empty() {
            return Err("MemoryRead assetRootPath must not be empty when provided".into());
        }
        path
    } else {
        return Err("MemoryRead checkedInAssets requires assetRootInput or assetRootPath".into());
    };
    let root = PathBuf::from(value).canonicalize()?;
    if !root.is_dir() {
        return Err("MemoryRead asset root must be a directory".into());
    }
    Ok(root)
}

fn resolve_asset(root: &Path, asset: &str) -> Result<PathBuf> {
    let normalized = asset.replace('\\', "/");
    let relative = Path::new(&normalized);
    if relative.is_absolute() || normalized.as_bytes().get(1) == Some(&b':') {
        return Err(format!("MemoryRead does not allow absolute asset path '{asset}'").into());
    }
    if !safe_relative(&normalized) {
        return Err(format!("MemoryRead '{asset}' escapes asset root").into());
    }
    let path = root.join(relative).canonicalize()?;
    if !path.starts_with(root) || !path.is_file() {
        return Err(
            format!("MemoryRead asset '{asset}' escapes asset root or is not a file").into(),
        );
    }
    Ok(path)
}

fn validate_contract(value: &V) -> Result<()> {
    if !value.is_object() || value["name"].as_str().is_none_or(str::is_empty) {
        return Err("target contract must be an object with a non-empty name".into());
    }
    for key in ["inputs", "outputs", "default_assumptions"] {
        if !value[key].is_object() {
            return Err(format!("target contract must contain object '{key}'").into());
        }
    }
    Ok(())
}

fn required<'a>(value: &'a V, key: &str, source: &Path) -> Result<&'a str> {
    value[key]
        .as_str()
        .filter(|text| !text.trim().is_empty())
        .ok_or_else(|| {
            format!(
                "manifest '{}' requires non-empty string '{key}'",
                source.display()
            )
            .into()
        })
}

fn safe_relative(value: &str) -> bool {
    let path = Path::new(value);
    !path.is_absolute()
        && !value.starts_with('/')
        && value.as_bytes().get(1) != Some(&b':')
        && !value.split('/').any(|segment| segment == "..")
        && !path.components().any(|part| {
            matches!(
                part,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
}

fn validate_document_manifest(
    root: &Path,
    manifest_path: &Path,
    parameters: &serde_json::Map<String, V>,
) -> Result<V> {
    let manifest: V = serde_json::from_slice(&fs::read(manifest_path)?)?;
    if !manifest.is_object() || required(&manifest, "schema_version", manifest_path)? != "1" {
        return Err("document-copy manifest must be an object with schema_version '1'".into());
    }
    let target_root = required(&manifest, "target_skill_root", manifest_path)?;
    let product = required(&manifest, "target_bound_product", manifest_path)?;
    let channel = required(&manifest, "target_bound_channel", manifest_path)?;
    let version = required(&manifest, "target_bound_version", manifest_path)?;
    if !matches!(product, "so" | "ao") || !matches!(channel, "beta" | "released") {
        return Err("document-copy manifest has unsupported target product or channel".into());
    }
    let lock_path = resolve_asset(root, "assets/so-workflow/so-package-lock.json")?;
    let lock: V = serde_json::from_slice(&fs::read(&lock_path)?)?;
    if required(&lock, "resolved_version", &lock_path)? != version {
        return Err("document-copy manifest target version does not match package lock".into());
    }
    for bundle_name in ["runtime_bundle", "self_contained_runtime_bundle"] {
        if let Some(bundle) = lock.get(bundle_name) {
            let members = bundle
                .as_array()
                .ok_or("package lock bundle must be an array")?;
            if members
                .iter()
                .any(|item| item["resolved_version"].as_str() != Some(version))
            {
                return Err(
                    format!("package lock '{bundle_name}' contains a mismatched version").into(),
                );
            }
        }
    }
    let documents = manifest["documents"]
        .as_array()
        .filter(|items| !items.is_empty())
        .ok_or("document-copy manifest requires a non-empty documents array")?;
    let source_root = parameters
        .get("documentCopySourceRootPath")
        .and_then(as_text)
        .map(PathBuf::from);
    let mut evidence = Vec::new();
    let mut targets = Vec::new();
    for entry in documents {
        let target = required(entry, "target_path", manifest_path)?.replace('\\', "/");
        let source_product = required(entry, "source_product", manifest_path)?;
        let rid = required(entry, "source_package_rid", manifest_path)?;
        let package_id = required(entry, "source_package_id", manifest_path)?;
        let package_path =
            required(entry, "source_package_path", manifest_path)?.replace('\\', "/");
        let source_path = required(entry, "source_path", manifest_path)?.replace('\\', "/");
        let content_mode = required(entry, "content_mode", manifest_path)?;
        if source_product != product {
            return Err("source_product does not match target_bound_product".into());
        }
        if !rid.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') {
            return Err(format!("unsafe source_package_rid '{rid}'").into());
        }
        if !RIDS.contains(&rid) {
            return Err(format!("unsupported source_package_rid '{rid}'").into());
        }
        if package_id != format!("Techne.Loom.Runtime.{rid}") {
            return Err("source_package_id does not match source_package_rid".into());
        }
        if !safe_relative(&package_path)
            || !safe_relative(&source_path)
            || !package_path.starts_with(&format!("tools/{rid}/docs/en/guides/"))
            || !package_path.ends_with(".md")
        {
            return Err("source_package_path must identify an English package guide page".into());
        }
        if !safe_relative(&target)
            || !target.starts_with(&format!("assets/so-workflow/reference/{source_product}/"))
            || target.rsplit('/').next().is_some_and(|name| {
                name.to_ascii_lowercase().starts_with("so-guide")
                    || name.to_ascii_lowercase().starts_with("ao-guide")
            })
        {
            return Err(format!(
                "'{target}' is outside the target-local {product} reference policy"
            )
            .into());
        }
        if content_mode != "full-document" {
            return Err("content_mode requires full-document".into());
        }
        if required(entry, "source_version", manifest_path)? != version {
            return Err("source_version does not match target_bound_version".into());
        }
        if required(entry, "source_channel", manifest_path)? != channel {
            return Err("source_channel does not match target_bound_channel".into());
        }
        if required(entry, "artifact_origin", manifest_path)? != "verified-copy" {
            return Err("artifact_origin requires verified-copy".into());
        }
        let authority_scope = required(entry, "authority_scope", manifest_path)?;
        let refreshed_by = required(entry, "refreshed_by", manifest_path)?;
        let expected_source = package_path
            .strip_prefix(&format!("tools/{rid}/"))
            .ok_or("source package path has invalid RID root")?;
        if source_path != expected_source {
            return Err("source_path does not match source_package_path".into());
        }
        let target_file = resolve_asset(root, &target)?;
        let mut candidates = Vec::new();
        if let Some(source_root) = &source_root {
            if matching_runtime_root(source_root, package_id, rid, version) {
                candidates.push(source_root.join(&source_path));
            }
            let nested = source_root.join("tools").join(rid);
            if matching_runtime_root(&nested, package_id, rid, version) {
                candidates.push(source_root.join(&package_path));
            }
        }
        if let Some(base) = env::current_exe()?.parent() {
            if matching_runtime_root(base, package_id, rid, version) {
                candidates.push(base.join(&source_path));
            }
            let nested = base.join("tools").join(rid);
            if matching_runtime_root(&nested, package_id, rid, version) {
                candidates.push(base.join(&package_path));
            }
        }
        let source_file = candidates
            .into_iter()
            .find(|path| path.is_file())
            .ok_or_else(|| {
                format!(
                    "document-copy source '{source_path}' was not found for provenance verification"
                )
            })?;
        let source = normalize_text(&fs::read_to_string(&source_file)?);
        let actual_hash = ask::sha256(source.trim_end().as_bytes());
        let declared_hash = required(entry, "source_sha256", manifest_path)?;
        if declared_hash.len() != 64
            || !declared_hash.bytes().all(|byte| byte.is_ascii_hexdigit())
            || !declared_hash.eq_ignore_ascii_case(&actual_hash)
        {
            return Err(
                format!("source_sha256 does not match the source file '{source_path}'").into(),
            );
        }
        let target_content = normalize_text(&fs::read_to_string(&target_file)?);
        if source.trim_end().is_empty() || !target_content.contains(source.trim_end()) {
            return Err(format!(
                "target copy '{target}' does not contain the complete source document"
            )
            .into());
        }
        targets.push(target.clone());
        evidence.push(json!({"targetPath":target,"sourcePath":source_path,"sourcePackageId":package_id,
            "sourcePackageRid":rid,"sourcePackagePath":package_path,"contentMode":content_mode,
            "sourceProduct":source_product,"sourceChannel":channel,"sourceVersion":version,
            "sourceSha256":declared_hash,"actualSourceSha256":actual_hash,"targetContainsCompleteSource":true,
            "sourceHashVerified":true,"sourceResolvedPath":source_file,"artifactOrigin":"verified-copy",
            "authorityScope":authority_scope,"refreshedBy":refreshed_by,"resolvedTargetPath":target_file}));
    }
    Ok(
        json!({"manifestPath":manifest_path,"packageLockPath":lock_path,"schemaVersion":"1","targetSkillRoot":target_root,
        "targetBoundProduct":product,"targetBoundChannel":channel,"targetBoundVersion":version,
        "documentCount":evidence.len(),"targetPaths":targets,"documents":evidence}),
    )
}

fn matching_runtime_root(root: &Path, package_id: &str, rid: &str, version: &str) -> bool {
    let path = root.join("runtime.json");
    let Ok(bytes) = fs::read(path) else {
        return false;
    };
    let Ok(manifest) = serde_json::from_slice::<V>(&bytes) else {
        return false;
    };
    manifest["schema"] == "techne-loom-runtime-v1"
        && manifest["package_id"] == package_id
        && manifest["version"] == version
        && manifest["rid"] == rid
        && manifest["docs_root"] == format!("tools/{rid}/docs/en")
}

fn normalize_text(value: &str) -> String {
    value
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .split('\n')
        .map(|line| line.trim_end_matches([' ', '\t']))
        .collect::<Vec<_>>()
        .join("\n")
}

fn validate_node_map(root: &Path, path: &Path, manifest_targets: &[V]) -> Result<V> {
    let content = fs::read_to_string(path)?;
    if !content
        .to_ascii_lowercase()
        .contains("relative to the target skill root")
    {
        return Err("node-to-file map must declare target-root-relative paths".into());
    }
    let mut checked = std::collections::BTreeSet::new();
    for line in content
        .lines()
        .filter(|line| line.trim_start().starts_with('|'))
    {
        let mut rest = line;
        while let Some(start) = rest.find('`') {
            rest = &rest[start + 1..];
            let Some(end) = rest.find('`') else { break };
            let candidate = rest[..end].trim().replace('\\', "/");
            rest = &rest[end + 1..];
            if candidate.contains("://") || candidate.starts_with('<') {
                continue;
            }
            let looks_like_path = candidate.contains('/')
                || [".md", ".json", ".cs"]
                    .iter()
                    .any(|suffix| candidate.to_ascii_lowercase().ends_with(suffix));
            if !looks_like_path {
                continue;
            }
            let file_name = candidate.rsplit('/').next().unwrap_or(&candidate);
            if !safe_relative(&candidate)
                || candidate.to_ascii_lowercase().starts_with("docs/")
                || candidate
                    .to_ascii_lowercase()
                    .starts_with(".agents/skills/")
                || file_name.to_ascii_lowercase().starts_with("so-guide")
                || file_name.to_ascii_lowercase().starts_with("ao-guide")
            {
                return Err(format!(
                    "node-to-file map contains path outside the target skill root: '{candidate}'"
                )
                .into());
            }
            resolve_asset(root, &candidate)?;
            checked.insert(candidate);
        }
    }
    let mut targets = Vec::new();
    for target in manifest_targets.iter().filter_map(V::as_str) {
        let target = target.replace('\\', "/");
        if !checked.contains(&target) {
            targets.push(target);
        }
    }
    if !targets.is_empty() {
        return Err(format!(
            "node-to-file map does not list manifest document path: {}",
            targets.join(", ")
        )
        .into());
    }
    Ok(
        json!({"path":path,"resolvedPath":path,"pathPolicy":"target-root-relative","contentLength":content.len(),"checkedInPaths":checked}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn temp_root(label: &str) -> PathBuf {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = env::temp_dir().join(format!(
            "loom-memory-{label}-{}-{nonce}",
            std::process::id()
        ));
        fs::create_dir_all(&root).unwrap();
        root
    }

    #[test]
    fn bounded_memory_read_returns_selected_keys_and_truncated_assets() {
        let root = temp_root("bounded");
        fs::create_dir_all(root.join("docs")).unwrap();
        fs::write(root.join("docs/context.md"), "abcdefghij").unwrap();
        let transition = json!({"command":{"parameters":{
            "keys":["plan.name"],
            "boundedContext":true,
            "maxContentCharacters":5,
            "contextKind":"review",
            "assetRootPath":root,
            "checkedInAssets":["docs/context.md"]
        }}});
        let result = read(&transition, &json!({"plan":{"name":"route"}})).unwrap();
        assert_eq!(result["plan.name"], "route");
        assert_eq!(
            result["checkedInAssets"][0]["content"],
            "abcde\n...[bounded context truncated]"
        );
        assert_eq!(result["context_kind"], "review");
        assert_eq!(result["bounded"], true);
        assert_eq!(result["source_manifest"].as_array().unwrap().len(), 1);
        assert_eq!(result["context_hash"].as_str().unwrap().len(), 64);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn checked_in_asset_resolution_rejects_parent_traversal() {
        let root = temp_root("path").canonicalize().unwrap();
        fs::write(root.join("inside.txt"), "inside").unwrap();
        assert!(resolve_asset(&root, "inside.txt").is_ok());
        assert!(resolve_asset(&root, "../outside.txt").is_err());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn target_contract_validation_requires_named_object_surfaces() {
        assert!(
            validate_contract(&json!({
                "name":"target","inputs":{},"outputs":{},"default_assumptions":{}
            }))
            .is_ok()
        );
        assert!(validate_contract(&json!({"name":"target","inputs":[]})).is_err());
    }

    #[test]
    fn document_manifest_accepts_verified_hash_and_rejects_mismatch() {
        let root = temp_root("manifest").canonicalize().unwrap();
        let source_root = root.join("runtime");
        let guide = source_root.join("docs/en/guides/guide.md");
        let target = root.join("assets/so-workflow/reference/so/guide.md");
        fs::create_dir_all(guide.parent().unwrap()).unwrap();
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        let source = "# Guide\nVerified source.\n";
        fs::write(&guide, source).unwrap();
        fs::write(&target, source).unwrap();
        fs::write(
            source_root.join("runtime.json"),
            serde_json::to_vec(&json!({
                "schema":"techne-loom-runtime-v1",
                "package_id":"Techne.Loom.Runtime.linux-x64",
                "version":"1.2.3",
                "rid":"linux-x64",
                "docs_root":"tools/linux-x64/docs/en"
            }))
            .unwrap(),
        )
        .unwrap();
        let lock_path = root.join("assets/so-workflow/so-package-lock.json");
        fs::create_dir_all(lock_path.parent().unwrap()).unwrap();
        fs::write(
            &lock_path,
            serde_json::to_vec(&json!({"resolved_version":"1.2.3"})).unwrap(),
        )
        .unwrap();
        let digest = ask::sha256(normalize_text(source).trim_end().as_bytes());
        let entry = json!({
            "target_path":"assets/so-workflow/reference/so/guide.md",
            "source_product":"so",
            "source_package_id":"Techne.Loom.Runtime.linux-x64",
            "source_package_rid":"linux-x64",
            "source_package_path":"tools/linux-x64/docs/en/guides/guide.md",
            "content_mode":"full-document",
            "source_path":"docs/en/guides/guide.md",
            "source_channel":"beta",
            "source_version":"1.2.3",
            "source_sha256":digest,
            "artifact_origin":"verified-copy",
            "authority_scope":"target skill reference",
            "refreshed_by":"unit test"
        });
        let manifest_path = root.join("manifest.json");
        let manifest = |entry: V| {
            json!({
                "schema_version":"1","target_skill_root":"example",
                "target_bound_product":"so","target_bound_channel":"beta",
                "target_bound_version":"1.2.3","documents":[entry]
            })
        };
        fs::write(
            &manifest_path,
            serde_json::to_vec(&manifest(entry.clone())).unwrap(),
        )
        .unwrap();
        let parameters = serde_json::Map::from_iter([(
            "documentCopySourceRootPath".to_owned(),
            json!(source_root),
        )]);
        let evidence = validate_document_manifest(&root, &manifest_path, &parameters).unwrap();
        assert_eq!(evidence["documentCount"], 1);
        assert_eq!(evidence["documents"][0]["sourceHashVerified"], true);

        let mut bad_entry = entry;
        bad_entry["source_sha256"] = json!("0".repeat(64));
        fs::write(
            &manifest_path,
            serde_json::to_vec(&manifest(bad_entry)).unwrap(),
        )
        .unwrap();
        assert!(validate_document_manifest(&root, &manifest_path, &parameters).is_err());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn node_map_requires_manifest_target_paths() {
        let root = temp_root("node-map").canonicalize().unwrap();
        let target = root.join("assets/so-workflow/reference/so/guide.md");
        let map = root.join("node-to-file-map.md");
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(&target, "guide").unwrap();
        fs::write(&map, "Paths are relative to the target skill root.\n| node | file |\n| n1 | `assets/so-workflow/reference/so/guide.md` |\n").unwrap();
        let result = validate_node_map(
            &root,
            &map,
            &[json!("assets/so-workflow/reference/so/guide.md")],
        )
        .unwrap();
        assert_eq!(result["pathPolicy"], "target-root-relative");
        assert!(validate_node_map(&root, &map, &[json!("missing.md")]).is_err());
        let _ = fs::remove_dir_all(root);
    }
}

#[cfg(test)]
mod parity;
