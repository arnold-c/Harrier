//! Repository for custom library workouts (`026_workouts.sql`).

use chrono::Utc;
use harrier_core::AthleteId;
use harrier_workout::{LibraryWorkout, Workout};
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::{Result, StoreError};

const COLUMNS: &str = "id, version, derived_from, tags_json, workout_json, variant_of, variant";

struct Raw {
    id: i64,
    version: u32,
    derived_from: Option<String>,
    tags: String,
    workout: String,
    variant_of: Option<String>,
    variant: Option<String>,
}

fn from_row(r: &Row) -> rusqlite::Result<Raw> {
    Ok(Raw {
        id: r.get(0)?,
        version: r.get(1)?,
        derived_from: r.get(2)?,
        tags: r.get(3)?,
        workout: r.get(4)?,
        variant_of: r.get(5)?,
        variant: r.get(6)?,
    })
}

fn to_workout(r: Raw) -> Result<LibraryWorkout> {
    Ok(LibraryWorkout {
        id: r.id.to_string(),
        version: r.version,
        builtin: false,
        derived_from: r.derived_from,
        tags: serde_json::from_str(&r.tags)?,
        variant_of: r.variant_of,
        variant: r.variant,
        workout: serde_json::from_str::<Workout>(&r.workout)?,
    })
}

/// Custom workouts, by sport then name; archived ones only when asked.
pub fn list(conn: &Connection, athlete: AthleteId, archived: bool) -> Result<Vec<LibraryWorkout>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM workout WHERE athlete_id = ?1 AND (?2 OR archived = 0)
         ORDER BY sport, name COLLATE NOCASE"
    ))?;
    let rows = stmt
        .query_map(params![athlete, archived], from_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter().map(to_workout).collect()
}

/// One custom workout, archived or not.
pub fn get(conn: &Connection, athlete: AthleteId, id: i64) -> Result<Option<LibraryWorkout>> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM workout WHERE athlete_id = ?1 AND id = ?2"),
        params![athlete, id],
        from_row,
    )
    .optional()?
    .map(to_workout)
    .transpose()
}

/// Adds a workout at version 1 and returns it as saved.
pub fn insert(conn: &Connection, athlete: AthleteId, w: &LibraryWorkout) -> Result<LibraryWorkout> {
    conn.execute(
        "INSERT INTO workout (athlete_id, name, sport, version, derived_from, tags_json, workout_json, updated_at,
                              variant_of, variant)
         VALUES (?1, ?2, ?3, 1, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            athlete,
            w.workout.name,
            w.workout.sport.as_str(),
            w.derived_from,
            serde_json::to_string(&w.tags)?,
            serde_json::to_string(&w.workout)?,
            Utc::now().timestamp(),
            w.variant_of,
            w.variant,
        ],
    )?;
    let id = conn.last_insert_rowid();
    get(conn, athlete, id)?.ok_or_else(|| StoreError::NotFound(format!("workout {id}")))
}

/// Replaces a workout's content, bumping its version, and returns it.
pub fn update(
    conn: &Connection,
    athlete: AthleteId,
    id: i64,
    w: &LibraryWorkout,
) -> Result<LibraryWorkout> {
    let n = conn.execute(
        "UPDATE workout SET name = ?3, sport = ?4, version = version + 1, tags_json = ?5,
                workout_json = ?6, archived = 0, updated_at = ?7, variant_of = ?8, variant = ?9
         WHERE athlete_id = ?1 AND id = ?2",
        params![
            athlete,
            id,
            w.workout.name,
            w.workout.sport.as_str(),
            serde_json::to_string(&w.tags)?,
            serde_json::to_string(&w.workout)?,
            Utc::now().timestamp(),
            w.variant_of,
            w.variant,
        ],
    )?;
    if n == 0 {
        return Err(StoreError::NotFound(format!("workout {id}")));
    }
    get(conn, athlete, id)?.ok_or_else(|| StoreError::NotFound(format!("workout {id}")))
}

/// Takes a workout out of the library; links to it keep working.
pub fn archive(conn: &Connection, athlete: AthleteId, id: i64) -> Result<()> {
    conn.execute(
        "UPDATE workout SET archived = 1 WHERE athlete_id = ?1 AND id = ?2",
        params![athlete, id],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use harrier_workout::builtin_workout;
    use harrier_workout::library::duplicate;

    #[test]
    fn saves_bumps_versions_and_archives() {
        let conn = crate::open_in_memory().unwrap();
        let copy = duplicate(&builtin_workout("builtin:bike-vo2-5x4").unwrap());
        let saved = insert(&conn, 1, &copy).unwrap();
        assert_eq!(saved.version, 1);
        assert_eq!(saved.derived_from.as_deref(), Some("builtin:bike-vo2-5x4"));
        assert_eq!(saved.workout, copy.workout);

        let id: i64 = saved.id.parse().unwrap();
        let mut edited = saved.clone();
        edited.workout.name = "VO2 6×4".into();
        let again = update(&conn, 1, id, &edited).unwrap();
        assert_eq!((again.version, again.workout.name.as_str()), (2, "VO2 6×4"));

        archive(&conn, 1, id).unwrap();
        assert!(list(&conn, 1, false).unwrap().is_empty());
        assert_eq!(list(&conn, 1, true).unwrap().len(), 1);
        assert!(
            get(&conn, 1, id).unwrap().is_some(),
            "archived stays readable"
        );
    }
}
