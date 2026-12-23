//! Checking that an address is a Harrier server before the app connects
//! to it, and telling it when the app closes.

use std::time::Duration;

/// How long to wait for a server to answer.
const TIMEOUT: Duration = Duration::from_secs(5);

/// macOS's own TLS and certificates on a Mac, as Safari would trust them.
#[cfg(target_os = "macos")]
fn tls() -> ureq::tls::TlsConfig {
    ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build()
}

#[cfg(not(target_os = "macos"))]
fn tls() -> ureq::tls::TlsConfig {
    ureq::tls::TlsConfig::default()
}

/// Asks the server at `origin` (see [`crate::parse_origin`]) for its
/// version, which it returns, failing when it cannot be reached or is not
/// a Harrier server.
pub fn check_server(origin: &str) -> Result<String, String> {
    let agent = agent();
    let url = format!("{origin}/api/version");
    let mut response = agent
        .get(&url)
        .call()
        .map_err(|e| format!("Could not reach {origin}: {e}"))?;
    let not_harrier = || format!("{origin} is not a Harrier server");
    if response.status() != 200 {
        return Err(not_harrier());
    }
    let body = response
        .body_mut()
        .read_to_string()
        .map_err(|_| not_harrier())?;
    let version: serde_json::Value = serde_json::from_str(&body).map_err(|_| not_harrier())?;
    if version["name"] != "harrier-server" {
        return Err(not_harrier());
    }
    Ok(version["version"].as_str().unwrap_or_default().to_string())
}

/// Tells the server at `origin` that the app showing its pages is
/// closing, so it backs up if its settings say to. Sent as the pages
/// would send it, from `origin`, which the server expects.
pub fn tell_server_closing(origin: &str) -> Result<(), String> {
    let response = agent()
        .post(&format!("{origin}/api/invoke/back_up_on_close"))
        .header("Origin", origin)
        .header("Content-Type", "application/json")
        .send("{}")
        .map_err(|e| format!("Could not reach {origin}: {e}"))?;
    match response.status().as_u16() {
        200 => Ok(()),
        status => Err(format!("{origin} answered {status}")),
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .tls_config(tls())
        .http_status_as_error(false)
        .timeout_global(Some(TIMEOUT))
        .build()
        .into()
}
