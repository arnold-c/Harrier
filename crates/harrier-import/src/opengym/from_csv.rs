//! openGym's workout CSV ("Settings → Data → Export as CSV"): one row per
//! completed set. Rows are grouped by date, start time and workout name
//! into one workout each. Columns follow `WORKOUT_COLUMNS` in
//! `frontend/src/lib/export-csv.js` of github.com/DuarteSantos8/openGym:
//!
//! date, start_time, end_time, workout, workout_note, exercise, exercise_id,
//! body_part, superset_id, set, set_type, side, weight, unit, reps, rpe, rir,
//! distance_km, seconds, incline, resistance_level, note, set_note, tempo,
//! bands, set_color, rep_hold_sec.
//!
//! Times are the phone's local clock ("2026-10-28 07:12") with no zone.
//! `set_type` is `normal`, `warmup`, `failure` or `drop` (a drop set's
//! drops, each a row of its own); `side` is `L` or `R` for each limb of a
//! unilateral set. Exercise names are in English.
//!
//! A set has RPE or RIR as logged. A `failure` set with neither is RIR 0,
//! as openGym itself reads it (`effort.js rirOf`).

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

use chrono::{NaiveDate, NaiveDateTime};
use harrier_core::RawSet;

use super::{add_notes, effort_rir, end_after, local, noon};
use crate::lifting::{Workout, to_kg};
use crate::{ImportError, Result};

/// Header columns that identify an openGym workout CSV.
const REQUIRED: &[&str] = &[
    "date",
    "exercise",
    "exercise_id",
    "set_type",
    "weight",
    "unit",
];

/// The header's column names, without Excel's byte-order mark.
fn header(bytes: &[u8]) -> Vec<String> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let first = bytes.split(|b| *b == b'\n').next().unwrap_or_default();
    String::from_utf8_lossy(first)
        .split(',')
        .map(|c| c.trim().trim_matches('"').to_string())
        .collect()
}

pub(super) fn looks_like(bytes: &[u8]) -> bool {
    let header = header(bytes);
    REQUIRED.iter().all(|c| header.iter().any(|h| h == c))
}

/// A cell as written, without the apostrophe openGym puts before text a
/// spreadsheet would read as a formula.
fn text(s: &str) -> &str {
    let s = s.trim();
    match s.strip_prefix('\'') {
        Some(rest) if rest.starts_with(['=', '+', '-', '@']) => rest,
        _ => s,
    }
}

fn number(s: &str) -> Option<f64> {
    s.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

fn stamp(s: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(s.trim(), "%Y-%m-%d %H:%M").ok()
}

/// One workout's rows: its date, start time and name.
type Key = (NaiveDate, Option<NaiveDateTime>, String);

pub(super) fn parse(bytes: &[u8]) -> Result<Vec<Workout>> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let csv_err = |e: csv::Error| ImportError::Csv(e.to_string());
    let mut reader = csv::ReaderBuilder::new()
        .flexible(true)
        .trim(csv::Trim::All)
        .from_reader(bytes);
    let headers = reader.headers().map_err(csv_err)?.clone();
    for required in REQUIRED {
        if !headers.iter().any(|h| h == *required) {
            return Err(ImportError::Csv(format!("missing column {required}")));
        }
    }
    let col = |name: &str| headers.iter().position(|h| h == name);
    let idx: BTreeMap<&str, usize> = [
        "date",
        "start_time",
        "end_time",
        "workout",
        "workout_note",
        "exercise",
        "set",
        "set_type",
        "weight",
        "unit",
        "reps",
        "rpe",
        "rir",
        "seconds",
        "note",
        "set_note",
    ]
    .into_iter()
    .filter_map(|n| Some((n, col(n)?)))
    .collect();

    let mut workouts: BTreeMap<Key, Workout> = BTreeMap::new();
    for record in reader.records() {
        let record = record.map_err(csv_err)?;
        let get = |n: &str| text(idx.get(n).and_then(|i| record.get(*i)).unwrap_or_default());
        let Ok(date) = NaiveDate::parse_from_str(get("date"), "%Y-%m-%d") else {
            continue;
        };
        let exercise = get("exercise").to_string();
        if exercise.is_empty() {
            continue;
        }
        let started = stamp(get("start_time"));
        let key = (date, started, get("workout").to_string());
        let w = match workouts.entry(key) {
            Entry::Occupied(e) => e.into_mut(),
            Entry::Vacant(e) => {
                let Some((start, offset)) = local(started.unwrap_or(noon(date))) else {
                    continue;
                };
                let mut w = Workout::new(start);
                w.tz_offset_s = Some(offset);
                w.name = Some(get("workout").to_string()).filter(|n| !n.is_empty());
                w.end = end_after(
                    start,
                    stamp(get("end_time")).and_then(local).map(|(t, _)| t),
                );
                w.add_note(get("workout_note"));
                e.insert(w)
            }
        };
        let rpe = number(get("rpe")).filter(|r| *r > 0.0);
        let failure = get("set_type").eq_ignore_ascii_case("failure");
        w.sets.push(RawSet {
            exercise: exercise.clone(),
            set_idx: w.sets.len() as u32,
            reps: number(get("reps")).map(|r| r.max(0.0) as u32),
            load_kg: number(get("weight"))
                .filter(|v| *v > 0.0)
                .map(|v| to_kg(v, get("unit"))),
            rpe,
            rir: effort_rir(number(get("rir")), rpe, failure),
            warmup: get("set_type").eq_ignore_ascii_case("warmup"),
            duration_s: number(get("seconds")).filter(|s| *s > 0.0),
        });
        add_notes(w, &exercise, get("note"), get("set"), get("set_note"));
    }
    Ok(workouts.into_values().collect())
}
