//! Writes a lifting programme as an openGym plan file, the JSON that Plan →
//! share → "Import a plan file" reads (`buildPlanBundle` and `parsePlan`
//! in openGym's `frontend/src/lib/plan-share.js`): `{"opengym_plan": 1,
//! "exported", "name", "unit", "week": {getDay: [routine id]}, "routines":
//! [{"id", "name", "emoji", "ex": [exercise]}], "customEx", "programme_fmt":
//! 1, "programmes": [{"name", "weeks", "days"}]}`.
//!
//! openGym runs one set of routines on fixed weekdays; a programme (its
//! `lib/programmes.js`) runs them for up to 16 weeks, each week with its
//! own RPE per exercise or a deload. So the routines take their sets from
//! one week of the programme (the first that is not a deload), and the
//! programme carries every week's RPE targets and deloads. Exercises are
//! named by openGym catalogue id; one the catalogue lacks is sent as a
//! custom exercise, which openGym matches to one of the user's own by name.

use std::collections::BTreeSet;

use chrono::NaiveDate;
use harrier_core::routine::{Amount, Lift, LiftSet, Programme, ProgrammeWeek, Session};
use harrier_core::strength::slug;
use serde_json::{Map, Value, json};

use super::catalogue::Catalogue;
use crate::ExportFile;

const PLAN_FMT: u32 = 1;
const PROGRAMME_FMT: u32 = 1;
/// The longest programme openGym runs, weeks.
const MAX_WEEKS: usize = 16;
/// The RPE targets a programme week takes.
const RPE_RANGE: (f64, f64) = (6.0, 10.0);
const MAX_PYRAMID_SETS: usize = 10;
const MAX_WARMUPS: usize = 5;
const SG_NAME_MAX: usize = 40;
const NOTE_MAX: usize = 300;

/// A session's place in every week: weekday, then order within the day.
type Slot = (u8, usize);

/// `p` as an openGym plan file, exported on `today`.
pub fn plan(p: &Programme, today: NaiveDate, catalogue: &Catalogue) -> ExportFile {
    let mut ids = Ids::new(catalogue);
    let mut notes = Vec::new();
    let slots: BTreeSet<Slot> = p
        .weeks
        .iter()
        .flat_map(|w| (0..w.sessions.len()).map(move |i| Session::slot(w, i)))
        .collect();
    let slots: Vec<Slot> = slots.into_iter().collect();
    let rid = |slot: &Slot| {
        let i = slots.iter().position(|s| s == slot).expect("a known slot");
        format!("h{}", i + 1)
    };

    let mut routines = Vec::new();
    let mut names: Vec<String> = Vec::new();
    let mut differs = false;
    for slot in &slots {
        let (week, session) = source(p, *slot).expect("every slot has a session");
        differs |= p
            .weeks
            .iter()
            .filter_map(|w| session_at(w, *slot))
            .any(|s| !same_sets(s, session));
        let mut name = session.name.trim().to_string();
        if name.is_empty() || names.contains(&name) {
            let day = harrier_core::routine::WEEKDAYS[slot.0.min(6) as usize];
            name = if name.is_empty() {
                day.to_string()
            } else {
                format!("{name} ({day})")
            };
        }
        names.push(name.clone());
        let mut r = json!({
            "id": rid(slot),
            "name": name,
            "emoji": "figureStrength",
            "ex": exercises(&session.lifts, &mut ids),
        });
        if !session.note.trim().is_empty() {
            r["note"] = json!(session.note.trim());
        }
        routines.push((r, week));
    }
    let base_week = routines.iter().map(|(_, w)| *w).min().unwrap_or(0);
    if differs {
        notes.push(format!(
            "openGym repeats the same routines every week: their sets and weights are week {}'s; \
             the other weeks carry over only as RPE targets and deloads.",
            base_week + 1
        ));
    }

    let mut week = Map::new();
    for slot in &slots {
        let day = ((slot.0 as usize + 1) % 7).to_string();
        let ids_on_day = week.entry(day).or_insert_with(|| json!([]));
        ids_on_day
            .as_array_mut()
            .expect("a list")
            .push(json!(rid(slot)));
    }

    if p.weeks.len() > MAX_WEEKS {
        notes.push(format!(
            "openGym programmes run up to {MAX_WEEKS} weeks; weeks {} to {} are left out.",
            MAX_WEEKS + 1,
            p.weeks.len()
        ));
    }
    let weeks: Vec<Value> = p
        .weeks
        .iter()
        .take(MAX_WEEKS)
        .map(|w| programme_week(w, &rid, &mut ids))
        .collect();

    if !ids.customs.is_empty() {
        let names: Vec<&str> = ids.customs.iter().filter_map(|c| c["n"].as_str()).collect();
        notes.push(format!(
            "openGym's catalogue has no {}; they are added as custom exercises.",
            names.join(", ")
        ));
    }

    let json = json!({
        "opengym_plan": PLAN_FMT,
        "exported": today.to_string(),
        "name": p.name,
        "unit": "kg",
        "week": week,
        "routines": routines.into_iter().map(|(r, _)| r).collect::<Vec<_>>(),
        "customEx": ids.customs,
        "programme_fmt": PROGRAMME_FMT,
        "programmes": [{ "name": p.name, "weeks": weeks, "days": week }],
    });
    ExportFile { json, notes }
}

fn session_at(w: &ProgrammeWeek, slot: Slot) -> Option<&Session> {
    (0..w.sessions.len())
        .find(|i| Session::slot(w, *i) == slot)
        .map(|i| &w.sessions[i])
}

/// The week and session a slot's routine is taken from: the first week
/// with it that is not a deload, else the first with it.
fn source(p: &Programme, slot: Slot) -> Option<(usize, &Session)> {
    let with = |deload_ok: bool| {
        p.weeks.iter().enumerate().find_map(|(i, w)| {
            (deload_ok || !w.deload)
                .then(|| session_at(w, slot).map(|s| (i, s)))
                .flatten()
        })
    };
    with(false).or_else(|| with(true))
}

/// Whether two sessions ask for the same lifts and sets, effort aside.
fn same_sets(a: &Session, b: &Session) -> bool {
    let shape = |s: &Session| -> Vec<(String, Vec<(Amount, Option<f64>)>)> {
        s.lifts
            .iter()
            .map(|l| {
                (
                    l.name.to_lowercase(),
                    l.sets.iter().map(|x| (x.amount, x.weight_kg)).collect(),
                )
            })
            .collect()
    };
    shape(a) == shape(b)
}

/// openGym exercise ids for lift names, with the custom exercises needed.
struct Ids<'a> {
    catalogue: &'a Catalogue,
    customs: Vec<Value>,
}

impl<'a> Ids<'a> {
    fn new(catalogue: &'a Catalogue) -> Self {
        Self {
            catalogue,
            customs: Vec::new(),
        }
    }

    fn id(&mut self, name: &str) -> String {
        if let Some(id) = catalogue_id(self.catalogue, name) {
            return id.to_string();
        }
        let id = format!("hx-{}", slug(name));
        if !self.customs.iter().any(|c| c["id"] == id.as_str()) {
            self.customs.push(json!({
                "id": id,
                "n": name.trim().to_lowercase(),
                "bp": null,
            }));
        }
        id
    }
}

/// Common lift names the catalogue words otherwise: (name, catalogue's).
const ALIASES: &[(&str, &str)] = &[
    ("back squat", "barbell full squat"),
    ("barbell back squat", "barbell full squat"),
    ("barbell row", "barbell bent over row"),
    ("bent over row", "barbell bent over row"),
    ("overhead press", "barbell standing military press"),
    ("military press", "barbell standing military press"),
    ("ohp", "barbell standing military press"),
    ("rdl", "barbell romanian deadlift"),
    ("plank", "front plank"),
];

/// The catalogue id for `name`: by name, by a common alias, or as the
/// barbell lift ("Bench press" is the catalogue's "barbell bench press").
fn catalogue_id<'c>(catalogue: &'c Catalogue, name: &str) -> Option<&'c str> {
    let lower = name.trim().to_lowercase();
    let alias = ALIASES.iter().find(|(a, _)| *a == lower).map(|(_, to)| *to);
    catalogue
        .id_by_name(&lower)
        .or_else(|| alias.and_then(|a| catalogue.id_by_name(a)))
        .or_else(|| catalogue.id_by_name(&format!("barbell {lower}")))
}

fn exercises(lifts: &[Lift], ids: &mut Ids) -> Vec<Value> {
    let mut groups: Vec<&str> = Vec::new();
    lifts
        .iter()
        .filter(|l| !l.sets.is_empty())
        .map(|l| {
            let mut e = exercise(l, ids);
            if let Some(g) = &l.superset {
                let n = groups.iter().position(|x| x == g).unwrap_or_else(|| {
                    groups.push(g);
                    groups.len() - 1
                });
                e["sg"] = json!(format!("g{}", n + 1));
                e["sgName"] = json!(g.chars().take(SG_NAME_MAX).collect::<String>());
                // The rest between rounds: what the group's last member rests.
                let last = lifts.iter().rev().find(|x| x.superset.as_ref() == Some(g));
                if let Some(r) = last.and_then(|x| x.rest_s).filter(|r| *r > 0) {
                    e["sgRest"] = json!(r);
                }
            } else if let Some(r) = l.rest_s.filter(|r| *r > 0) {
                e["restSec"] = json!(r);
            }
            e
        })
        .collect()
}

fn exercise(l: &Lift, ids: &mut Ids) -> Value {
    let sets: Vec<LiftSet> = l.sets.iter().copied().take(20).collect();
    let first = sets[0];
    let mut e = json!({ "id": ids.id(&l.name), "sets": sets.len() });
    match first.amount {
        Amount::Seconds(s) => {
            e["mode"] = json!("time");
            e["sec"] = json!(s);
        }
        Amount::Metres(m) => {
            e["mode"] = json!("distance");
            e["m"] = json!(m);
        }
        Amount::Reps(_) | Amount::Max => reps_fields(&mut e, &sets),
    }
    if let Some(w) = first.weight_kg.filter(|w| *w > 0.0) {
        e["weight"] = json!(w);
    }
    failure_fields(&mut e, &sets);
    if !l.warmups.is_empty() {
        e["warmupSets"] = json!(l.warmups.len().min(MAX_WARMUPS));
    }
    let note = note(l);
    if !note.is_empty() {
        e["note"] = json!(note);
    }
    e
}

/// Reps, and per-set reps and weights as a pyramid when they differ.
fn reps_fields(e: &mut Value, sets: &[LiftSet]) {
    let target = |s: &LiftSet| match s.amount {
        Amount::Reps(r) => json!(r),
        _ => json!("max"),
    };
    if let Amount::Reps(r) = sets[0].amount {
        e["reps"] = json!(r);
    }
    let reps_vary = sets.iter().any(|s| s.amount != sets[0].amount);
    let weights_vary = sets.iter().any(|s| s.weight_kg != sets[0].weight_kg);
    if (reps_vary || weights_vary) && sets.len() <= MAX_PYRAMID_SETS {
        e["pyramid"] = json!(sets.iter().map(target).collect::<Vec<_>>());
        if weights_vary {
            e["pyramidWeight"] = json!(
                sets.iter()
                    .map(|s| s.weight_kg.unwrap_or(0.0))
                    .collect::<Vec<_>>()
            );
        }
    }
}

/// Which sets go to failure: RIR 0, or as many reps as possible.
fn failure_fields(e: &mut Value, sets: &[LiftSet]) {
    let failed: Vec<usize> = sets
        .iter()
        .enumerate()
        .filter(|(_, s)| s.to_failure())
        .map(|(i, _)| i + 1)
        .collect();
    if failed.is_empty() {
        return;
    }
    if failed.len() == sets.len() {
        e["failureSets"] = json!("all");
    } else if failed == [sets.len()] {
        e["lastToFailure"] = json!(true);
    } else {
        e["failureSets"] = json!(failed);
    }
}

/// The lift's note, with the effort it asks for.
fn note(l: &Lift) -> String {
    let mut parts = Vec::new();
    let efforts: BTreeSet<String> = l
        .sets
        .iter()
        .filter_map(|s| s.rpe.filter(|r| *r < 10.0))
        .map(effort_text)
        .collect();
    if !efforts.is_empty() {
        parts.push(efforts.into_iter().collect::<Vec<_>>().join(", "));
    }
    if !l.note.trim().is_empty() {
        parts.push(l.note.trim().to_string());
    }
    parts.join(" · ").chars().take(NOTE_MAX).collect()
}

fn effort_text(rpe: f64) -> String {
    let n = |v: f64| {
        if v.fract() == 0.0 {
            format!("{v:.0}")
        } else {
            format!("{v:.1}")
        }
    };
    format!("RPE {} (RIR {})", n(rpe), n(10.0 - rpe))
}

/// One programme week: a deload, and the RPE of each exercise of each of
/// its sessions, keyed `routine:exercise`.
fn programme_week(w: &ProgrammeWeek, rid: &dyn Fn(&Slot) -> String, ids: &mut Ids) -> Value {
    let mut t = Map::new();
    for i in 0..w.sessions.len() {
        let r = rid(&Session::slot(w, i));
        for l in &w.sessions[i].lifts {
            let rpe = l.sets.iter().find_map(|s| s.rpe);
            let Some(rpe) = rpe.filter(|r| (RPE_RANGE.0..=RPE_RANGE.1).contains(r)) else {
                continue;
            };
            t.entry(format!("{r}:{}", ids.id(&l.name)))
                .or_insert_with(|| json!({ "rpe": rpe }));
        }
    }
    let mut out = json!({});
    if w.deload {
        out["deload"] = json!(true);
    }
    if !t.is_empty() {
        out["t"] = Value::Object(t);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalogue() -> Catalogue {
        Catalogue::parse("0025\tbarbell bench press\n0043\tbarbell full squat\n")
    }

    #[test]
    fn finds_catalogue_ids_by_name_alias_and_barbell() {
        let c = Catalogue::parse(
            "0025\tbarbell bench press\n0043\tbarbell full squat\n0463\tfront plank\n",
        );
        assert_eq!(catalogue_id(&c, "Barbell Bench Press"), Some("0025"));
        assert_eq!(catalogue_id(&c, "Bench press"), Some("0025"));
        assert_eq!(catalogue_id(&c, "Back squat"), Some("0043"));
        assert_eq!(catalogue_id(&c, "Plank"), Some("0463"));
        assert_eq!(catalogue_id(&c, "Zottman curl"), None);
    }

    fn set(amount: Amount, kg: Option<f64>, rpe: Option<f64>) -> LiftSet {
        LiftSet {
            amount,
            weight_kg: kg,
            rpe,
        }
    }

    fn lift(name: &str, sets: Vec<LiftSet>) -> Lift {
        Lift {
            name: name.into(),
            sets,
            ..Lift::default()
        }
    }

    fn session(weekday: u8, name: &str, lifts: Vec<Lift>) -> Session {
        Session {
            weekday,
            name: name.into(),
            note: String::new(),
            lifts,
        }
    }

    fn programme() -> Programme {
        let mut squat = lift(
            "Barbell full squat",
            vec![set(Amount::Reps(5), Some(100.0), Some(8.0)); 3],
        );
        squat.rest_s = Some(180);
        squat.warmups = vec![LiftSet::reps(5); 2];
        let mut bench = lift(
            "Barbell bench press",
            vec![
                set(Amount::Reps(8), Some(70.0), Some(8.0)),
                set(Amount::Reps(6), Some(75.0), Some(9.0)),
                set(Amount::Max, Some(60.0), None),
            ],
        );
        bench.note = "Pause".into();
        let mut plank = lift("Plank", vec![set(Amount::Seconds(45), None, None); 3]);
        plank.superset = Some("Core".into());
        plank.rest_s = Some(0);
        let mut bug = lift("Dead bug", vec![LiftSet::reps(10); 3]);
        bug.superset = Some("Core".into());
        bug.rest_s = Some(60);
        let mut light = squat.clone();
        light.sets = vec![set(Amount::Reps(5), Some(90.0), Some(7.0)); 2];
        Programme {
            name: "Block".into(),
            weeks: vec![
                ProgrammeWeek {
                    deload: true,
                    sessions: vec![session(0, "Lower", vec![light])],
                },
                ProgrammeWeek {
                    deload: false,
                    sessions: vec![
                        session(0, "Lower", vec![squat.clone()]),
                        session(3, "Upper", vec![bench, plank, bug]),
                    ],
                },
                ProgrammeWeek {
                    deload: false,
                    sessions: vec![session(0, "Lower", vec![squat])],
                },
            ],
        }
    }

    fn file() -> ExportFile {
        plan(
            &programme(),
            NaiveDate::from_ymd_opt(2026, 12, 17).unwrap(),
            &catalogue(),
        )
    }

    #[test]
    fn writes_routines_on_their_weekdays() {
        let j = file().json;
        assert_eq!(j["opengym_plan"], 1);
        assert_eq!(j["exported"], "2026-12-17");
        assert_eq!(j["unit"], "kg");
        assert_eq!(j["week"], json!({ "1": ["h1"], "4": ["h2"] }));
        let r = j["routines"].as_array().unwrap();
        assert_eq!(r.len(), 2);
        assert_eq!(r[0]["name"], "Lower");
        assert_eq!(r[1]["name"], "Upper");
    }

    #[test]
    fn routines_take_the_first_full_week() {
        let j = file().json;
        let squat = &j["routines"][0]["ex"][0];
        assert_eq!(
            squat,
            &json!({
                "id": "0043", "sets": 3, "reps": 5, "weight": 100.0,
                "warmupSets": 2, "restSec": 180, "note": "RPE 8 (RIR 2)",
            })
        );
    }

    #[test]
    fn varying_sets_are_a_pyramid_and_failure_is_marked() {
        let j = file().json;
        let bench = &j["routines"][1]["ex"][0];
        assert_eq!(bench["id"], "0025");
        assert_eq!(bench["pyramid"], json!([8, 6, "max"]));
        assert_eq!(bench["pyramidWeight"], json!([70.0, 75.0, 60.0]));
        assert_eq!(bench["lastToFailure"], true);
        assert_eq!(bench["note"], "RPE 8 (RIR 2), RPE 9 (RIR 1) · Pause");
    }

    #[test]
    fn supersets_share_a_group_and_rest_between_rounds() {
        let j = file().json;
        let ex = j["routines"][1]["ex"].as_array().unwrap();
        let plank = &ex[1];
        assert_eq!(plank["mode"], "time");
        assert_eq!(plank["sec"], 45);
        for e in &ex[1..] {
            assert_eq!(e["sg"], "g1");
            assert_eq!(e["sgName"], "Core");
            assert_eq!(e["sgRest"], 60);
            assert!(e.get("restSec").is_none());
        }
    }

    #[test]
    fn unknown_exercises_are_custom() {
        let f = file();
        assert_eq!(
            f.json["customEx"],
            json!([
                { "id": "hx-plank", "n": "plank", "bp": null },
                { "id": "hx-dead-bug", "n": "dead bug", "bp": null },
            ])
        );
        assert!(f.notes.iter().any(|n| n.contains("plank, dead bug")));
    }

    #[test]
    fn the_programme_carries_weekly_effort_and_deloads() {
        let f = file();
        let p = &f.json["programmes"][0];
        assert_eq!(f.json["programme_fmt"], 1);
        assert_eq!(p["name"], "Block");
        assert_eq!(p["days"], f.json["week"]);
        assert_eq!(
            p["weeks"],
            json!([
                { "deload": true, "t": { "h1:0043": { "rpe": 7.0 } } },
                { "t": { "h1:0043": { "rpe": 8.0 }, "h2:0025": { "rpe": 8.0 } } },
                { "t": { "h1:0043": { "rpe": 8.0 } } },
            ])
        );
        assert!(
            f.notes.iter().any(|n| n.contains("week 2's")),
            "the deload week's lighter sets differ: {:?}",
            f.notes
        );
    }
}
