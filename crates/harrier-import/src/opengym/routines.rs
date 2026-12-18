//! openGym's routines and when it schedules them, from a backup (the
//! profile document) or a plan file (Plan → share), to make a plan from:
//! each routine a session of lifts, the weekly schedule and the rotation of
//! days where the file has them, and the length and deload weeks of a
//! programme that comes with it.
//!
//! A routine is `{"id", "name", "ex": [exercise]}`; an exercise is
//! `{"id", "sets", "reps", "weight"}`, and in plan files also `"mode"`
//! ("time" with `"sec"`, "distance" with `"m"`), `"pyramid"` and
//! `"pyramidWeight"` (per-set reps and weights), `"warmupSets"`,
//! `"restSec"`, a superset `"sg"` with `"sgName"` and `"sgRest"`,
//! `"failureSets"` ("all" or set numbers), `"lastToFailure"` and `"note"`.
//! A weight of 0 is "as last time": the backup's `"exWeights"` give it.
//! `"week"` maps a weekday (`getDay`, 0 for Sunday) to routine ids;
//! `"rotation": {"sequence": [id or "rest"]}` runs day after day, used
//! when `"scheduleMode"` is "rotation".

use harrier_core::routine::{Amount, Lift, LiftSet, Session};
use serde_json::{Map, Value};

use super::catalogue::Catalogue;
use super::from_backup::{Names, list, num, text};
use crate::lifting::to_kg;
use crate::{ImportError, Result};

/// The most weeks a rotation of days is laid out over before it comes back
/// round to the same weekday.
pub const MAX_ROTATION_WEEKS: usize = 12;

/// How openGym schedules routines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Schedule {
    /// Routines on fixed weekdays.
    Weekly,
    /// Routines and rest days in turn, day after day.
    Rotation,
}

/// A routine as a session of lifts, by its openGym id.
#[derive(Debug, Clone, PartialEq)]
pub struct Routine {
    pub id: String,
    pub session: Session,
}

/// A programme's length and its deload weeks (from 0).
#[derive(Debug, Clone, PartialEq)]
pub struct ProgrammeShape {
    pub weeks: u32,
    pub deloads: Vec<u32>,
}

/// What a backup or plan file holds to make a plan from.
#[derive(Debug, Clone, PartialEq)]
pub struct Routines {
    pub name: String,
    pub routines: Vec<Routine>,
    /// The schedules the file has, the one openGym runs first.
    pub schedules: Vec<Schedule>,
    /// Weekday (0 for Monday) and routine id of the weekly schedule.
    pub weekly: Vec<(u8, String)>,
    /// The rotation's days: a routine id, or none for rest.
    pub rotation: Vec<Option<String>>,
    pub programme: Option<ProgrammeShape>,
    /// What does not carry over.
    pub notes: Vec<String>,
}

impl Routines {
    /// The weeks a schedule lays out, each its (weekday, routine id), from
    /// a Monday: one for the weekly schedule; for a rotation, enough to come
    /// back round to Monday, at most [`MAX_ROTATION_WEEKS`].
    pub fn weeks(&self, schedule: Schedule) -> Vec<Vec<(u8, String)>> {
        match schedule {
            Schedule::Weekly if self.weekly.is_empty() => Vec::new(),
            Schedule::Weekly => vec![self.weekly.clone()],
            Schedule::Rotation => {
                let n = self.rotation.len();
                if n == 0 {
                    return Vec::new();
                }
                let weeks = (lcm(n, 7) / 7).min(MAX_ROTATION_WEEKS);
                (0..weeks)
                    .map(|w| {
                        (0..7)
                            .filter_map(|d| {
                                let id = self.rotation[(w * 7 + d) % n].clone()?;
                                Some((d as u8, id))
                            })
                            .collect()
                    })
                    .collect()
            }
        }
    }

    /// Whether a rotation runs out before it comes back round to Monday.
    pub fn rotation_cut(&self) -> bool {
        let n = self.rotation.len();
        n > 0 && lcm(n, 7) / 7 > MAX_ROTATION_WEEKS
    }

    pub fn routine(&self, id: &str) -> Option<&Routine> {
        self.routines.iter().find(|r| r.id == id)
    }
}

fn gcd(a: usize, b: usize) -> usize {
    if b == 0 { a } else { gcd(b, a % b) }
}

fn lcm(a: usize, b: usize) -> usize {
    a / gcd(a, b) * b
}

/// True for an openGym plan file.
pub fn looks_like_plan(bytes: &[u8]) -> bool {
    let has = |key: &[u8]| bytes.windows(key.len()).any(|w| w == key);
    has(b"\"opengym_plan\"") && has(b"\"routines\"")
}

/// Reads routines and their schedule from a backup or a plan file.
pub fn parse(bytes: &[u8], catalogue: &Catalogue) -> Result<Routines> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let state: Value =
        serde_json::from_slice(bytes).map_err(|e| ImportError::Json(e.to_string()))?;
    let state = state
        .as_object()
        .filter(|s| s.get("routines").is_some_and(Value::is_array))
        .ok_or_else(|| ImportError::Invalid("no openGym routines in this file".into()))?;
    let names = Names::new(state, catalogue);
    let unit = text(state, "unit");
    let last_weights = state.get("exWeights").and_then(Value::as_object);
    let default_rest = num(state, "restSec").filter(|r| *r > 0.0).map(|r| r as u32);
    let mut notes = Vec::new();

    let routines: Vec<Routine> = list(state.get("routines"))
        .filter_map(|r| {
            let id = r.get("id")?.as_str()?.to_string();
            let name = Some(text(r, "name"))
                .filter(|n| !n.is_empty())
                .unwrap_or("openGym routine")
                .to_string();
            let lifts = list(r.get("ex"))
                .filter_map(|e| lift(e, &names, unit, last_weights, default_rest))
                .collect();
            Some(Routine {
                id,
                session: Session {
                    weekday: 0,
                    name,
                    note: text(r, "note").to_string(),
                    lifts,
                },
            })
        })
        .collect();
    if routines.is_empty() {
        return Err(ImportError::Invalid(
            "this openGym file has no routines".into(),
        ));
    }
    let known = |id: &str| routines.iter().any(|r| r.id == id);

    let weekly: Vec<(u8, String)> = state
        .get("week")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(day, ids)| {
            Some((day.parse::<u8>().ok().filter(|d| *d < 7)?, ids.as_array()?))
        })
        .flat_map(|(day, ids)| {
            ids.iter()
                .filter_map(Value::as_str)
                .filter(|id| known(id))
                .map(move |id| ((day + 6) % 7, id.to_string()))
        })
        .collect::<Vec<_>>();
    let mut weekly = weekly;
    weekly.sort_by_key(|(d, _)| *d);

    let rotation: Vec<Option<String>> = state
        .get("rotation")
        .and_then(|r| r.get("sequence"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|v| v.as_str().filter(|id| known(id)).map(str::to_string))
        .collect();
    let rotation = if rotation.iter().any(Option::is_some) {
        rotation
    } else {
        Vec::new()
    };

    let rotating = text(state, "scheduleMode") == "rotation" && !rotation.is_empty();
    let mut schedules = Vec::new();
    if rotating {
        schedules.push(Schedule::Rotation);
    }
    if !weekly.is_empty() {
        schedules.push(Schedule::Weekly);
    }
    if !rotating && !rotation.is_empty() {
        schedules.push(Schedule::Rotation);
    }

    let programme = programme(state).map(|p| {
        let weeks: Vec<&Map<String, Value>> = list(p.get("weeks")).collect();
        if weeks.iter().any(|w| w.get("t").is_some()) {
            notes.push(
                "openGym's per-week effort targets are not carried over; adjust each \
                 week's intensity in the plan if you need them."
                    .into(),
            );
        }
        ProgrammeShape {
            weeks: weeks.len() as u32,
            deloads: weeks
                .iter()
                .enumerate()
                .filter(|(_, w)| w.get("deload").and_then(Value::as_bool) == Some(true))
                .map(|(i, _)| i as u32)
                .collect(),
        }
    });
    let programme = programme.filter(|p| p.weeks > 0);

    Ok(Routines {
        name: Some(text(state, "name"))
            .filter(|n| !n.is_empty())
            .unwrap_or("openGym routines")
            .to_string(),
        routines,
        schedules,
        weekly,
        rotation,
        programme,
        notes,
    })
}

/// The programme the file comes with: a plan file's first, or the
/// backup's running one.
fn programme(state: &Map<String, Value>) -> Option<&Map<String, Value>> {
    match state.get("programmes")? {
        Value::Array(list) => list.first()?.as_object(),
        Value::Object(by_id) => by_id.get(state.get("programme")?.as_str()?)?.as_object(),
        _ => None,
    }
}

fn lift(
    e: &Map<String, Value>,
    names: &Names,
    unit: &str,
    last_weights: Option<&Map<String, Value>>,
    default_rest: Option<u32>,
) -> Option<Lift> {
    let id = e.get("id")?.as_str()?;
    let n = num(e, "sets").unwrap_or(1.0).clamp(1.0, 20.0) as usize;
    let kg = |w: f64| Some(to_kg(w, unit)).filter(|k| *k > 0.0);
    let weight = num(e, "weight")
        .filter(|w| *w > 0.0)
        .or_else(|| num(last_weights?.get(id)?.as_object()?, "w"))
        .and_then(kg);
    let pyramid = e.get("pyramid").and_then(Value::as_array);
    let pyramid_weight = e.get("pyramidWeight").and_then(Value::as_array);
    let amount = |i: usize| -> Amount {
        match text(e, "mode") {
            "time" => Amount::Seconds(num(e, "sec").unwrap_or(30.0) as u32),
            "distance" => Amount::Metres(num(e, "m").unwrap_or(100.0)),
            _ => match pyramid.and_then(|p| p.get(i)) {
                Some(Value::String(s)) if s == "max" => Amount::Max,
                Some(v) => Amount::Reps(v.as_f64().unwrap_or(1.0).max(1.0) as u32),
                None => Amount::Reps(num(e, "reps").unwrap_or(1.0).max(1.0) as u32),
            },
        }
    };
    let failed = |i: usize| match e.get("failureSets") {
        Some(Value::String(s)) if s == "all" => true,
        Some(Value::Array(sets)) => sets.iter().any(|s| s.as_u64() == Some(i as u64 + 1)),
        _ => e.get("lastToFailure").and_then(Value::as_bool) == Some(true) && i + 1 == n,
    };
    let sets = (0..n)
        .map(|i| LiftSet {
            amount: amount(i),
            weight_kg: pyramid_weight
                .and_then(|p| p.get(i))
                .and_then(Value::as_f64)
                .filter(|w| *w > 0.0)
                .and_then(kg)
                .or(weight),
            rpe: failed(i).then_some(10.0),
        })
        .collect::<Vec<_>>();
    let warmups = (0..num(e, "warmupSets").unwrap_or(0.0).clamp(0.0, 10.0) as usize)
        .map(|_| LiftSet {
            amount: sets[0].amount,
            weight_kg: None,
            rpe: None,
        })
        .collect();
    let superset = e.get("sg").and_then(Value::as_str).map(|g| {
        Some(text(e, "sgName"))
            .filter(|s| !s.is_empty())
            .unwrap_or(g)
            .to_string()
    });
    let rest = if superset.is_some() {
        num(e, "sgRest").map(|r| r as u32)
    } else {
        num(e, "restSec").map(|r| r as u32).or(default_rest)
    };
    Some(Lift {
        name: names.exercise(id),
        sets,
        warmups,
        rest_s: rest,
        superset,
        note: text(e, "note").to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn catalogue() -> Catalogue {
        Catalogue::parse(
            "# test\n0025\tbarbell bench press\n0043\tbarbell full squat\n0031\tbarbell curl\n",
        )
    }

    fn backup() -> Value {
        json!({
            "unit": "lb", "restSec": 150, "scheduleMode": "rotation",
            "customEx": [{"id": "cu_1", "n": "grip trainer"}],
            "routines": [
                {"id": "a", "name": "Full Body A", "ex": [
                    {"id": "0043", "sets": 3, "reps": 8, "weight": 0},
                    {"id": "0025", "sets": 3, "reps": 8, "weight": 100}]},
                {"id": "b", "name": "Full Body B", "ex": [{"id": "cu_1", "sets": 2, "reps": 20, "weight": 0}]},
            ],
            "week": {"1": ["a"], "4": ["b"], "6": ["gone"]},
            "rotation": {"sequence": ["a", "rest", "b", "rest", "a"]},
            "exWeights": {"0043": {"w": 135, "d": "2026-12-17"}},
            "programmes": {}, "programme": null,
            "workouts": [],
        })
    }

    #[test]
    fn reads_routines_with_their_last_weights() {
        let r = parse(backup().to_string().as_bytes(), &catalogue()).unwrap();
        assert_eq!(r.name, "openGym routines");
        assert_eq!(r.routines.len(), 2);
        let a = &r.routine("a").unwrap().session;
        assert_eq!(a.name, "Full Body A");
        let squat = &a.lifts[0];
        assert_eq!(squat.name, "Barbell Full Squat");
        assert_eq!(squat.sets.len(), 3);
        assert_eq!(squat.sets[0].amount, Amount::Reps(8));
        assert!(
            (squat.sets[0].weight_kg.unwrap() - 135.0 * 0.453_592_37).abs() < 1e-9,
            "as last time"
        );
        assert!((a.lifts[1].sets[0].weight_kg.unwrap() - 45.359_237).abs() < 1e-9);
        assert_eq!(squat.rest_s, Some(150), "the profile's rest");
        let grip = &r.routine("b").unwrap().session.lifts[0];
        assert_eq!(
            (grip.name.as_str(), grip.sets[0].weight_kg),
            ("grip trainer", None)
        );
    }

    #[test]
    fn lays_out_the_weekly_schedule_and_the_rotation() {
        let r = parse(backup().to_string().as_bytes(), &catalogue()).unwrap();
        assert_eq!(
            r.schedules,
            [Schedule::Rotation, Schedule::Weekly],
            "openGym runs the rotation"
        );
        // getDay 1 (Monday) and 4 (Thursday); an unknown routine is left out.
        assert_eq!(
            r.weeks(Schedule::Weekly),
            vec![vec![(0, "a".to_string()), (3, "b".to_string())]]
        );
        // Five days in turn come back round to Monday after five weeks.
        let weeks = r.weeks(Schedule::Rotation);
        assert_eq!(weeks.len(), 5);
        let days: Vec<u8> = weeks[0].iter().map(|(d, _)| *d).collect();
        assert_eq!(days, [0, 2, 4, 5], "a, b, a, then a again on day 6");
        assert_eq!(
            weeks[1][0],
            (0, "b".to_string()),
            "day 8 is the rotation's third"
        );
        assert!(!r.rotation_cut());

        let mut weekly = backup();
        weekly["scheduleMode"] = "week".into();
        let r = parse(weekly.to_string().as_bytes(), &catalogue()).unwrap();
        assert_eq!(r.schedules, [Schedule::Weekly, Schedule::Rotation]);
    }

    #[test]
    fn reads_plan_files_with_their_programme() {
        let plan = json!({
            "opengym_plan": 1, "name": "Strength block", "unit": "kg",
            "week": {"1": ["h1"], "5": ["h2"]},
            "routines": [
                {"id": "h1", "name": "Mon", "ex": [
                    {"id": "0043", "sets": 3, "reps": 5, "weight": 100, "restSec": 180,
                     "warmupSets": 2, "lastToFailure": true, "note": "brace"},
                    {"id": "0025", "sets": 3, "pyramid": [8, 6, "max"], "pyramidWeight": [60, 65, 0]}]},
                {"id": "h2", "name": "Fri", "ex": [
                    {"id": "0031", "sets": 2, "reps": 10, "sg": "g1", "sgName": "Arms"},
                    {"id": "0025", "sets": 2, "mode": "time", "sec": 45, "sg": "g1", "sgName": "Arms", "sgRest": 90}]},
            ],
            "customEx": [],
            "programmes": [{"name": "Strength block", "days": {"1": ["h1"]},
                "weeks": [{}, {"t": {"h1:0043": {"rpe": 8}}}, {"deload": true}, {}]}],
        });
        let bytes = plan.to_string();
        assert!(looks_like_plan(bytes.as_bytes()));
        let r = parse(bytes.as_bytes(), &catalogue()).unwrap();
        assert_eq!(r.name, "Strength block");
        assert_eq!(r.schedules, [Schedule::Weekly]);
        assert_eq!(
            r.programme,
            Some(ProgrammeShape {
                weeks: 4,
                deloads: vec![2]
            })
        );
        assert_eq!(r.notes.len(), 1, "per-week effort is noted");
        let mon = &r.routine("h1").unwrap().session.lifts;
        assert_eq!(mon[0].warmups.len(), 2);
        assert_eq!(
            mon[0].sets.iter().map(|s| s.rpe).collect::<Vec<_>>(),
            [None, None, Some(10.0)]
        );
        assert_eq!((mon[0].rest_s, mon[0].note.as_str()), (Some(180), "brace"));
        let amounts: Vec<Amount> = mon[1].sets.iter().map(|s| s.amount).collect();
        assert_eq!(amounts, [Amount::Reps(8), Amount::Reps(6), Amount::Max]);
        assert_eq!(mon[1].sets[2].weight_kg, None);
        let fri = &r.routine("h2").unwrap().session.lifts;
        assert!(fri.iter().all(|l| l.superset.as_deref() == Some("Arms")));
        assert_eq!(fri[1].sets[0].amount, Amount::Seconds(45));
        assert_eq!(fri[1].rest_s, Some(90));
    }

    #[test]
    fn rejects_files_without_routines() {
        assert!(parse(br#"{"routines": []}"#, &catalogue()).is_err());
        assert!(parse(br#"{"workouts": []}"#, &catalogue()).is_err());
        assert!(!looks_like_plan(br#"{"routines": []}"#));
    }
}
