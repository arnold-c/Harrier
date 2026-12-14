//! Workouts from lifting apps' exports (Liftosaur, openGym), and how each
//! becomes one strength activity.

use chrono::{DateTime, Utc};
use harrier_core::units::KG_PER_LB;
use harrier_core::{RawActivity, RawSet, SourceFormat, Sport};

use crate::{ImportError, Result};

/// Seconds assumed per set when the file has no set times.
pub const SECONDS_PER_SET: f64 = 150.0;

/// `value` in `unit` ("kg" or "lb") as kilograms.
pub(crate) fn to_kg(value: f64, unit: &str) -> f64 {
    if unit.trim().eq_ignore_ascii_case("lb") {
        value * KG_PER_LB
    } else {
        value
    }
}

/// One workout as an export gives it, before it becomes an activity.
pub(crate) struct Workout {
    pub start: DateTime<Utc>,
    /// Local time minus UTC in seconds, when the reader knows it.
    pub tz_offset_s: Option<i32>,
    pub name: Option<String>,
    pub sets: Vec<RawSet>,
    /// When the workout was finished, when the export says.
    pub end: Option<DateTime<Utc>>,
    pub last_set_at: Option<DateTime<Utc>>,
    notes: Vec<String>,
}

impl Workout {
    pub fn new(start: DateTime<Utc>) -> Self {
        Self {
            start,
            tz_offset_s: None,
            name: None,
            sets: Vec::new(),
            end: None,
            last_set_at: None,
            notes: Vec::new(),
        }
    }

    /// Keeps a non-empty note once.
    pub fn add_note(&mut self, note: &str) {
        let note = note.trim();
        if !note.is_empty() && !self.notes.iter().any(|n| n == note) {
            self.notes.push(note.to_string());
        }
    }

    /// Seconds from the start to the end, or to a minute after the last
    /// set, or [`SECONDS_PER_SET`] for each set.
    fn elapsed_s(&self) -> f64 {
        let after = |t: DateTime<Utc>, pad: f64| {
            Some((t - self.start).num_seconds() as f64 + pad).filter(|d| *d > 0.0)
        };
        self.end
            .and_then(|t| after(t, 0.0))
            .or_else(|| self.last_set_at.and_then(|t| after(t, 60.0)))
            .unwrap_or(self.sets.len() as f64 * SECONDS_PER_SET)
    }

    fn into_activity(self, format: SourceFormat, device: &str) -> RawActivity {
        let mut raw = RawActivity::new(format, self.start, Sport::Strength);
        raw.tz_offset_s = self.tz_offset_s;
        raw.device = Some(device.into());
        raw.notes = (!self.notes.is_empty()).then(|| self.notes.join("\n\n"));
        raw.totals.elapsed_s = Some(self.elapsed_s());
        raw.name = self.name;
        raw.sets = self.sets;
        raw
    }
}

/// The activities of `workouts` read by `device`'s reader, or an error when
/// the file held none.
pub(crate) fn activities(
    workouts: Vec<Workout>,
    format: SourceFormat,
    device: &str,
) -> Result<Vec<RawActivity>> {
    if workouts.is_empty() {
        return Err(ImportError::Invalid(format!(
            "no workouts in the {device} file"
        )));
    }
    Ok(workouts
        .into_iter()
        .map(|w| w.into_activity(format, device))
        .collect())
}
