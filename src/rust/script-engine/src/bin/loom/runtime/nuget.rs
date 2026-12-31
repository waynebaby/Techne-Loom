use super::*;
use base64::prelude::*;
use ring::digest::{SHA256, SHA512, digest};
use std::{
    io::Read,
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_PACKAGE: u64 = 128 << 20;
fn sha512(data: &[u8]) -> String {
    BASE64_STANDARD.encode(digest(&SHA512, data))
}
fn key(data: &[u8]) -> String {
    BASE64_URL_SAFE_NO_PAD.encode(digest(&SHA256, data))
}

fn download(p: &Package, local: Option<&Path>) -> Result<Vec<u8>> {
    // Honor explicitly configured enterprise roots without disabling TLS verification.
    let roots = if let Some(path) = env::var_os("SSL_CERT_FILE") {
        let pem = fs::read(path)?;
        let mut certs = Vec::new();
        for entry in ureq::tls::parse_pem(&pem) {
            if let ureq::tls::PemItem::Certificate(c) = entry? {
                certs.push(c)
            }
        }
        if certs.is_empty() {
            return Err("empty SSL_CERT_FILE".into());
        }
        Some(certs.into())
    } else {
        None
    };
    let agent = http::client(0, roots);
    acquire_public(p, local, |url, limit| {
        let mut response = agent.get(url).call()?;
        // Registration can trail the flat container. Retain already downloaded
        // bytes while polling the same metadata URL, never an alternate host.
        for delay in [1, 2, 4] {
            if response.status() != 404 || url.ends_with(".nupkg") {
                break;
            }
            std::thread::sleep(std::time::Duration::from_secs(delay));
            response = agent.get(url).call()?;
        }
        if response.status() != 200 {
            return Err(format!("NuGet {} for {url}", response.status()).into());
        }
        Ok(response
            .body_mut()
            .with_config()
            .limit(limit)
            .read_to_vec()?)
    })
}

fn acquire_public(
    p: &Package,
    local: Option<&Path>,
    mut get: impl FnMut(&str, u64) -> Result<Vec<u8>>,
) -> Result<Vec<u8>> {
    let id = p.id.to_ascii_lowercase();
    let v = p.version;
    let flat = format!("https://api.nuget.org/v3-flatcontainer/{id}/{v}/{id}.{v}.nupkg");
    let registration = format!("https://api.nuget.org/v3/registration5-gz-semver2/{id}/{v}.json");
    let cached = local.and_then(|f| bounded(f).ok());
    let data = match &cached {
        Some(_) => None,
        None => Some(get(&flat, MAX_PACKAGE)?),
    };
    let leaf: V = serde_json::from_slice(&get(&registration, 1 << 20)?)?;
    let catalog = match &leaf["catalogEntry"] {
        V::String(url) if url.starts_with("https://api.nuget.org/v3/catalog0/") => {
            serde_json::from_slice(&get(url, 4 << 20)?)?
        }
        object @ V::Object(_) => object.clone(),
        _ => return Err("invalid NuGet catalog source".into()),
    };
    if field(&catalog, "id")?.to_ascii_lowercase() != id
        || catalog["version"] != v
        || !field(&catalog, "packageHashAlgorithm")?
            .replace('-', "")
            .eq_ignore_ascii_case("sha512")
    {
        return Err("NuGet catalog does not match the exact package".into());
    }
    let expected = field(&catalog, "packageHash")?;
    if let Some(bytes) = cached
        && sha512(&bytes) == expected
    {
        return Ok(bytes);
    }
    let bytes = match data {
        Some(d) => d,
        None => get(&flat, MAX_PACKAGE)?,
    };
    if sha512(&bytes) != expected {
        return Err("NuGet SHA-512 mismatch".into());
    }
    Ok(bytes)
}

fn bounded(path: &Path) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    fs::File::open(path)?
        .take(MAX_PACKAGE + 1)
        .read_to_end(&mut data)?;
    if data.len() as u64 > MAX_PACKAGE {
        return Err("oversized package".into());
    }
    Ok(data)
}

fn from_source(p: &Package, feed: Option<&Path>, offline: bool) -> Result<Vec<u8>> {
    let name = format!("{}.{}.nupkg", p.id, p.version);
    if let Some(dir) = feed {
        let bytes = bounded(&dir.join(&name))?;
        if sha512(&bytes) != fs::read_to_string(dir.join(format!("{name}.sha512")))?.trim() {
            return Err("candidate SHA-512 mismatch".into());
        }
        return Ok(bytes);
    }
    if offline {
        return Err("offline cache miss for exact package".into());
    }
    let packages = env::var_os("NUGET_PACKAGES")
        .map(PathBuf::from)
        .or_else(|| {
            env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
                .map(|h| Path::new(&h).join(".nuget/packages"))
        });
    let global = packages.map(|r| {
        r.join(p.id.to_ascii_lowercase())
            .join(p.version)
            .join(name.to_ascii_lowercase())
    });
    download(p, global.as_deref())
}

fn private(path: &Path) -> Result<()> {
    let mut dir = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        dir.mode(0o700);
    }
    dir.recursive(true).create(path)?;
    let meta = path.symlink_metadata()?;
    if !meta.is_dir() {
        return Err("expected private cache directory".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: geteuid takes no arguments and has no preconditions.
        if meta.uid() != unsafe { libc::geteuid() } || meta.mode() & 0o022 != 0 {
            return Err("untrusted runtime cache".into());
        }
    }
    Ok(())
}

pub(super) fn acquire(
    p: &Package,
    cache: &Path,
    feed: Option<&Path>,
    offline: bool,
) -> Result<PathBuf> {
    private(cache)?;
    let mut root = cache.canonicalize()?;
    let source = match feed {
        Some(path) => key(std::path::absolute(path)?
            .to_str()
            .ok_or("invalid feed path")?
            .as_bytes()),
        None => "nuget".into(),
    };
    for part in [&source, p.implementation, &p.rid, p.version] {
        root.push(part);
        private(&root)?;
    }
    // Never overwrite a live executable. A corrupt extraction can be repaired
    // from a still verified package, even offline.
    let mut repair = None;
    for entry in fs::read_dir(&root)? {
        let entry = entry?;
        if !entry.file_type()?.is_dir() || entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        let dir = entry.path();
        let Ok(data) = bounded(&dir.join("package.nupkg")) else {
            continue;
        };
        if fs::read_to_string(dir.join("verified.sha512")).ok() != Some(sha512(&data)) {
            continue;
        }
        if archive::unpack(p, &data, &dir, true).is_ok() {
            return archive::verify_host(p, &dir);
        }
        repair = Some(data);
    }
    let data = match repair {
        Some(d) => d,
        None => from_source(p, feed, offline)?,
    };
    let nonce = format!(
        "{}-{}",
        std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
    );
    let stage = root.join(format!(".{nonce}"));
    let target = root.join(format!("{}-{nonce}", &key(&data)[..16]));
    fs::create_dir(&stage)?;
    let result = (|| -> Result<()> {
        archive::unpack(p, &data, &stage, false)?;
        fs::write(stage.join("package.nupkg"), &data)?;
        fs::write(stage.join("verified.sha512"), sha512(&data))?;
        archive::verify_host(p, &stage)?;
        fs::rename(&stage, &target)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&stage);
    }
    result?;
    archive::verify_host(p, &target)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_bytes_precede_catalog_and_must_match() {
        let p = select("1.2.3", None, None).unwrap();
        for pin in [sha512(b"package"), String::new(), "wrong".into()] {
            let mut calls = Vec::new();
            let result = acquire_public(&p, None, |url, _| {
                calls.push(url.to_owned());
                if calls.len() == 1 {
                    return Ok(b"package".to_vec());
                }
                Ok(serde_json::to_vec(
                    &json!({"catalogEntry":{"id":p.id,"version":p.version,"packageHashAlgorithm":"SHA512","packageHash":pin}}),
                )?)
            });
            assert_eq!(result.is_ok(), pin == sha512(b"package"));
            assert_eq!(calls.len(), 2);
            assert!(calls[0].ends_with(".nupkg") && calls[1].contains("registration5"));
        }
    }
    #[test]
    fn no_fallback_on_missing_redirect_or_access_failure() {
        let p = select("0.5.27-beta", None, None).unwrap();
        for status in ["404", "301", "403"] {
            let mut n = 0;
            assert!(
                acquire_public(&p, None, |url, _| {
                    n += 1;
                    assert!(url.contains(".rust."));
                    Err(status.into())
                })
                .is_err()
            );
            assert_eq!(n, 1)
        }
    }
    #[test]
    fn reject_untrusted_catalog_metadata() {
        let p = select("1.2.3", None, None).unwrap();
        for entry in [
            json!("https://example.com/"),
            json!({"id":"wrong","version":"1.2.3","packageHashAlgorithm":"SHA512"}),
            json!({"id":p.id,"version":"1.2.3","packageHashAlgorithm":"SHA1"}),
        ] {
            assert!(
                acquire_public(&p, None, |url, _| {
                    assert!(url.starts_with("https://api.nuget.org/"));
                    Ok(serde_json::to_vec(&json!({"catalogEntry":entry}))?)
                })
                .is_err()
            )
        }
    }
}
