//! openGym exports. Each workout becomes one strength activity.
//!
//! openGym (github.com/DuarteSantos8/openGym) logs times on the phone's
//! clock: where an export gives no zone, times are read in this computer's
//! zone, and a workout with no start time starts at local noon on its day.

mod from_csv;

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lifting::SECONDS_PER_SET;
    use chrono::NaiveDateTime;
    use harrier_core::Sport;

    const CSV: &str = "\u{feff}date,start_time,end_time,workout,workout_note,exercise,exercise_id,body_part,superset_id,set,set_type,side,weight,unit,reps,rpe,rir,distance_km,seconds,incline,resistance_level,note,set_note,tempo,bands,set_color,rep_hold_sec\r
2025-07-21,2025-07-21 17:00,2025-07-21 18:00,Upper A,Good day,Barbell Bench Press,0025,chest,,1,warmup,,40,kg,8,,,,,,,elbows in,,,,,\r
2025-07-21,2025-07-21 17:00,2025-07-21 18:00,Upper A,Good day,Barbell Bench Press,0025,chest,,2,normal,,60,kg,8,8,2,,,,,,,,,,\r
2025-07-21,2025-07-21 17:00,2025-07-21 18:00,Upper A,Good day,Barbell Bench Press,0025,chest,,3,failure,,62.5,kg,6,,0,,,,,,last rep slow,,,,\r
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
        assert_eq!(a.sets[2].rir, Some(0.0), "taken to failure");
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
    fn rejects_other_csv() {
        assert!(!looks_like_csv(b"date,weight\n2025-01-01,80\n"));
        assert!(!looks_like_csv(
            b"Workout DateTime,Exercise,Is Warmup Set?\n"
        ));
        assert!(parse_csv(b"date,weight\n2025-01-01,80\n").is_err());
    }
}
