//! Liftosaur history CSV ("Export history to CSV file"): one row per set.
//! Rows are grouped by workout start time into one workout each.
//!
//! Columns: Workout DateTime, Program, Day Name, Exercise, Is Warmup Set?,
//! Required Reps, Completed Reps, Is AMRAP?, Required RPE, Completed RPE,
//! Log RPE?, Required Weight Value, Required Weight Unit, Completed Weight
//! Value, Completed Weight Unit, Ask Weight?, Completed Reps Time, Target
//! Muscles, Synergist Muscles, Notes.
//!
//! Liftosaur logs effort as RPE only (when the program asks for it); it
//! has no per-set RIR, so sets keep their RPE and no RIR.

use std::collections::BTreeMap;

use chrono::{DateTime, NaiveDateTime, Utc};
use harrier_core::RawSet;

use super::workout_name;
use crate::lifting::{Workout, to_kg};
use crate::{ImportError, Result, parse_time};

/// Header columns that identify a Liftosaur CSV.
const REQUIRED: &[&str] = &["Workout DateTime", "Exercise", "Is Warmup Set?"];

pub(super) fn looks_like(bytes: &[u8]) -> bool {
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

pub(super) fn parse(bytes: &[u8]) -> Result<Vec<Workout>> {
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
        let w = workouts.entry(start).or_insert_with(|| Workout::new(start));
        w.name = workout_name(get("Program"), get("Day Name"));
        w.sets.push(RawSet {
            exercise,
            set_idx: w.sets.len() as u32,
            reps: number(get("Completed Reps")).map(|r| r.max(0.0) as u32),
            load_kg: number(get("Completed Weight Value"))
                .map(|v| to_kg(v, get("Completed Weight Unit"))),
            rpe: number(get("Completed RPE")).filter(|r| *r > 0.0),
            rir: None,
            warmup: truthy(get("Is Warmup Set?")),
            duration_s: None,
        });
        if let Some(t) = time(get("Completed Reps Time")) {
            w.last_set_at = w.last_set_at.max(Some(t));
        }
        w.add_note(get("Notes"));
    }
    Ok(workouts.into_values().collect())
}
