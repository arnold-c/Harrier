use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{PoolSwim, Sport};

/// The file format an activity was read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum SourceFormat {
    Fit,
    Gpx,
    Tcx,
    Liftosaur,
    OpenGym,
    GoldenCheetah,
    Manual,
}

crate::string_enum!(SourceFormat, "source format", {
    Fit => "fit",
    Gpx => "gpx",
    Tcx => "tcx",
    Liftosaur => "liftosaur",
    OpenGym => "opengym",
    GoldenCheetah => "goldencheetah",
    Manual => "manual",
});

impl SourceFormat {
    /// File extension used in the originals store.
    pub fn extension(self) -> &'static str {
        match self {
            SourceFormat::GoldenCheetah => "json",
            SourceFormat::Liftosaur | SourceFormat::OpenGym => "csv",
            other => other.as_str(),
        }
    }
}

/// One sample as read from a file, before resampling. `t` is seconds after
/// [`RawActivity::start_utc`]; every channel is optional.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RawSample {
    pub t: f64,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub alt: Option<f64>,
    pub distance: Option<f64>,
    pub hr: Option<f64>,
    pub speed: Option<f64>,
    pub power: Option<f64>,
    pub cadence: Option<f64>,
    pub temp: Option<f64>,
}

/// A numeric field with no channel, as read: `(t, value)` points, with `t`
/// as in [`RawSample::t`]. `key` is the file's name for it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RawField {
    pub key: String,
    pub unit: String,
    pub points: Vec<(f64, f64)>,
}

/// A lap boundary in seconds after the activity start.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawLap {
    pub start_s: f64,
    pub end_s: f64,
    pub trigger: Option<String>,
}

/// One strength set, from a watch file or a lifting app.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RawSet {
    pub exercise: String,
    pub set_idx: u32,
    pub reps: Option<u32>,
    pub load_kg: Option<f64>,
    pub rpe: Option<f64>,
    pub rir: Option<f64>,
    pub warmup: bool,
    pub duration_s: Option<f64>,
}

/// Totals a file reports for itself, used when there are no samples to
/// derive them from.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RawTotals {
    pub elapsed_s: Option<f64>,
    pub moving_s: Option<f64>,
    pub distance_m: Option<f64>,
    pub ascent_m: Option<f64>,
}

/// Every importer produces this, so normalising, deduplication and storage
/// are written once.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawActivity {
    pub format: SourceFormat,
    pub start_utc: DateTime<Utc>,
    /// Local time minus UTC in seconds, when the file says.
    pub tz_offset_s: Option<i32>,
    pub sport: Sport,
    pub sub_sport: Option<String>,
    pub name: Option<String>,
    pub device: Option<String>,
    pub notes: Option<String>,
    pub rpe: Option<f64>,
    /// Per-activity body weight in kg, when the file records one.
    pub weight_kg: Option<f64>,
    /// Target training zone (1 to 7), when the file records a validated one.
    pub workout_zone: Option<u8>,
    /// The session plan in one line, when the file says (GoldenCheetah).
    pub workout_code: Option<String>,
    /// Free-form keywords / tags attached to the activity.
    pub keywords: Vec<String>,
    /// Marked as a test activity (e.g. contains GoldenCheetah `PTEST` intervals).
    pub is_test: bool,
    /// Maximal test intervals `(start_s, end_s)` in seconds after start.
    pub test_intervals: Vec<(f64, f64)>,
    pub samples: Vec<RawSample>,
    /// Fields read alongside the samples that have no channel.
    pub fields: Vec<RawField>,
    pub laps: Vec<RawLap>,
    pub sets: Vec<RawSet>,
    pub totals: RawTotals,
    /// Its place in a file that records one session in several parts, such
    /// as a triathlon's legs and transitions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part: Option<RawPart>,
    /// A pool swim's lengths, from which its speed and distance come.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pool: Option<PoolSwim>,
}

/// One part of a multisport recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawPart {
    /// Position in the file, from 0.
    pub index: u32,
    /// A transition between two legs rather than a leg.
    pub transition: bool,
}

impl RawActivity {
    pub fn new(format: SourceFormat, start_utc: DateTime<Utc>, sport: Sport) -> Self {
        Self {
            format,
            start_utc,
            tz_offset_s: None,
            sport,
            sub_sport: None,
            name: None,
            device: None,
            notes: None,
            rpe: None,
            weight_kg: None,
            workout_zone: None,
            workout_code: None,
            keywords: Vec::new(),
            is_test: false,
            test_intervals: Vec::new(),
            samples: Vec::new(),
            fields: Vec::new(),
            laps: Vec::new(),
            sets: Vec::new(),
            totals: RawTotals::default(),
            part: None,
            pool: None,
        }
    }
}
