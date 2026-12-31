//! HTTP command dispatch for explicitly authored local workflow transitions.
//! The transport is in-process, including TLS and certificate validation.
use super::*;
use std::{sync::Arc, time::Duration};
use ureq::{Agent, tls::TlsConfig};

pub(super) fn client(redirects: u32, roots: Option<ureq::tls::RootCerts>) -> Agent {
    // The portable provider works on the existing Windows ARM64 and musl
    // runners without adding an external TLS library to installed runtimes.
    #[expect(
        deprecated,
        reason = "rustls 0.23 deprecates its ring constructor in favor of the larger AWS-LC provider"
    )]
    let tls = TlsConfig::builder()
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()));
    let tls = match roots {
        Some(certs) => tls.root_certs(certs),
        None => tls,
    }
    .build();
    Agent::config_builder()
        .tls_config(tls)
        .http_status_as_error(false)
        .max_redirects(redirects)
        .timeout_global(Some(Duration::from_secs(100)))
        .build()
        .into()
}

pub(super) fn execute(invocation: &V) -> Result<V> {
    let parameters = invocation
        .get("parameters")
        .filter(|p| p.is_object())
        .ok_or("HTTP invocation requires parameters.")?;
    let url = parameters["url"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or("HTTP invocation requires a 'url' parameter.")?;
    let uri = url.parse::<ureq::http::Uri>()?;
    if !matches!(uri.scheme_str(), Some("http" | "https")) || uri.host().is_none() {
        return Err("HTTP invocation requires an absolute HTTP or HTTPS URL.".into());
    }
    let agent = client(50, None);
    // Match both managed dispatchers. Only POST selects a body. Missing body
    // falls back to the whole parameter object, while explicit null stays null.
    let mut response = if parameters["method"]
        .as_str()
        .is_some_and(|s| s.eq_ignore_ascii_case("POST"))
    {
        let body = serde_json::to_vec(parameters.get("body").unwrap_or(parameters))?;
        agent
            .post(uri)
            .header("Content-Type", "application/json; charset=utf-8")
            .send(&body)?
    } else {
        agent.get(uri).call()?
    };
    let status = response.status();
    if !status.is_success() {
        return Err(format!(
            "Response status code does not indicate success: {} ({}).",
            status.as_u16(),
            status.canonical_reason().unwrap_or("Unknown")
        )
        .into());
    }
    // HttpClient buffers up to Int32.MaxValue. Never include response bodies
    // in diagnostics, especially when HTTP authentication fails.
    let text = response
        .body_mut()
        .with_config()
        .limit(i32::MAX as u64)
        .read_to_string()?;
    Ok(json!(text.strip_prefix('\u{feff}').unwrap_or(&text)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_and_non_http_urls_fail_before_dispatch() {
        for p in [
            V::Null,
            json!({}),
            json!({"url":"  "}),
            json!({"url":"file:///etc/hosts"}),
            json!({"url":"/somewhere"}),
        ] {
            assert!(execute(&json!({"parameters":p})).is_err());
        }
    }

    #[test]
    fn checked_tls_provider_constructs_without_a_platform_process() {
        let _ = client(50, None);
    }
}
