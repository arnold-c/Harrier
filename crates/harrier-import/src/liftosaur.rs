//! Liftosaur history CSV: one row per set. Rows are grouped by workout start
//! time into one strength activity each.
//!
//! Columns: Workout DateTime, Program, Day Name, Exercise, Is Warmup Set?,
//! Required Reps, Completed Reps, Is AMRAP?, Required RPE, Completed RPE,
//! Log RPE?, Required Weight Value, Required Weight Unit, Completed Weight
//! Value, Completed Weight Unit, Ask Weight?, Completed Reps Time, Target
//! Muscles, Synergist Muscles, Notes.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDateTime, Utc};
use harrier_core::units::KG_PER_LB;
use harrier_core::{RawActivity, RawSet, SourceFormat, Sport};

use crate::{ImportError, Result, parse_time};

/// Header columns that identify a Liftosaur CSV.
pub const REQUIRED: &[&str] = &["Workout DateTime", "Exercise", "Is Warmup Set?"];

/// Seconds assumed per set when the file has no set times.
pub const SECONDS_PER_SET: f64 = 150.0;

pub fn looks_like(bytes: &[u8]) -> bool {
    let first = bytes.split(|b| *b == b'\n').next().unwrap_or_default();
    let header = String::from_utf8_lossy(first);
    REQUIRED.iter().all(|c| header.contains(c))
}

fn time(s: &str) -> Option<DateTime<Utc>> {
    parse_time(s).or_else(|| {
        [
            "%Y-%m-%d %H:%M:%S",
            "%Y-%m-%d %H:%M",
            "%m/%d/%Y %H:%M:%S",
            "%m/%d/%Y %H:%M",
        ]
        .iter()
        .find_map(|f| NaiveDateTime::parse_from_str(s.trim(), f).ok())
        .map(|t| t.and_utc())
    })
}

fn truthy(s: &str) -> bool {
    matches!(s.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes")
}

fn number(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

#[derive(Default)]
struct Workout {
    program: String,
    day: String,
    sets: Vec<RawSet>,
    last_set_at: Option<DateTime<Utc>>,
    notes: Vec<String>,
}

pub fn parse(bytes: &[u8]) -> Result<Vec<RawActivity>> {
    let csv_err = |e: csv::Error| ImportError::Csv(e.to_string());
    let mut reader = csv::ReaderBuilder::new()
        .flexible(true)
        .trim(csv::Trim::All)
        .from_reader(bytes);
    let headers = reader.headers().map_err(csv_err)?.clone();
    let col = |name: &str| headers.iter().position(|h| h == name);
    let idx: BTreeMap<&str, usize> = [
        "Workout DateTime",
        "Program",
        "Day Name",
        "Exercise",
        "Is Warmup Set?",
        "Completed Reps",
        "Completed RPE",
        "Completed Weight Value",
        "Completed Weight Unit",
        "Completed Reps Time",
        "Notes",
    ]
    .into_iter()
    .filter_map(|n| Some((n, col(n)?)))
    .collect();
    for required in REQUIRED {
        if !idx.contains_key(required) {
            return Err(ImportError::Csv(format!("missing column {required}")));
        }
    }

    let mut workouts: BTreeMap<DateTime<Utc>, Workout> = BTreeMap::new();
    for record in reader.records() {
        let record = record.map_err(csv_err)?;
        let get = |n: &str| idx.get(n).and_then(|i| record.get(*i)).unwrap_or_default();
        let Some(start) = time(get("Workout DateTime")) else {
            continue;
        };
        let exercise = get("Exercise").to_string();
        if exercise.is_empty() {
            continue;
        }
        let w = workouts.entry(start).or_default();
        w.program = get("Program").to_string();
        w.day = get("Day Name").to_string();
        let to_kg = if get("Completed Weight Unit").eq_ignore_ascii_case("lb") {
            KG_PER_LB
        } else {
            1.0
        };
        w.sets.push(RawSet {
            exercise,
            set_idx: w.sets.len() as u32,
            reps: number(get("Completed Reps")).map(|r| r.max(0.0) as u32),
            load_kg: number(get("Completed Weight Value")).map(|v| v * to_kg),
            rpe: number(get("Completed RPE")).filter(|r| *r > 0.0),
            rir: None,
            warmup: truthy(get("Is Warmup Set?")),
            duration_s: None,
        });
        if let Some(t) = time(get("Completed Reps Time")) {
            w.last_set_at = w.last_set_at.max(Some(t));
        }
        let note = get("Notes");
        if !note.is_empty() && !w.notes.iter().any(|n| n == note) {
            w.notes.push(note.to_string());
        }
    }
    if workouts.is_empty() {
        return Err(ImportError::Invalid(
            "no workouts in the Liftosaur file".into(),
        ));
    }

    Ok(workouts
        .into_iter()
        .map(|(start, w)| {
            let mut raw = RawActivity::new(SourceFormat::Liftosaur, start, Sport::Strength);
            raw.name = match (w.program.is_empty(), w.day.is_empty()) {
                (false, false) => Some(format!("{} · {}", w.program, w.day)),
                (true, false) => Some(w.day.clone()),
                (false, true) => Some(w.program.clone()),
                (true, true) => None,
            };
            raw.device = Some("Liftosaur".into());
            raw.notes = (!w.notes.is_empty()).then(|| w.notes.join("\n\n"));
            let timed = w
                .last_set_at
                .map(|t| (t - start).num_seconds() as f64 + 60.0)
                .filter(|d| *d > 0.0);
            raw.totals.elapsed_s = Some(timed.unwrap_or(w.sets.len() as f64 * SECONDS_PER_SET));
            raw.sets = w.sets;
            raw
        })
        .collect())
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
