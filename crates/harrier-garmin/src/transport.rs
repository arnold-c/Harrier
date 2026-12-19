//! HTTP as the client needs it: GETs with a query and POSTs of a form,
//! answered with a status and the body. [`Http`] sends them; tests stand
//! in their own [`Transport`].

use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
}

/// A request: a GET with `query`, or a POST of `form`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub method: Method,
    pub url: String,
    pub query: Vec<(String, String)>,
    pub headers: Vec<(String, String)>,
    pub form: Vec<(String, String)>,
}

impl Request {
    pub fn get(url: impl Into<String>) -> Self {
        Self {
            method: Method::Get,
            url: url.into(),
            query: Vec::new(),
            headers: Vec::new(),
            form: Vec::new(),
        }
    }

    pub fn post(url: impl Into<String>) -> Self {
        Self {
            method: Method::Post,
            ..Self::get(url)
        }
    }

    pub fn query(mut self, key: &str, value: impl ToString) -> Self {
        self.query.push((key.into(), value.to_string()));
        self
    }

    pub fn header(mut self, key: &str, value: impl Into<String>) -> Self {
        self.headers.push((key.into(), value.into()));
        self
    }

    pub fn headers<'a>(self, headers: impl IntoIterator<Item = &'a (&'a str, &'a str)>) -> Self {
        headers
            .into_iter()
            .fold(self, |req, (k, v)| req.header(k, *v))
    }

    pub fn form(mut self, key: &str, value: impl Into<String>) -> Self {
        self.form.push((key.into(), value.into()));
        self
    }

    /// The header's value, if set.
    pub fn header_value(&self, key: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v.as_str())
    }
}

/// An answer: its status and body, whatever the status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
}

impl Response {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// Sends requests. Only failures to get any answer are errors.
pub trait Transport: Send + Sync {
    fn send(&self, request: &Request) -> Result<Response>;
}

/// The largest body read: original files of very long activities run to
/// tens of megabytes.
const BODY_LIMIT: u64 = 200 * 1024 * 1024;

/// HTTPS with `ureq`, waiting at least `spacing` between requests so a
/// sync of many activities does not hammer Garmin.
pub struct Http {
    agent: ureq::Agent,
    spacing: Duration,
    last: Mutex<Option<Instant>>,
}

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

impl Http {
    pub fn new(spacing: Duration) -> Self {
        let agent = ureq::Agent::config_builder()
            .tls_config(tls())
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(120)))
            .build()
            .into();
        Self {
            agent,
            spacing,
            last: Mutex::new(None),
        }
    }

    /// Waits until `spacing` has passed since the last request.
    fn pace(&self) {
        let mut last = self.last.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(wait) = last.and_then(|t| self.spacing.checked_sub(t.elapsed())) {
            std::thread::sleep(wait);
        }
        *last = Some(Instant::now());
    }
}

impl Default for Http {
    /// A second between requests.
    fn default() -> Self {
        Self::new(Duration::from_secs(1))
    }
}

impl Transport for Http {
    fn send(&self, r: &Request) -> Result<Response> {
        self.pace();
        let network = |e: ureq::Error| Error::Network(e.to_string());
        let answer = match r.method {
            Method::Get => {
                let req = r.query.iter().fold(self.agent.get(&r.url), |req, (k, v)| {
                    req.query(k.as_str(), v.as_str())
                });
                let req = r
                    .headers
                    .iter()
                    .fold(req, |req, (k, v)| req.header(k.as_str(), v.as_str()));
                req.call()
            }
            Method::Post => {
                let req = r
                    .headers
                    .iter()
                    .fold(self.agent.post(&r.url), |req, (k, v)| {
                        req.header(k.as_str(), v.as_str())
                    });
                req.send_form(r.form.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            }
        };
        let mut answer = answer.map_err(network)?;
        let status = answer.status().as_u16();
        let body = answer
            .body_mut()
            .with_config()
            .limit(BODY_LIMIT)
            .read_to_vec()
            .map_err(network)?;
        Ok(Response { status, body })
    }
}
