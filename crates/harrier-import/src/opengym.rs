//! openGym exports: the workout CSV and the backup JSON. Each workout
//! becomes one strength activity. [`plan`] writes the other way: a lifting
//! programme as an openGym plan file.
//!
//! openGym (github.com/DuarteSantos8/openGym) logs times on the phone's
//! clock: where an export gives no zone, times are read in this computer's
//! zone, and a workout with no start time starts at local noon on its day.

pub mod catalogue;
mod from_backup;
mod from_csv;
pub mod plan;
pub mod routines;

use chrono::{
    DateTime, Duration, Local, NaiveDate, NaiveDateTime, NaiveTime, Offset, TimeZone, Utc,
};
use harrier_core::{RawActivity, SourceFormat};

use crate::Result;
use crate::lifting::{self, Workout};

pub fn looks_like_csv(bytes: &[u8]) -> bool {
    from_csv::looks_like(bytes)
}

pub fn parse_csv(bytes: &[u8]) -> Result<Vec<RawActivity>> {
    activities(from_csv::parse(bytes)?)
}

pub fn looks_like_backup(bytes: &[u8]) -> bool {
    from_backup::looks_like(bytes)
}

/// Reads a backup, naming catalogue exercises from the bundled catalogue.
pub fn parse_backup(bytes: &[u8]) -> Result<Vec<RawActivity>> {
    activities(from_backup::parse(bytes, catalogue::Catalogue::bundled())?)
}

/// Reads the routines and schedule of a backup or plan file, naming
/// catalogue exercises from the bundled catalogue.
pub fn parse_routines(bytes: &[u8]) -> Result<routines::Routines> {
    routines::parse(bytes, catalogue::Catalogue::bundled())
}

fn activities(workouts: Vec<Workout>) -> Result<Vec<RawActivity>> {
    lifting::activities(workouts, SourceFormat::OpenGym, "openGym")
}

/// A local wall-clock time in this computer's zone, with its offset.
fn local(t: NaiveDateTime) -> Option<(DateTime<Utc>, i32)> {
    let t = Local.from_local_datetime(&t).earliest()?;
    Some((t.to_utc(), t.offset().fix().local_minus_utc()))
}

/// Noon on `day`, where a workout with no start time starts.
fn noon(day: NaiveDate) -> NaiveDateTime {
    day.and_time(NaiveTime::from_hms_opt(12, 0, 0).expect("valid time"))
}

/// `end`, when it is within a day after `start`.
fn end_after(start: DateTime<Utc>, end: Option<DateTime<Utc>>) -> Option<DateTime<Utc>> {
    end.filter(|t| *t - start < Duration::days(1))
}

/// Notes on an exercise and on one of its sets, as the workout keeps them.
fn add_notes(w: &mut Workout, exercise: &str, note: &str, set: &str, set_note: &str) {
    if !note.trim().is_empty() {
        w.add_note(&format!("{exercise}: {}", note.trim()));
    }
    if !set_note.trim().is_empty() {
        w.add_note(&format!("{exercise}, set {set}: {}", set_note.trim()));
    }
}

/// A set's reps in reserve: as logged, else 0 for a set taken to failure
/// with no effort rated by hand (openGym's `effort.js rirOf`).
pub(crate) fn effort_rir(logged: Option<f64>, rpe: Option<f64>, failure: bool) -> Option<f64> {
    logged
        .filter(|r| *r >= 0.0)
        .or((failure && rpe.is_none()).then_some(0.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lifting::SECONDS_PER_SET;
    use chrono::NaiveDateTime;
    use harrier_core::Sport;

    const CSV: &str = "\u{feff}date,start_time,end_time,workout,workout_note,exercise,exercise_id,body_part,superset_id,set,set_type,side,weight,unit,reps,rpe,rir,distance_km,seconds,incline,resistance_level,note,set_note,tempo,bands,set_color,rep_hold_sec\r
2025-07-21,2025-07-21 17:00,2025-07-21 18:00,Upper A,Good day,Barbell Bench Press,0025,chest,,1,warmup,,40,kg,8,,,,,,,elbows in,,,,,\r
2025-07-21,2025-07-21 17:00,2025-07-21 18:00,Upper A,Good day,Barbell Bench Press,0025,chest,,2,normal,,60,kg,8,8,2,,,,,,,,,,\r
2025-07-21,2025-07-21 17:00,2025-07-21 18:00,Upper A,Good day,Barbell Bench Press,0025,chest,,3,failure,,62.5,kg,6,,,,,,,,last rep slow,,,,\r
2025-07-21,2025-07-21 17:00,2025-07-21 18:00,Upper A,Good day,Barbell Bench Press,0025,chest,,3,drop,,40,kg,8,,,,,,,,,,,,\r
2025-07-21,2025-07-21 17:00,2025-07-21 18:00,Upper A,Good day,Dumbbell Row,0293,back,,1,normal,L,50,lb,10,,,,,,,,,,,,\r
2025-07-21,2025-07-21 17:00,2025-07-21 18:00,Upper A,Good day,Dumbbell Row,0293,back,,1,normal,R,50,lb,10,,,,,,,,,,,,\r
2025-07-21,2025-07-21 17:00,2025-07-21 18:00,Upper A,Good day,Push Up,0662,chest,,1,normal,,0,kg,15,,,,,,,,,,,,\r
2025-07-21,2025-07-21 17:00,2025-07-21 18:00,Upper A,Good day,Plank,0464,waist,,1,normal,,0,kg,,,,,60,,,,,,,,\r
2025-09-03,,,,,'-Weird Name,cu_x,,,1,normal,,20,kg,10,,,,,,,,,,,,\r
";

    #[test]
    fn groups_sets_into_workouts() {
        assert!(looks_like_csv(CSV.as_bytes()));
        let w = parse_csv(CSV.as_bytes()).unwrap();
        assert_eq!(w.len(), 2);

        let a = &w[0];
        let (start, offset) =
            local(NaiveDateTime::parse_from_str("2025-07-21 17:00", "%Y-%m-%d %H:%M").unwrap())
                .unwrap();
        assert_eq!((a.start_utc, a.tz_offset_s), (start, Some(offset)));
        assert_eq!(a.format, SourceFormat::OpenGym);
        assert_eq!(a.sport, Sport::Strength);
        assert_eq!(a.device.as_deref(), Some("openGym"));
        assert_eq!(a.name.as_deref(), Some("Upper A"));
        assert_eq!(a.totals.elapsed_s, Some(3600.0));
        assert_eq!(
            a.notes.as_deref(),
            Some(
                "Good day\n\nBarbell Bench Press: elbows in\n\nBarbell Bench Press, set 3: last rep slow"
            )
        );
        assert_eq!(a.sets.len(), 8);
        assert!(a.sets[0].warmup && !a.sets[1].warmup);
        let s = &a.sets[1];
        assert_eq!(
            (s.reps, s.load_kg, s.rpe, s.rir),
            (Some(8), Some(60.0), Some(8.0), Some(2.0))
        );
        assert_eq!(
            a.sets[2].rir,
            Some(0.0),
            "taken to failure with no rating: RIR 0"
        );
        assert_eq!(a.sets[3].load_kg, Some(40.0), "a drop is a set");
        assert!(
            (a.sets[4].load_kg.unwrap() - 22.68).abs() < 0.01,
            "lb converted"
        );
        assert_eq!(a.sets[5].reps, Some(10), "each side is a set");
        assert_eq!(a.sets[6].load_kg, None, "bodyweight has no load");
        assert_eq!((a.sets[7].reps, a.sets[7].duration_s), (None, Some(60.0)));

        let b = &w[1];
        let (noon, _) =
            local(NaiveDateTime::parse_from_str("2025-09-03 12:00", "%Y-%m-%d %H:%M").unwrap())
                .unwrap();
        assert_eq!(b.start_utc, noon, "no start time: local noon");
        assert_eq!(b.name, None);
        assert_eq!(b.totals.elapsed_s, Some(SECONDS_PER_SET));
        assert_eq!(b.sets[0].exercise, "-Weird Name", "formula guard dropped");
    }

    #[test]
    fn failure_is_rir_0_only_when_nothing_was_rated() {
        assert_eq!(effort_rir(Some(2.0), None, true), Some(2.0), "logged wins");
        assert_eq!(effort_rir(None, None, true), Some(0.0));
        assert_eq!(effort_rir(None, Some(9.5), true), None, "rated in RPE");
        assert_eq!(effort_rir(None, None, false), None);
        assert_eq!(effort_rir(Some(-1.0), None, false), None);
    }

    #[test]
    fn rejects_other_csv() {
        assert!(!looks_like_csv(b"date,weight\n2025-01-01,80\n"));
        assert!(!looks_like_csv(
            b"Workout DateTime,Exercise,Is Warmup Set?\n"
        ));
        assert!(parse_csv(b"date,weight\n2025-01-01,80\n").is_err());
    }

    /// 2025-07-21T15:00:00Z in milliseconds.
    const T0: i64 = 1_753_110_000_000;

    fn catalogue() -> catalogue::Catalogue {
        catalogue::Catalogue::parse(
            "# test\n0025\tbarbell bench press\n0043\tbarbell full squat\n\
             0293\tdumbbell row\n0464\tfront plank\n2000\ttreadmill run\n9025\t@0025\n",
        )
    }

    fn backup() -> serde_json::Value {
        use serde_json::json;
        let min = |m: i64| T0 + m * 60_000;
        let bench = json!({"id": "0025", "note": "elbows in", "sets": [
            {"w": 40, "r": 8, "done": true, "phase": "warmup"},
            {"w": 60, "r": 8, "done": true, "rpe": 8, "at": min(10)},
            {"w": 62.5, "r": 6, "done": true, "failure": true, "type": "dropset",
             "drops": [{"w": 40, "r": 8}], "note": "last rep slow"},
            {"w": 65, "r": 5},
        ]});
        let row = json!({"id": "0293", "sets": [{"sides": {
            "L": {"w": 20, "r": 10, "done": true},
            "R": {"w": 20, "r": 10, "done": false}}}]});
        let others = [
            json!({"id": "0026", "sets": [{"w": "50", "r": 10, "done": true}]}),
            json!({"id": "9025", "sets": [{"w": 30, "r": 12, "done": true}]}),
            row,
            json!({"id": "cu_grip", "sets": [{"w": 0, "r": 20, "done": true}]}),
            json!({"id": "0464", "sets": [{"sec": 60, "done": true}]}),
            json!({"id": "2000", "sets": [{"min": 20, "speed": 10, "done": true}]}),
            json!({"id": "zz_gone", "sets": [{"w": 5, "r": 5, "done": true}]}),
        ];
        let mut entries = vec![bench];
        entries.extend(others);
        let upper = json!({
            "id": "w1", "d": "2025-07-21", "start": T0, "end": min(60),
            "tz": "Europe/Zurich", "routineIds": ["r_a"], "note": "Good day",
            "entries": entries,
        });
        let legs = json!({
            "id": "w2", "d": "2025-09-03", "name": "Legs",
            "entries": [{"id": "0043", "sets": [
                {"w": 100, "r": 5, "done": true, "warmup": true}]}],
        });
        let undone = json!({"id": "w3", "d": "2025-09-04", "start": min(99_999),
            "entries": [{"id": "0043", "sets": [{"w": 100, "r": 5}]}]});
        let broken = json!({"id": "w4", "d": "2025-09-05", "entries": null});
        json!({
            "_rev": 41, "unit": "kg",
            "customEx": [{"id": "cu_grip", "n": "grip trainer", "bp": "lower arms"}],
            "exMerged": {"0026": {"into": "0025", "_ts": 1}},
            "routines": [{"id": "r_a", "name": "Upper A", "ex": []}],
            "bodyweight": [{"d": "2025-07-21", "w": 80.0}],
            "workouts": [upper, legs, undone, broken, null],
        })
    }

    fn read_backup(state: &serde_json::Value) -> Vec<RawActivity> {
        let bytes = state.to_string();
        activities(from_backup::parse(bytes.as_bytes(), &catalogue()).unwrap()).unwrap()
    }

    #[test]
    fn reads_the_backup() {
        let json = backup().to_string();
        assert!(looks_like_backup(json.as_bytes()));
        assert_eq!(
            crate::detect(json.as_bytes()),
            Some(crate::Format::OpenGymBackup)
        );
        let w = read_backup(&backup());
        assert_eq!(
            w.len(),
            2,
            "workouts with nothing done or no entries are left out"
        );

        let a = &w[0];
        assert_eq!(a.format, SourceFormat::OpenGym);
        assert_eq!(a.start_utc.timestamp_millis(), T0);
        assert_eq!(a.tz_offset_s, Some(2 * 3600), "the workout's own zone");
        assert_eq!(a.name.as_deref(), Some("Upper A"), "the routine's name");
        assert_eq!(a.totals.elapsed_s, Some(3600.0));
        assert_eq!(
            a.notes.as_deref(),
            Some(
                "Good day\n\nBarbell Bench Press, set 3: last rep slow\n\nBarbell Bench Press: elbows in"
            )
        );
        let names: Vec<_> = a.sets.iter().map(|s| s.exercise.as_str()).collect();
        assert_eq!(
            names,
            [
                "Barbell Bench Press",
                "Barbell Bench Press",
                "Barbell Bench Press",
                "Barbell Bench Press",
                "Barbell Bench Press",
                "Barbell Bench Press",
                "Dumbbell Row",
                "grip trainer",
                "Front Plank",
                "Treadmill Run",
                "openGym exercise zz_gone",
            ],
            "merged and alias ids read as their exercise; custom names as typed"
        );
        assert!(a.sets[0].warmup && !a.sets[1].warmup);
        let s = &a.sets[1];
        assert_eq!((s.reps, s.load_kg, s.rpe), (Some(8), Some(60.0), Some(8.0)));
        assert_eq!((a.sets[2].load_kg, a.sets[2].rir), (Some(62.5), Some(0.0)));
        assert_eq!(
            (a.sets[3].reps, a.sets[3].load_kg),
            (Some(8), Some(40.0)),
            "a drop is a set"
        );
        assert_eq!(a.sets[4].load_kg, Some(50.0), "numbers as strings");
        assert_eq!(a.sets[6].load_kg, Some(20.0), "only the done side");
        assert_eq!(a.sets[7].load_kg, None, "bodyweight has no load");
        assert_eq!((a.sets[8].reps, a.sets[8].duration_s), (None, Some(60.0)));
        assert_eq!(
            (a.sets[9].reps, a.sets[9].load_kg, a.sets[9].duration_s),
            (None, None, Some(1200.0)),
            "cardio"
        );

        let b = &w[1];
        let (noon, _) =
            local(NaiveDateTime::parse_from_str("2025-09-03 12:00", "%Y-%m-%d %H:%M").unwrap())
                .unwrap();
        assert_eq!(b.start_utc, noon, "no start time: local noon");
        assert_eq!(b.name.as_deref(), Some("Legs"));
        assert!(b.sets[0].warmup, "the older warm-up flag");
        assert_eq!(b.sets[0].exercise, "Barbell Full Squat");
        assert_eq!(b.totals.elapsed_s, Some(SECONDS_PER_SET));
    }

    #[test]
    fn converts_lb_backups() {
        let mut state = backup();
        state["unit"] = "lb".into();
        let w = read_backup(&state);
        assert!((w[0].sets[1].load_kg.unwrap() - 27.216).abs() < 0.01);
    }

    #[test]
    fn rejects_other_json() {
        assert!(!looks_like_backup(br#"{"history": [], "settings": {}}"#));
        assert!(from_backup::parse(br#"{"customEx": []}"#, &catalogue()).is_err());
        assert!(parse_backup(br#"{"workouts": [], "customEx": []}"#).is_err());
    }
}
