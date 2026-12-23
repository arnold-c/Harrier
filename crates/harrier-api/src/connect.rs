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

/// What became of telling a server the app is closing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Closing {
    /// It backed up, or doesn't back up on close.
    Done,
    /// It backs up on close but could not, and says why, such as a backup
    /// folder outside the folders it allows.
    Refused(String),
    /// It could not be reached, so whether it backs up on close is not
    /// known.
    Unreachable(String),
}

/// Tells the server at `origin` that the app showing its pages is
/// closing, so it backs up if its settings say to. Sent as the pages
/// would send it, from `origin`, which the server expects.
pub fn tell_server_closing(origin: &str) -> Closing {
    let sent = agent()
        .post(&format!("{origin}/api/invoke/back_up_on_close"))
        .header("Origin", origin)
        .header("Content-Type", "application/json")
        .send("{}");
    let mut response = match sent {
        Ok(response) => response,
        Err(e) => return Closing::Unreachable(format!("Could not reach {origin}: {e}")),
    };
    if response.status() == 200 {
        return Closing::Done;
    }
    let status = response.status().as_u16();
    let message = response
        .body_mut()
        .read_to_string()
        .ok()
        .and_then(|body| serde_json::from_str::<serde_json::Value>(&body).ok())
        .and_then(|v| v["message"].as_str().map(str::to_string))
        .unwrap_or_else(|| format!("{origin} answered {status}"));
    Closing::Refused(message)
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .tls_config(tls())
        .http_status_as_error(false)
        .timeout_global(Some(TIMEOUT))
        .build()
        .into()
}
