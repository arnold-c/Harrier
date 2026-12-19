//! A small Garmin Connect client: enough to sign in, list activities and
//! download their original files.
//!
//! Garmin offers no API to individuals, so this follows what the Connect
//! mobile app does, as worked out by
//! [python-garminconnect](https://github.com/cyberjunky/python-garminconnect)
//! (MIT; see `NOTICE.md`):
//!
//! 1. The user signs in on Garmin's own sign-in page in a web view
//!    ([`sign_in::page_url`]). It ends by loading a URL that carries a CAS
//!    service ticket, which [`sign_in::ticket_in`] picks out. Harrier never
//!    sees the password, and Garmin's page handles two-factor codes.
//! 2. [`exchange_ticket`] trades the ticket for the app's OAuth2 tokens
//!    ([`Tokens`]), which [`tokens`] keeps in a file only the user can read.
//! 3. A [`Client`] calls the Connect API with them, refreshing the access
//!    token as it nears expiry or is refused.
//!
//! None of this is a published interface: Garmin can change it at any
//! time, and the client ids and app headers in [`constants`] then need
//! updating from python-garminconnect's releases.

pub mod activity;
pub mod archive;
mod client;
pub mod constants;
pub mod sign_in;
pub mod tokens;
pub mod transport;

pub use activity::{ActivitySummary, Profile};
pub use client::{Client, exchange_ticket};
pub use sign_in::Ticket;
pub use tokens::Tokens;
pub use transport::{Http, Method, Request, Response, Transport};
pub use url::Url;

/// Errors talking to Garmin Connect.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// Garmin refused the tokens, or there are none: sign in again.
    #[error("not signed in to Garmin Connect; sign in again")]
    SignedOut,
    #[error("Garmin Connect is limiting requests; try again later")]
    RateLimited,
    #[error("Garmin Connect answered HTTP {status} to {what}")]
    Status { status: u16, what: String },
    #[error("could not reach Garmin Connect: {0}")]
    Network(String),
    #[error("unexpected answer from Garmin Connect to {what}: {detail}")]
    Unexpected { what: String, detail: String },
    #[error("{0}: {1}")]
    Io(String, std::io::Error),
}

impl Error {
    /// Whether retrying later, without signing in again, cannot help any
    /// other request either: the whole sync should stop.
    pub fn stops_sync(&self) -> bool {
        matches!(
            self,
            Error::SignedOut | Error::RateLimited | Error::Network(_)
        )
    }
}

pub type Result<T> = std::result::Result<T, Error>;
