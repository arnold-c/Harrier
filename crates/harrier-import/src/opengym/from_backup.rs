//! openGym's backup ("Export backup (JSON)"): the profile document as the
//! app holds it, `JSON.stringify(state)`. Shape from
//! `frontend/src/types/model.ts` of github.com/DuarteSantos8/openGym:
//!
//! `{"unit": "kg"|"lb", "workouts": [{"d": "2025-07-21", "start": ms,
//! "end": ms, "tz": "Europe/Zurich", "name", "routineIds": [id], "note",
//! "entries": [{"id": "0025", "note", "sets": [row]}]}], "routines": [{"id",
//! "name"}], "customEx": [{"id", "n"}], "exMerged": {id: {"into": id}}}`,
//! where a set row is `{"w", "r", "sec", "min", "m", "done", "phase":
//! "warmup"|"work" (older: "warmup": true), "rpe", "rir", "failure": true,
//! "note", "at": ms, "type": "dropset", "drops": [{"w", "r"}], "sides":
//! {"L": row, "R": row}}`. Weights are in the profile's unit. Only
//! completed sets count, as in the app's history and CSV export. A set
//! taken to failure with neither RPE nor RIR is RIR 0, as the app reads it.
//!
//! An exercise is named as the app's CSV export names it: a custom one by
//! its own name, a catalogue one from [`Catalogue`], after following the
//! profile's exercise merges.

use std::collections::HashMap;

use chrono::{DateTime, Duration, NaiveDate, Offset, TimeZone, Utc};
use chrono_tz::Tz;
use harrier_core::RawSet;
use serde_json::{Map, Value};

use super::catalogue::Catalogue;
use super::{add_notes, effort_rir, end_after, local, noon};
use crate::lifting::{Workout, to_kg};
use crate::{ImportError, Result};

/// True for JSON with the profile document's keys.
pub(super) fn looks_like(bytes: &[u8]) -> bool {
    let has = |key: &[u8]| bytes.windows(key.len()).any(|w| w == key);
    let head = bytes
        .iter()
        .find(|b| !b.is_ascii_whitespace() && ![0xEF, 0xBB, 0xBF].contains(*b));
    head == Some(&b'{') && has(b"\"workouts\"") && has(b"\"customEx\"")
}

pub(super) fn list<'a>(v: Option<&'a Value>) -> impl Iterator<Item = &'a Map<String, Value>> {
    v.and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
}

/// A number, as the app reads one (`Number(x)`): a JSON number or a
/// numeric string.
pub(super) fn num(m: &Map<String, Value>, key: &str) -> Option<f64> {
    match m.get(key)? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
    .filter(|v: &f64| v.is_finite())
}

pub(super) fn text<'a>(m: &'a Map<String, Value>, key: &str) -> &'a str {
    m.get(key).and_then(Value::as_str).map_or("", str::trim)
}

fn positive(v: Option<f64>) -> Option<f64> {
    v.filter(|v| *v > 0.0)
}

/// The profile's names for exercises and routines.
pub(super) struct Names<'a> {
    catalogue: &'a Catalogue,
    custom: HashMap<&'a str, &'a str>,
    merged: HashMap<&'a str, &'a str>,
    routines: HashMap<&'a str, &'a str>,
}

impl<'a> Names<'a> {
    pub(super) fn new(state: &'a Map<String, Value>, catalogue: &'a Catalogue) -> Self {
        let by_id = |key: &str, name: &str| {
            list(state.get(key))
                .filter_map(|m| Some((m.get("id")?.as_str()?, text(m, name))))
                .collect()
        };
        let merged = state
            .get("exMerged")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter_map(|(from, v)| {
                let into = v.get("into").unwrap_or(v).as_str()?;
                Some((from.as_str(), into))
            })
            .collect();
        Self {
            catalogue,
            custom: by_id("customEx", "n"),
            merged,
            routines: by_id("routines", "name"),
        }
    }

    /// Where `id` went through the profile's merges (`mergedInto`).
    fn merged_into(&self, id: &'a str) -> &'a str {
        let mut cur = id;
        for _ in 0..16 {
            match self.merged.get(cur) {
                Some(into) if !into.is_empty() && *into != id => cur = into,
                _ => break,
            }
        }
        cur
    }

    pub(super) fn exercise(&self, id: &'a str) -> String {
        let id = self.merged_into(id);
        match self.custom.get(id) {
            Some(name) if !name.is_empty() => name.to_string(),
            Some(_) => id.to_string(),
            None => self
                .catalogue
                .name(id)
                .unwrap_or_else(|| format!("openGym exercise {id}")),
        }
    }

    /// The workout's own name, else that of the routine it was started from.
    fn workout(&self, w: &Map<String, Value>) -> Option<String> {
        let routine = w
            .get("routineIds")
            .and_then(Value::as_array)
            .and_then(|ids| ids.first())
            .and_then(Value::as_str)
            .or_else(|| w.get("routineId").and_then(Value::as_str));
        Some(text(w, "name"))
            .filter(|n| !n.is_empty())
            .or_else(|| self.routines.get(routine?).copied())
            .filter(|n| !n.is_empty())
            .map(str::to_string)
    }
}

/// `ms` as a UTC time with the offset of zone `tz` there, or of this
/// computer's zone when the backup does not say.
fn zoned(ms: f64, tz: &str) -> Option<(DateTime<Utc>, i32)> {
    let t = DateTime::from_timestamp_millis(ms as i64)?;
    let offset = match tz.parse::<Tz>() {
        Ok(zone) => zone.offset_from_utc_datetime(&t.naive_utc()).fix(),
        Err(_) => chrono::Local.offset_from_utc_datetime(&t.naive_utc()).fix(),
    };
    Some((t, offset.local_minus_utc()))
}

/// Noon on `day` in zone `tz`, else in this computer's zone.
fn noon_in(day: NaiveDate, tz: &str) -> Option<(DateTime<Utc>, i32)> {
    match tz.parse::<Tz>() {
        Ok(zone) => {
            let t = zone.from_local_datetime(&noon(day)).earliest()?;
            Some((t.to_utc(), t.offset().fix().local_minus_utc()))
        }
        Err(_) => local(noon(day)),
    }
}

pub(super) fn parse(bytes: &[u8], catalogue: &Catalogue) -> Result<Vec<Workout>> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let state: Value =
        serde_json::from_slice(bytes).map_err(|e| ImportError::Json(e.to_string()))?;
    let state = state
        .as_object()
        .filter(|s| s.get("workouts").is_some_and(Value::is_array))
        .ok_or_else(|| ImportError::Invalid("not an openGym backup".into()))?;
    let unit = text(state, "unit");
    let names = Names::new(state, catalogue);
    let mut workouts: Vec<Workout> = list(state.get("workouts"))
        .filter_map(|w| workout(w, unit, &names))
        .collect();
    workouts.sort_by_key(|w| w.start);
    Ok(workouts)
}

fn workout(w: &Map<String, Value>, unit: &str, names: &Names) -> Option<Workout> {
    let entries = w.get("entries")?.as_array()?;
    let tz = text(w, "tz");
    let day = NaiveDate::parse_from_str(text(w, "d"), "%Y-%m-%d").ok();
    let (start, offset) = num(w, "start")
        .and_then(|ms| zoned(ms, tz))
        .or_else(|| noon_in(day?, tz))?;
    let mut out = Workout::new(start);
    out.tz_offset_s = Some(offset);
    out.name = names.workout(w);
    out.end = end_after(
        start,
        num(w, "end").and_then(|ms| zoned(ms, tz)).map(|(t, _)| t),
    )
    .filter(|t| *t > start);
    out.add_note(text(w, "note"));
    for e in entries.iter().filter_map(Value::as_object) {
        let Some(id) = e.get("id").and_then(Value::as_str) else {
            continue;
        };
        let exercise = names.exercise(id);
        let mut no = 0;
        for row in list(e.get("sets")) {
            let sides = side_rows(row);
            let done = match &sides {
                Some((l, r)) => is_done(l) || is_done(r),
                None => is_done(row),
            };
            if !done {
                continue;
            }
            no += 1;
            let warmup = is_warmup(row);
            // `isFailureSet`: marked on the row, never a warm-up.
            let failure = !warmup && row.get("failure").and_then(Value::as_bool) == Some(true);
            let limbs = match sides {
                Some((l, r)) => vec![l, r],
                None => vec![row],
            };
            for limb in limbs.into_iter().filter(|l| is_done(l)) {
                push_set(&mut out, &exercise, limb, warmup, failure, unit);
                let at = num(limb, "at")
                    .or_else(|| num(row, "at"))
                    .and_then(|ms| DateTime::from_timestamp_millis(ms as i64));
                if at.is_some_and(|t| t >= start && t - start < Duration::days(1)) {
                    out.last_set_at = out.last_set_at.max(at);
                }
            }
            add_notes(&mut out, &exercise, "", &no.to_string(), text(row, "note"));
        }
        add_notes(&mut out, &exercise, text(e, "note"), "", "");
    }
    (!out.sets.is_empty()).then_some(out)
}

fn is_done(row: &Map<String, Value>) -> bool {
    row.get("done").and_then(Value::as_bool) == Some(true)
}

/// A per-side row's two limbs (`isSideSet`).
fn side_rows(row: &Map<String, Value>) -> Option<(&Map<String, Value>, &Map<String, Value>)> {
    let sides = row.get("sides")?.as_object()?;
    Some((sides.get("L")?.as_object()?, sides.get("R")?.as_object()?))
}

/// `phaseForSet`: the row's `phase`, else the older `warmup` flag.
fn is_warmup(row: &Map<String, Value>) -> bool {
    match row
        .get("phase")
        .and_then(Value::as_str)
        .filter(|p| !p.is_empty())
    {
        Some(phase) => phase == "warmup",
        None => row.get("warmup").and_then(Value::as_bool) == Some(true),
    }
}

/// One completed row (or limb), and its drops when it is a drop set. A
/// set taken to failure with no effort rated is RIR 0.
fn push_set(
    w: &mut Workout,
    exercise: &str,
    row: &Map<String, Value>,
    warmup: bool,
    failure: bool,
    unit: &str,
) {
    let rpe = positive(num(row, "rpe"));
    let (reps, sec, min) = (
        positive(num(row, "r")),
        positive(num(row, "sec")),
        positive(num(row, "min")),
    );
    let cardio = reps.is_none() && (min.is_some() || positive(num(row, "speed")).is_some());
    let unloaded = reps.is_none() && (cardio || sec.is_some() || positive(num(row, "m")).is_some());
    let load = |m: &Map<String, Value>| positive(num(m, "w")).map(|v| to_kg(v, unit));
    w.sets.push(RawSet {
        exercise: exercise.to_string(),
        set_idx: w.sets.len() as u32,
        reps: if unloaded {
            None
        } else {
            Some(reps.unwrap_or(0.0) as u32)
        },
        load_kg: if cardio { None } else { load(row) },
        rpe,
        rir: effort_rir(num(row, "rir"), rpe, failure),
        warmup,
        duration_s: if cardio {
            min.map(|m| (m * 60.0).round()).or(sec)
        } else if reps.is_none() {
            sec
        } else {
            None
        },
    });
    if row.get("type").and_then(Value::as_str) == Some("dropset") {
        for drop in list(row.get("drops")) {
            w.sets.push(RawSet {
                exercise: exercise.to_string(),
                set_idx: w.sets.len() as u32,
                reps: Some(positive(num(drop, "r")).unwrap_or(0.0) as u32),
                load_kg: load(drop),
                ..RawSet::default()
            });
        }
    }
}
