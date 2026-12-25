//! Readers that turn activity files into [`RawActivity`] values, and the
//! normaliser that turns those into 1 Hz streams and a summary row. The
//! gym apps' modules also write lifting programmes in the apps' own plan
//! formats ([`ExportFile`]).

pub mod body_csv;
pub mod detect;
pub mod fit;
pub mod gc_athlete;
pub mod goldencheetah;
pub mod gpx;
mod lifting;
pub mod liftosaur;
pub mod normalise;
pub mod opengym;
mod pool;
pub mod tcx;
mod tz;
mod xml;

use harrier_core::RawActivity;

pub use detect::{Format, detect, unwrap_gzip};
pub use normalise::{NormaliseOptions, Normalised, normalise, normalise_with, recording};

/// A file written for another app, and what it could not carry over.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportFile {
    pub json: serde_json::Value,
    pub notes: Vec<String>,
}

/// Errors from reading a file.
#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    #[error("unrecognised file format")]
    UnknownFormat,
    #[error("FIT: {0}")]
    Fit(String),
    #[error("XML: {0}")]
    Xml(String),
    #[error("CSV: {0}")]
    Csv(String),
    #[error("JSON: {0}")]
    Json(String),
    #[error("{0}")]
    Invalid(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, ImportError>;

/// Version of what the readers capture. Bump it when a reader starts
/// keeping streams or set ratings it used to drop, so stored activities
/// are re-read from their original files and gain them.
///
/// 1: FIT record fields with no channel, and Stryd's power.
/// 2: openGym sets taken to failure with no rating are RIR 0.
/// 3: pool lengths keep their own times when a watch writes them in
///    batches ([`POOL_LENGTH_TIMES`]).
/// 4: pool swims keep their lengths, for editing.
/// 5: GoldenCheetah's extra series and per-second `XDATA` as fields, and
///    a run's cadence from `RCAD`.
/// 6: GoldenCheetah pool swims keep their lengths (`SWIM` XDATA).
/// 7: TCX track point extensions with no channel, as fields.
pub const READER_VERSION: u32 = 7;

/// The reader version from which pool swims' lengths keep their own
/// times. Pool swims read before it are read again replacing their
/// streams, since their speed and distance were wrong, not missing.
pub const POOL_LENGTH_TIMES: u32 = 3;

/// Detects the format of `bytes` (after unwrapping gzip) and parses every
/// activity in it. Returns the format and the activities.
pub fn parse(bytes: &[u8]) -> Result<(Format, Vec<RawActivity>)> {
    let bytes = unwrap_gzip(bytes)?;
    let format = detect(&bytes).ok_or(ImportError::UnknownFormat)?;
    let activities = match format {
        Format::Fit => fit::parse(&bytes)?,
        Format::Gpx => vec![gpx::parse(&bytes)?],
        Format::Tcx => tcx::parse(&bytes)?,
        Format::Liftosaur => liftosaur::parse_csv(&bytes)?,
        Format::LiftosaurJson => liftosaur::parse_json(&bytes)?,
        Format::OpenGym => opengym::parse_csv(&bytes)?,
        Format::OpenGymBackup => opengym::parse_backup(&bytes)?,
        Format::GoldenCheetah => vec![goldencheetah::parse(&bytes)?],
    };
    Ok((
        format,
        activities.into_iter().map(tz::fill_offset).collect(),
    ))
}

/// Parses an ISO 8601 time; a time without a zone is taken as UTC.
pub(crate) fn parse_time(s: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    let s = s.trim();
    chrono::DateTime::parse_from_rfc3339(s)
        .map(|t| t.to_utc())
        .or_else(|_| {
            chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S%.f").map(|t| t.and_utc())
        })
        .ok()
}
