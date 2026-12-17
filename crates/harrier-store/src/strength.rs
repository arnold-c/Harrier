//! Exercises and strength sets.

use chrono::NaiveDate;
use harrier_core::strength::{Exercise, StrengthSet, slug};
use harrier_core::{ActivityId, AthleteId, RawSet};
use rusqlite::{Connection, OptionalExtension, params};

use crate::{Result, StoreError};

pub fn exercises(conn: &Connection) -> Result<Vec<Exercise>> {
    let mut stmt =
        conn.prepare("SELECT id, key, name, aliases_json, primary_muscles_json, equipment FROM exercise ORDER BY name")?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, Option<String>>(5)?,
        ))
    })?;
    rows.map(|row| {
        let (id, key, name, aliases, muscles, equipment) = row?;
        Ok(Exercise {
            id: Some(id),
            key,
            name,
            aliases: serde_json::from_str(&aliases)?,
            primary_muscles: serde_json::from_str(&muscles)?,
            equipment,
        })
    })
    .collect()
}

pub fn upsert_exercise(conn: &Connection, e: &Exercise) -> Result<i64> {
    let aliases = serde_json::to_string(&e.aliases)?;
    let muscles = serde_json::to_string(&e.primary_muscles)?;
    match e.id {
        Some(id) => {
            conn.execute(
                "UPDATE exercise SET key = ?2, name = ?3, aliases_json = ?4, primary_muscles_json = ?5, equipment = ?6
                 WHERE id = ?1",
                params![id, e.key, e.name, aliases, muscles, e.equipment],
            )?;
            Ok(id)
        }
        None => {
            conn.execute(
                "INSERT INTO exercise (key, name, aliases_json, primary_muscles_json, equipment)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![e.key, e.name, aliases, muscles, e.equipment],
            )?;
            Ok(conn.last_insert_rowid())
        }
    }
}

/// The id of the exercise matching `name` by key, name or alias (ignoring
/// case and punctuation), creating a new exercise when none does.
pub fn resolve_exercise(conn: &Connection, name: &str) -> Result<i64> {
    let wanted = slug(name);
    if let Some(e) = exercises(conn)?.into_iter().find(|e| {
        e.key == wanted || slug(&e.name) == wanted || e.aliases.iter().any(|a| slug(a) == wanted)
    }) {
        return Ok(e.id.expect("stored exercise has an id"));
    }
    if let Some(id) = conn
        .query_row("SELECT id FROM exercise WHERE key = ?1", [&wanted], |r| {
            r.get(0)
        })
        .optional()?
    {
        return Ok(id);
    }
    upsert_exercise(
        conn,
        &Exercise {
            id: None,
            key: wanted,
            name: name.trim().to_string(),
            aliases: vec![],
            primary_muscles: vec![],
            equipment: None,
        },
    )
}

/// Replaces an activity's sets, resolving exercise names.
pub fn save_sets(conn: &Connection, activity: ActivityId, sets: &[RawSet]) -> Result<()> {
    conn.execute(
        "DELETE FROM strength_set WHERE activity_id = ?1",
        [activity],
    )?;
    for (i, s) in sets.iter().enumerate() {
        let exercise = resolve_exercise(conn, &s.exercise)?;
        conn.execute(
            "INSERT INTO strength_set (activity_id, exercise_id, set_idx, reps, load_kg, rpe, rir, warmup, duration_s)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![activity, exercise, i as u32, s.reps, s.load_kg, s.rpe, s.rir, s.warmup, s.duration_s],
        )?;
    }
    Ok(())
}

/// Fills set `set_idx`'s RPE and RIR where they are missing; returns
/// whether anything was filled.
pub fn fill_set_effort(
    conn: &Connection,
    activity: ActivityId,
    set_idx: u32,
    rpe: Option<f64>,
    rir: Option<f64>,
) -> Result<bool> {
    let n = conn.execute(
        "UPDATE strength_set SET rpe = COALESCE(rpe, ?3), rir = COALESCE(rir, ?4)
         WHERE activity_id = ?1 AND set_idx = ?2
           AND ((rpe IS NULL AND ?3 IS NOT NULL) OR (rir IS NULL AND ?4 IS NOT NULL))",
        params![activity, set_idx, rpe, rir],
    )?;
    Ok(n > 0)
}

const SET_COLUMNS: &str =
    "s.activity_id, e.key, e.name, s.set_idx, s.reps, s.load_kg, s.rpe, s.rir, s.warmup,
    s.duration_s";

fn set_from_row(r: &rusqlite::Row) -> rusqlite::Result<StrengthSet> {
    Ok(StrengthSet {
        activity_id: r.get(0)?,
        exercise_key: r.get(1)?,
        exercise_name: r.get(2)?,
        set_idx: r.get(3)?,
        reps: r.get(4)?,
        load_kg: r.get(5)?,
        rpe: r.get(6)?,
        rir: r.get(7)?,
        warmup: r.get(8)?,
        duration_s: r.get(9)?,
    })
}

pub fn sets(conn: &Connection, activity: ActivityId) -> Result<Vec<StrengthSet>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {SET_COLUMNS} FROM strength_set s JOIN exercise e ON e.id = s.exercise_id
         WHERE s.activity_id = ?1 ORDER BY s.set_idx"
    ))?;
    let rows = stmt.query_map([activity], set_from_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Sets of one exercise (all when `None`) in a date range, with each
/// activity's date, oldest first.
pub fn sets_in_range(
    conn: &Connection,
    athlete: AthleteId,
    exercise_key: Option<&str>,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
) -> Result<Vec<(NaiveDate, StrengthSet)>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {SET_COLUMNS}, a.local_date FROM strength_set s
         JOIN exercise e ON e.id = s.exercise_id JOIN activity a ON a.id = s.activity_id
         WHERE a.athlete_id = ?1 AND a.staged = 0 AND (?2 IS NULL OR e.key = ?2)
           AND a.local_date >= ?3 AND a.local_date <= ?4
         ORDER BY a.start_utc, s.set_idx"
    ))?;
    let from = from.map_or("0000-01-01".to_string(), |d| d.to_string());
    let to = to.map_or("9999-12-31".to_string(), |d| d.to_string());
    let rows = stmt.query_map(params![athlete, exercise_key, from, to], |r| {
        Ok((r.get::<_, String>(10)?, set_from_row(r)?))
    })?;
    rows.map(|row| {
        let (d, s) = row?;
        Ok((
            d.parse()
                .map_err(|_| StoreError::Codec(format!("bad date {d}")))?,
            s,
        ))
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activities;
    use chrono::{TimeZone, Utc};
    use harrier_core::Sport;

    #[test]
    fn resolves_aliases_and_creates_unknown_exercises() {
        let conn = crate::open_in_memory().unwrap();
        let squat = resolve_exercise(&conn, "Squat (Barbell)").unwrap();
        assert_eq!(resolve_exercise(&conn, "back squat").unwrap(), squat);
        let new = resolve_exercise(&conn, "Zercher Squat").unwrap();
        assert_ne!(new, squat);
        assert_eq!(resolve_exercise(&conn, "zercher-squat").unwrap(), new);
    }

    #[test]
    fn saves_and_queries_sets() {
        let conn = crate::open_in_memory().unwrap();
        let start = Utc.with_ymd_and_hms(2025, 3, 1, 17, 0, 0).unwrap();
        let id =
            activities::insert(&conn, &activities::tests::sample(start, Sport::Strength)).unwrap();
        let set = |exercise: &str, load| RawSet {
            exercise: exercise.into(),
            reps: Some(5),
            load_kg: Some(load),
            ..Default::default()
        };
        save_sets(&conn, id, &[set("Squat", 100.0), set("Bench", 80.0)]).unwrap();
        let stored = sets(&conn, id).unwrap();
        assert_eq!(stored[0].exercise_key, "back-squat");
        assert_eq!(stored[1].exercise_name, "Bench press");
        assert_eq!(stored[0].to_raw().exercise, "back-squat");
        let squats = sets_in_range(&conn, 1, Some("back-squat"), None, None).unwrap();
        assert_eq!(squats.len(), 1);
        assert_eq!(squats[0].0, NaiveDate::from_ymd_opt(2025, 3, 1).unwrap());
    }
}
