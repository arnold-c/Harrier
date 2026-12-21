//! A small client for Garmin's
//! [Personal API](https://developer.garmin.com/gc-developer-program/personal/personal-api):
//! enough to list a user's activities and download their original files.
//!
//! 1. The user creates a Personal API key on Garmin Connect
//!    ([`constants::KEY_PAGE`]) and gives it to Harrier, which keeps it in
//!    a file only the user can read ([`credentials`]), or keeps it in a
//!    password manager, for Harrier to get with a command or find in
//!    [`constants::KEY_ENV_VAR`]. Keys last from 30 days to a year, as the
//!    user chooses.
//! 2. [`obtain_token`] exchanges the key for an access token, which lasts
//!    a day.
//! 3. A [`Client`] calls the API with it, obtaining a new token (and
//!    only then the key) as the old one nears expiry or is refused.
//!
//! The endpoints are in [`constants`]; Garmin documents them in its
//! [Swagger reference](https://developer.garmin.com/gc-developer-program/personal/swagger-docs/).

pub mod activity;
pub mod archive;
mod client;
pub mod constants;
pub mod credentials;
mod key_command;
pub mod transport;

pub use activity::{ActivitySummary, Profile};
pub use client::{Client, obtain_token};
pub use credentials::KeySource;
pub use transport::{Http, Method, Request, Response, Transport};

/// Errors talking to Garmin Connect.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// There is no key to call the API with.
    #[error("no Garmin Connect Personal API key; create one on Garmin Connect and enter it")]
    NoKey,
    /// Garmin refused the key: it has expired or been deleted.
    #[error(
        "Garmin Connect refused the Personal API key (it may have expired or been deleted); \
         create a new one and enter it"
    )]
    KeyRefused,
    /// The command that prints the key gave none.
    #[error("the command for the Garmin Connect key failed: {0}")]
    KeyCommand(String),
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
    /// Whether retrying later, without a new key, cannot help any other
    /// request either: the whole sync should stop.
    pub fn stops_sync(&self) -> bool {
        matches!(
            self,
            Error::NoKey
                | Error::KeyRefused
                | Error::KeyCommand(_)
                | Error::RateLimited
                | Error::Network(_)
        )
    }
}

pub type Result<T> = std::result::Result<T, Error>;
