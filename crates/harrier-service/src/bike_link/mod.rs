//! The bike maintenance link: Harrier keeps its bikes and its activities'
//! bikes in step with a bike maintenance server (`arnold-c/bikemaintenance`),
//! in either or both directions as each app's settings say, with
//! disagreements listed for review rather than overwritten
//! (docs/adr/0002-bike-maintenance-link.md here; the protocol is bike
//! maintenance's ADR 0002).
//!
//! Harrier is the client: it polls once a minute while the link is on, and
//! straight after a change of its own ([`Syncer::nudge`]), so the desktop
//! app needs no server of its own.

mod protocol;
mod records;
mod transport;

use std::sync::Arc;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;

use chrono::{DateTime, Duration, Utc};
use harrier_core::{ActivityId, EquipmentId};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use specta::Type;

pub use protocol::{Direction, LinkSettings};
pub use records::{BikeConflict, Keep, LinkCounts, ReviewKind};
pub use transport::{HttpLink, LinkTransport, Method};

use crate::{Library, Result, ServiceError};

/// The setting the options are kept under.
pub const SETTING: &str = "bike_link";
/// The setting the link's own record is kept under.
const STATE: &str = "bike_link_state";
/// The environment variable that holds the link token in place of the
/// kept one, such as a password manager's `run` command fills in.
pub const TOKEN_ENV: &str = "HARRIER_BIKEMAINTENANCE_TOKEN";
/// How often the link checks bike maintenance for changes.
pub const POLL_SECONDS: u64 = 60;
/// The longest batching interval: a week.
const MAX_BATCH_MINUTES: u32 = 7 * 24 * 60;

/// The link's options, as Settings → Bike maintenance edits them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct BikeLinkOptions {
    pub enabled: bool,
    /// The bike maintenance server's address, such as
    /// `https://mini.example.ts.net`.
    pub url: String,
    /// The link token from bike maintenance's overview. Blank when saving
    /// keeps the token already kept; it is never shown again.
    pub token: String,
    /// Harrier's side: whether it sends and receives, and its batching.
    pub settings: LinkSettings,
}

impl Default for BikeLinkOptions {
    fn default() -> Self {
        Self {
            enabled: false,
            url: String::new(),
            token: String::new(),
            settings: LinkSettings::default(),
        }
    }
}

/// The link's own record.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct LinkState {
    /// Bike maintenance's settings as it last reported them.
    peer: Option<LinkSettings>,
    last_sync: Option<DateTime<Utc>>,
    last_error: Option<String>,
    /// When changes were last pushed, for batching.
    last_push: Option<DateTime<Utc>>,
}

/// The link as Settings → Bike maintenance shows it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct BikeLinkStatus {
    /// The options, without the token.
    pub options: BikeLinkOptions,
    pub token_set: bool,
    /// The environment variable the token comes from, when it does.
    pub token_env: Option<String>,
    /// Bike maintenance's side as it last reported it.
    pub peer: Option<LinkSettings>,
    /// Harrier → bike maintenance, then bike maintenance → Harrier.
    pub directions: Vec<Direction>,
    pub last_sync: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub counts: LinkCounts,
    /// Where bike maintenance's reviews open an activity here: the address
    /// harrier-server serves the library at; none for the desktop app.
    pub harrier_url: Option<String>,
}

/// What one sync moved.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct BikeLinkReport {
    pub pushed: usize,
    pub pulled: usize,
    pub conflicts: usize,
}

fn token_from_env() -> Option<String> {
    std::env::var(TOKEN_ENV)
        .ok()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
}

fn conflicts_in(results: &protocol::Results) -> usize {
    results
        .assignments
        .iter()
        .filter(|r| matches!(r.outcome, protocol::Outcome::Conflict { .. }))
        .count()
}

/// Sends one request and reads its JSON answer (none for an empty body).
fn call<T: DeserializeOwned>(
    transport: &dyn LinkTransport,
    method: Method,
    url: &str,
    token: &str,
    body: Option<&impl Serialize>,
) -> Result<T> {
    let body = body
        .map(serde_json::to_vec)
        .transpose()
        .map_err(|e| ServiceError::Invalid(e.to_string()))?;
    let (status, answer) = transport
        .call(method, url, token, body)
        .map_err(ServiceError::Invalid)?;
    let message = || {
        serde_json::from_slice::<serde_json::Value>(&answer)
            .ok()
            .and_then(|v| v["error"].as_str().map(str::to_string))
            .unwrap_or_else(|| String::from_utf8_lossy(&answer).trim().to_string())
    };
    match status {
        200..=299 => {}
        401 => {
            return Err(ServiceError::Invalid(
                "bike maintenance refused the link token; copy it again from its overview".into(),
            ));
        }
        404 => {
            return Err(ServiceError::Invalid(format!(
                "{url} is not a bike maintenance server with the Harrier link"
            )));
        }
        _ => {
            return Err(ServiceError::Invalid(format!(
                "bike maintenance answered HTTP {status}: {}",
                message()
            )));
        }
    }
    let answer = if answer.is_empty() {
        b"null".to_vec()
    } else {
        answer
    };
    serde_json::from_slice(&answer)
        .map_err(|e| ServiceError::Invalid(format!("unexpected answer from bike maintenance: {e}")))
}

impl Library {
    pub fn bike_link_options(&self) -> Result<BikeLinkOptions> {
        Ok(self
            .athlete_setting(SETTING)?
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default())
    }

    /// Saves the options; a blank token keeps the one already kept.
    pub fn set_bike_link_options(&self, options: &BikeLinkOptions) -> Result<()> {
        let url = options.url.trim().trim_end_matches('/').to_string();
        if !url.is_empty() && !(url.starts_with("http://") || url.starts_with("https://")) {
            return Err(ServiceError::Invalid(
                "enter bike maintenance's address with http:// or https://".into(),
            ));
        }
        if options.settings.batch_minutes > MAX_BATCH_MINUTES {
            return Err(ServiceError::Invalid("batch at most once a week".into()));
        }
        let kept = self.bike_link_options()?;
        let token = match options.token.trim() {
            "" => kept.token,
            token => token.to_string(),
        };
        let saved = BikeLinkOptions {
            url,
            token,
            ..options.clone()
        };
        let value =
            serde_json::to_value(&saved).map_err(|e| ServiceError::Invalid(e.to_string()))?;
        self.set_athlete_setting(SETTING, &value)
    }

    fn link_state(&self) -> Result<LinkState> {
        Ok(self
            .athlete_setting(STATE)?
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default())
    }

    fn set_link_state(&self, state: &LinkState) -> Result<()> {
        let value =
            serde_json::to_value(state).map_err(|e| ServiceError::Invalid(e.to_string()))?;
        self.set_athlete_setting(STATE, &value)
    }

    pub fn bike_link_status(&self) -> Result<BikeLinkStatus> {
        let options = self.bike_link_options()?;
        let state = self.link_state()?;
        let from_env = token_from_env().is_some();
        Ok(BikeLinkStatus {
            token_set: from_env || !options.token.is_empty(),
            token_env: from_env.then(|| TOKEN_ENV.to_string()),
            directions: protocol::directions(&options.settings, state.peer.as_ref()).to_vec(),
            peer: state.peer,
            options: BikeLinkOptions {
                token: String::new(),
                ..options
            },
            last_sync: state.last_sync,
            last_error: state.last_error,
            counts: records::counts(&self.conn(), self.athlete())?,
            harrier_url: self.served_at().map(str::to_string),
        })
    }

    /// Whether a change here should be sent at once: the link is on and
    /// Harrier sends without batching.
    pub fn bike_link_sends_at_once(&self) -> bool {
        self.bike_link_options()
            .is_ok_and(|o| o.enabled && o.settings.send && o.settings.batch_minutes == 0)
    }

    /// One sync: says hello (reporting Harrier's settings), pushes Harrier's
    /// changes when both sides allow it and a batch is due, then pulls bike
    /// maintenance's and answers what became of them.
    pub fn sync_bike_link(&self, transport: &dyn LinkTransport) -> Result<BikeLinkReport> {
        let options = self.bike_link_options()?;
        let token = token_from_env().unwrap_or_else(|| options.token.clone());
        if !options.enabled || options.url.is_empty() || token.is_empty() {
            return Err(ServiceError::Invalid(
                "set bike maintenance's address and link token, and turn the link on".into(),
            ));
        }
        let base = options.url.trim_end_matches('/').to_string();
        let now = Utc::now();
        let mut state = self.link_state()?;
        let result = self.sync_with(transport, &options, &base, &token, &mut state, now);
        match &result {
            Ok(_) => {
                state.last_sync = Some(now);
                state.last_error = None;
            }
            Err(e) => state.last_error = Some(e.to_string()),
        }
        self.set_link_state(&state)?;
        result
    }

    fn sync_with(
        &self,
        transport: &dyn LinkTransport,
        options: &BikeLinkOptions,
        base: &str,
        token: &str,
        state: &mut LinkState,
        now: DateTime<Utc>,
    ) -> Result<BikeLinkReport> {
        let ours = options.settings;
        let hello = protocol::Hello {
            app: protocol::APP.into(),
            settings: ours,
            activity_url: self.served_at().map(|u| format!("{u}/?activity={{id}}")),
        };
        let reply: protocol::HelloReply = call(
            transport,
            Method::Post,
            &format!("{base}/api/link/hello"),
            token,
            Some(&hello),
        )?;
        state.peer = Some(reply.settings);
        let mut report = BikeLinkReport::default();

        let batch = Duration::minutes(i64::from(ours.batch_minutes));
        let batch_due =
            ours.batch_minutes == 0 || state.last_push.is_none_or(|at| now - at >= batch);
        if ours.send && reply.settings.receive && batch_due {
            let changes = records::changes(&self.conn(), self.athlete(), now)?;
            if !changes.is_empty() {
                let results: protocol::Results = call(
                    transport,
                    Method::Post,
                    &format!("{base}/api/link/push"),
                    token,
                    Some(&changes),
                )?;
                records::acknowledge(&self.conn(), self.athlete(), &results, now)?;
                report.pushed = changes.bikes.len() + changes.assignments.len();
                report.conflicts += conflicts_in(&results);
                if ours.batch_minutes > 0 {
                    state.last_push = Some(now);
                }
            }
        }
        if ours.receive && reply.settings.send {
            let pull: protocol::Pull = call(
                transport,
                Method::Get,
                &format!("{base}/api/link/pull"),
                token,
                None::<&()>,
            )?;
            if !pull.changes.is_empty() {
                let results = records::receive(
                    &self.conn(),
                    self.athlete(),
                    &pull.changes,
                    ours.asks_first(),
                    now,
                )?;
                call::<()>(
                    transport,
                    Method::Post,
                    &format!("{base}/api/link/ack"),
                    token,
                    Some(&results),
                )?;
                report.pulled = pull.changes.bikes.len() + pull.changes.assignments.len();
                report.conflicts += conflicts_in(&results);
            }
        }
        Ok(report)
    }

    /// Activities whose bike differs from bike maintenance's, newest first.
    pub fn bike_conflicts(&self) -> Result<Vec<BikeConflict>> {
        records::conflicts(&self.conn(), self.athlete())
    }

    /// Settles a conflict with one app's bike, or accepts (keeping bike
    /// maintenance's) or declines a proposal.
    pub fn resolve_bike_conflict(&self, activity: ActivityId, keep: Keep) -> Result<()> {
        records::resolve(&self.conn(), activity, keep, Utc::now())
    }

    /// Accepts (keeping bike maintenance's bikes) or declines every
    /// proposal; returns how many.
    pub fn resolve_bike_proposals(&self, keep: Keep) -> Result<usize> {
        records::resolve_proposals(&self.conn(), self.athlete(), keep, Utc::now())
    }

    /// Keeps a bike from bike maintenance.
    pub fn accept_equipment(&self, id: EquipmentId) -> Result<()> {
        records::accept(&self.conn(), self.athlete(), id)
    }

    /// Takes a bike from bike maintenance as one of the rider's own.
    pub fn merge_equipment(&self, id: EquipmentId, into: EquipmentId) -> Result<()> {
        records::merge(&self.conn(), self.athlete(), id, into)
    }

    /// Deletes a bike from bike maintenance, not to be created again.
    pub fn dismiss_equipment(&self, id: EquipmentId) -> Result<()> {
        records::dismiss(&self.conn(), self.athlete(), id)
    }
}

/// Syncs the link on a thread of its own: every [`POLL_SECONDS`] while it
/// is on, and soon after [`Syncer::nudge`]. Stops when dropped, after a
/// sync under way.
pub struct Syncer {
    nudge: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Syncer {
    pub fn start(lib: Arc<Library>, transport: Box<dyn LinkTransport>) -> Self {
        Self::start_every(lib, transport, std::time::Duration::from_secs(POLL_SECONDS))
    }

    pub fn start_every(
        lib: Arc<Library>,
        transport: Box<dyn LinkTransport>,
        every: std::time::Duration,
    ) -> Self {
        let (nudge, nudged) = channel::<()>();
        let thread = std::thread::Builder::new()
            .name("harrier-bike-link".into())
            .spawn(move || {
                loop {
                    match nudged.recv_timeout(every) {
                        Ok(()) | Err(RecvTimeoutError::Timeout) => {
                            // Several changes in a row make one sync.
                            while nudged.try_recv().is_ok() {}
                            if lib.bike_link_options().is_ok_and(|o| o.enabled) {
                                let _ = lib.sync_bike_link(transport.as_ref());
                            }
                        }
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
            })
            .expect("spawn bike link thread");
        Self {
            nudge: Some(nudge),
            thread: Some(thread),
        }
    }

    /// Syncs soon, such as after the rider changed a bike.
    pub fn nudge(&self) {
        if let Some(nudge) = &self.nudge {
            let _ = nudge.send(());
        }
    }
}

impl Drop for Syncer {
    fn drop(&mut self) {
        self.nudge.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests;
