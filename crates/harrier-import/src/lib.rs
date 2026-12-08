//! Readers that turn activity files into [`RawActivity`] values, and the
//! normaliser that turns those into 1 Hz streams and a summary row.

pub mod detect;
pub mod fit;
pub mod normalise;

use harrier_core::RawActivity;

pub use detect::{Format, detect, unwrap_gzip};
pub use normalise::{Normalised, normalise};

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

/// Detects the format of `bytes` (after unwrapping gzip) and parses every
/// activity in it. Returns the format and the activities.
pub fn parse(bytes: &[u8]) -> Result<(Format, Vec<RawActivity>)> {
    let bytes = unwrap_gzip(bytes)?;
    let format = detect(&bytes).ok_or(ImportError::UnknownFormat)?;
    let activities = match format {
        Format::Fit => vec![fit::parse(&bytes)?],
    };
    Ok((format, activities))
}
