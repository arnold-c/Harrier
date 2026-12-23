//! HTTP for the link: JSON requests carrying the link token. Tests stand
//! in their own [`LinkTransport`].

use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
}

/// Sends a request to bike maintenance: its status and body, whatever the
/// status; only failing to get an answer is an error.
pub trait LinkTransport: Send + Sync {
    fn call(
        &self,
        method: Method,
        url: &str,
        token: &str,
        body: Option<Vec<u8>>,
    ) -> Result<(u16, Vec<u8>), String>;
}

/// HTTPS (or HTTP on a private network) with `ureq` over rustls, checking
/// certificates against the system's trust store.
pub struct HttpLink {
    agent: ureq::Agent,
}

impl Default for HttpLink {
    fn default() -> Self {
        let tls = ureq::tls::TlsConfig::builder()
            .provider(ureq::tls::TlsProvider::Rustls)
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .build();
        let agent = ureq::Agent::config_builder()
            .tls_config(tls)
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(60)))
            .build()
            .into();
        Self { agent }
    }
}

impl LinkTransport for HttpLink {
    fn call(
        &self,
        method: Method,
        url: &str,
        token: &str,
        body: Option<Vec<u8>>,
    ) -> Result<(u16, Vec<u8>), String> {
        let bearer = format!("Bearer {token}");
        let answer = match method {
            Method::Get => self
                .agent
                .get(url)
                .header("Authorization", &bearer)
                .header("Accept", "application/json")
                .call(),
            Method::Post => self
                .agent
                .post(url)
                .header("Authorization", &bearer)
                .header("Accept", "application/json")
                .header("Content-Type", "application/json")
                .send(&body.unwrap_or_default()[..]),
        };
        let mut answer = answer.map_err(|e| format!("could not reach bike maintenance: {e}"))?;
        let status = answer.status().as_u16();
        let body = answer
            .body_mut()
            .with_config()
            .limit(64 * 1024 * 1024)
            .read_to_vec()
            .map_err(|e| format!("could not read bike maintenance's answer: {e}"))?;
        Ok((status, body))
    }
}
