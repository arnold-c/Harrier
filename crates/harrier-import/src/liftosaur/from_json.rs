//! Liftosaur's "Export data to JSON file": the app's whole storage, of which
//! the workout history is read. Types follow `IStorage`, `IHistoryRecord`,
//! `IHistoryEntry` and `ISet` in `src/types.ts` of
//! github.com/astashov/liftosaur.
//!
//! Layout: `{"history": [{"date": "2025-03-01T17:00:00.000Z", "startTime":
//! ms, "endTime": ms, "programName", "dayName", "notes", "entries":
//! [{"exercise": {"id": "squat", "equipment": "barbell"}, "notes",
//! "warmupSets": [set], "sets": [set]}]}], "settings": {"exercises": {id:
//! {"name"}}}, "programs": [...], "version": "..."}`, where a set is
//! `{"completedReps", "completedWeight": {"value", "unit"}, "weight",
//! "completedRpe", "completedSetTimer", "isCompleted", "timestamp"}`.
//! There is no per-set RIR (programs can keep one as their own state
//! variable, which is not per set), so sets keep their RPE and no RIR.

use std::collections::HashMap;

use chrono::{DateTime, TimeDelta, Utc};
use harrier_core::RawSet;
use serde::Deserialize;

use super::exercises::full_name;
use super::workout_name;
use crate::lifting::{Workout, to_kg};
use crate::{ImportError, Result, parse_time};

#[derive(Deserialize)]
struct Storage {
    history: Vec<Record>,
    #[serde(default)]
    settings: Settings,
}

#[derive(Deserialize, Default)]
struct Settings {
    #[serde(default)]
    exercises: Customs,
}

#[derive(Deserialize)]
struct CustomExercise {
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    #[serde(default)]
    vtype: String,
    date: Option<String>,
    start_time: Option<f64>,
    end_time: Option<f64>,
    #[serde(default)]
    program_name: String,
    #[serde(default)]
    day_name: String,
    notes: Option<String>,
    #[serde(default)]
    entries: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    exercise: ExerciseType,
    notes: Option<String>,
    #[serde(default)]
    warmup_sets: Vec<Set>,
    #[serde(default)]
    sets: Vec<Set>,
}

#[derive(Deserialize)]
struct ExerciseType {
    id: String,
    equipment: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Set {
    completed_reps: Option<f64>,
    completed_weight: Option<Weight>,
    weight: Option<Weight>,
    completed_rpe: Option<f64>,
    completed_set_timer: Option<f64>,
    is_completed: Option<bool>,
    timestamp: Option<f64>,
}

#[derive(Deserialize)]
struct Weight {
    value: f64,
    unit: String,
}

impl Set {
    /// Whether the set was done, not only planned. Older exports have no
    /// `isCompleted` and leave a skipped set's completed reps empty.
    fn done(&self) -> bool {
        self.is_completed
            .unwrap_or(self.completed_reps.is_some() || self.completed_set_timer.is_some())
    }

    fn raw(&self, exercise: &str, set_idx: u32, warmup: bool) -> RawSet {
        let positive = |v: Option<f64>| v.filter(|v| v.is_finite() && *v > 0.0);
        RawSet {
            exercise: exercise.to_string(),
            set_idx,
            reps: self
                .completed_reps
                .filter(|r| r.is_finite())
                .map(|r| r.max(0.0) as u32),
            load_kg: self
                .completed_weight
                .as_ref()
                .or(self.weight.as_ref())
                .filter(|w| w.value.is_finite())
                .map(|w| to_kg(w.value, &w.unit)),
            rpe: positive(self.completed_rpe),
            rir: None,
            warmup,
            duration_s: positive(self.completed_set_timer),
        }
    }
}

/// True for JSON that has Liftosaur's storage keys.
pub(super) fn looks_like(bytes: &[u8]) -> bool {
    let has = |key: &[u8]| bytes.windows(key.len()).any(|w| w == key);
    let head = bytes
        .iter()
        .find(|b| !b.is_ascii_whitespace() && ![0xEF, 0xBB, 0xBF].contains(*b));
    head == Some(&b'{') && has(b"\"history\"") && has(b"\"settings\"")
}

fn from_ms(ms: f64) -> Option<DateTime<Utc>> {
    DateTime::from_timestamp_millis(ms as i64).filter(|_| ms.is_finite())
}

pub(super) fn parse(bytes: &[u8]) -> Result<Vec<Workout>> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let storage: Storage =
        serde_json::from_slice(bytes).map_err(|e| ImportError::Json(e.to_string()))?;
    Ok(storage
        .history
        .iter()
        .filter(|r| r.vtype != "progress")
        .filter_map(|r| workout(r, &storage.settings.exercises))
        .collect())
}

/// The user's custom exercises by id.
type Customs = HashMap<String, Option<CustomExercise>>;

fn workout(r: &Record, customs: &Customs) -> Option<Workout> {
    let started = r.start_time.and_then(from_ms);
    // `date` is the workout's time as shown, which the user can change;
    // `startTime` and the set times stay when it was logged.
    let start = r.date.as_deref().and_then(parse_time).or(started)?;
    let shift = |ms: f64| {
        let t = from_ms(ms)?;
        Some(start + (t - started.unwrap_or(start)))
    };
    let mut w = Workout::new(start);
    w.name = workout_name(&r.program_name, &r.day_name);
    w.end = r.end_time.and_then(shift);
    w.add_note(r.notes.as_deref().unwrap_or_default());
    for e in &r.entries {
        let name = full_name(
            &e.exercise.id,
            e.exercise.equipment.as_deref(),
            customs
                .get(&e.exercise.id)
                .and_then(Option::as_ref)
                .map(|c| c.name.as_str()),
        );
        let sets = e.warmup_sets.iter().map(|s| (s, true));
        for (s, warmup) in sets.chain(e.sets.iter().map(|s| (s, false))) {
            if !s.done() {
                continue;
            }
            w.sets.push(s.raw(&name, w.sets.len() as u32, warmup));
            let at = s.timestamp.and_then(shift);
            if at.is_some_and(|t| t - start < TimeDelta::days(1)) {
                w.last_set_at = w.last_set_at.max(at);
            }
        }
        if let Some(note) = e.notes.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
            w.add_note(&format!("{name}: {note}"));
        }
    }
    (!w.sets.is_empty()).then_some(w)
}
