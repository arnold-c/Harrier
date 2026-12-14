//! Liftosaur exports. Each workout becomes one strength activity.

mod from_csv;

use chrono::{DateTime, Utc};
use harrier_core::units::KG_PER_LB;
use harrier_core::{RawActivity, RawSet, SourceFormat, Sport};

use crate::{ImportError, Result};

/// Seconds assumed per set when the file has no set times.
pub const SECONDS_PER_SET: f64 = 150.0;

pub fn looks_like(bytes: &[u8]) -> bool {
    from_csv::looks_like(bytes)
}

pub fn parse(bytes: &[u8]) -> Result<Vec<RawActivity>> {
    let workouts = from_csv::parse(bytes)?;
    if workouts.is_empty() {
        return Err(ImportError::Invalid(
            "no workouts in the Liftosaur file".into(),
        ));
    }
    Ok(workouts.into_iter().map(Workout::into_activity).collect())
}

/// `value` in `unit` (Liftosaur's "kg" or "lb") as kilograms.
fn to_kg(value: f64, unit: &str) -> f64 {
    if unit.trim().eq_ignore_ascii_case("lb") {
        value * KG_PER_LB
    } else {
        value
    }
}

/// One workout as an export gives it, before it becomes an activity.
struct Workout {
    start: DateTime<Utc>,
    program: String,
    day: String,
    sets: Vec<RawSet>,
    /// When the workout was finished, when the export says.
    end: Option<DateTime<Utc>>,
    last_set_at: Option<DateTime<Utc>>,
    notes: Vec<String>,
}

impl Workout {
    fn new(start: DateTime<Utc>) -> Self {
        Self {
            start,
            program: String::new(),
            day: String::new(),
            sets: Vec::new(),
            end: None,
            last_set_at: None,
            notes: Vec::new(),
        }
    }

    /// Keeps a non-empty note once.
    fn add_note(&mut self, note: &str) {
        let note = note.trim();
        if !note.is_empty() && !self.notes.iter().any(|n| n == note) {
            self.notes.push(note.to_string());
        }
    }

    fn name(&self) -> Option<String> {
        match (self.program.is_empty(), self.day.is_empty()) {
            (false, false) => Some(format!("{} · {}", self.program, self.day)),
            (true, false) => Some(self.day.clone()),
            (false, true) => Some(self.program.clone()),
            (true, true) => None,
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

    fn into_activity(self) -> RawActivity {
        let mut raw = RawActivity::new(SourceFormat::Liftosaur, self.start, Sport::Strength);
        raw.name = self.name();
        raw.device = Some("Liftosaur".into());
        raw.notes = (!self.notes.is_empty()).then(|| self.notes.join("\n\n"));
        raw.totals.elapsed_s = Some(self.elapsed_s());
        raw.sets = self.sets;
        raw
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CSV: &str = "Workout DateTime,Program,Day Name,Exercise,Is Warmup Set?,Required Reps,Completed Reps,Is AMRAP?,Required RPE,Completed RPE,Log RPE?,Required Weight Value,Required Weight Unit,Completed Weight Value,Completed Weight Unit,Ask Weight?,Completed Reps Time,Target Muscles,Synergist Muscles,Notes
2025-03-01T17:00:00.000Z,5/3/1,Day 1,Squat,1,5,5,0,,,0,60,kg,60,kg,0,2025-03-01T17:05:00.000Z,\"Quadriceps, Glutes\",,
2025-03-01T17:00:00.000Z,5/3/1,Day 1,Squat,0,5,5,0,8,8,1,100,kg,100,kg,0,2025-03-01T17:10:00.000Z,,,Felt strong
2025-03-01T17:00:00.000Z,5/3/1,Day 1,Bench Press,0,5,4,0,,,0,225,lb,225,lb,0,2025-03-01T17:40:00.000Z,,,
2025-03-03T17:00:00.000Z,5/3/1,Day 2,Deadlift,0,5,5,0,,,0,140,kg,140,kg,0,,,,
";

    #[test]
    fn groups_sets_into_workouts() {
        assert!(looks_like(CSV.as_bytes()));
        let w = parse(CSV.as_bytes()).unwrap();
        assert_eq!(w.len(), 2);
        let a = &w[0];
        assert_eq!(a.sport, Sport::Strength);
        assert_eq!(a.name.as_deref(), Some("5/3/1 · Day 1"));
        assert_eq!(a.notes.as_deref(), Some("Felt strong"));
        assert_eq!(a.totals.elapsed_s, Some(41.0 * 60.0));
        assert_eq!(a.sets.len(), 3);
        assert!(a.sets[0].warmup);
        assert_eq!(
            (a.sets[1].reps, a.sets[1].load_kg, a.sets[1].rpe),
            (Some(5), Some(100.0), Some(8.0))
        );
        assert!(
            (a.sets[2].load_kg.unwrap() - 102.058).abs() < 0.01,
            "lb converted"
        );
        assert_eq!(
            w[1].totals.elapsed_s,
            Some(SECONDS_PER_SET),
            "no set times: estimated"
        );
    }

    #[test]
    fn rejects_other_csv() {
        assert!(!looks_like(b"date,weight\n2025-01-01,80\n"));
        assert!(parse(b"date,weight\n2025-01-01,80\n").is_err());
    }
}
