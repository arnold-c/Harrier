//! Repository for planned workouts (`027_planned_workouts.sql`).

use chrono::{NaiveDate, NaiveTime, Utc};
use harrier_core::{ActivityId, AthleteId};
use harrier_workout::{PlannedSource, PlannedStatus, PlannedWorkout, Workout};
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::{Result, StoreError};

const COLUMNS: &str = "id, date, time, workout_id, workout_version, own_json, volume_scale,
     intensity_scale, notes, status, activity_id, source, plan_id, taper_scale";

fn status_str(s: PlannedStatus) -> &'static str {
    match s {
        PlannedStatus::Planned => "planned",
        PlannedStatus::Skipped => "skipped",
    }
}

fn source_str(s: PlannedSource) -> &'static str {
    match s {
        PlannedSource::Manual => "manual",
        PlannedSource::Plan => "plan",
        PlannedSource::Solver => "solver",
    }
}

fn invalid(what: &str, v: &str) -> StoreError {
    StoreError::Invalid(format!("unknown planned workout {what} {v}"))
}

struct Raw {
    id: i64,
    date: String,
    time: Option<String>,
    workout_id: Option<String>,
    workout_version: Option<u32>,
    own: Option<String>,
    volume_scale: f64,
    intensity_scale: f64,
    notes: String,
    status: String,
    activity_id: Option<i64>,
    source: String,
    plan_id: Option<i64>,
    taper_scale: f64,
}

fn from_row(r: &Row) -> rusqlite::Result<Raw> {
    Ok(Raw {
        id: r.get(0)?,
        date: r.get(1)?,
        time: r.get(2)?,
        workout_id: r.get(3)?,
        workout_version: r.get(4)?,
        own: r.get(5)?,
        volume_scale: r.get(6)?,
        intensity_scale: r.get(7)?,
        notes: r.get(8)?,
        status: r.get(9)?,
        activity_id: r.get(10)?,
        source: r.get(11)?,
        plan_id: r.get(12)?,
        taper_scale: r.get(13)?,
    })
}

fn to_planned(r: Raw) -> Result<PlannedWorkout> {
    Ok(PlannedWorkout {
        id: Some(r.id),
        date: NaiveDate::parse_from_str(&r.date, "%Y-%m-%d")
            .map_err(|_| StoreError::Invalid(format!("bad date {}", r.date)))?,
        time: r
            .time
            .as_deref()
            .map(|t| NaiveTime::parse_from_str(t, "%H:%M:%S"))
            .transpose()
            .map_err(|e| StoreError::Invalid(e.to_string()))?,
        workout_id: r.workout_id,
        workout_version: r.workout_version,
        own: r
            .own
            .as_deref()
            .map(serde_json::from_str::<Workout>)
            .transpose()?,
        volume_scale: r.volume_scale,
        intensity_scale: r.intensity_scale,
        taper_scale: r.taper_scale,
        notes: r.notes,
        status: match r.status.as_str() {
            "planned" => PlannedStatus::Planned,
            "skipped" => PlannedStatus::Skipped,
            s => return Err(invalid("status", s)),
        },
        activity_id: r.activity_id,
        source: match r.source.as_str() {
            "manual" => PlannedSource::Manual,
            "plan" => PlannedSource::Plan,
            "solver" => PlannedSource::Solver,
            s => return Err(invalid("source", s)),
        },
        plan_id: r.plan_id,
    })
}

fn time_text(t: Option<NaiveTime>) -> Option<String> {
    t.map(|t| t.format("%H:%M:%S").to_string())
}

/// Planned workouts dated `from` to `to` (inclusive, either open), by date
/// and time.
pub fn list(
    conn: &Connection,
    athlete: AthleteId,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
) -> Result<Vec<PlannedWorkout>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM planned_workout
         WHERE athlete_id = ?1 AND (?2 IS NULL OR date >= ?2) AND (?3 IS NULL OR date <= ?3)
         ORDER BY date, time IS NULL, time, id"
    ))?;
    let rows = stmt
        .query_map(
            params![
                athlete,
                from.map(|d| d.to_string()),
                to.map(|d| d.to_string())
            ],
            from_row,
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter().map(to_planned).collect()
}

/// Planned workouts that follow library workout `workout_id`.
pub fn linked_to(
    conn: &Connection,
    athlete: AthleteId,
    workout_id: &str,
) -> Result<Vec<PlannedWorkout>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM planned_workout
         WHERE athlete_id = ?1 AND workout_id = ?2 AND own_json IS NULL ORDER BY date, id"
    ))?;
    let rows = stmt
        .query_map(params![athlete, workout_id], from_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter().map(to_planned).collect()
}

/// The planned workout activity `activity` did, if any.
pub fn for_activity(
    conn: &Connection,
    athlete: AthleteId,
    activity: ActivityId,
) -> Result<Option<PlannedWorkout>> {
    conn.query_row(
        &format!(
            "SELECT {COLUMNS} FROM planned_workout WHERE athlete_id = ?1 AND activity_id = ?2"
        ),
        params![athlete, activity],
        from_row,
    )
    .optional()?
    .map(to_planned)
    .transpose()
}

/// Planned workouts done by an activity, dated `from` on.
pub fn matched_since(
    conn: &Connection,
    athlete: AthleteId,
    from: NaiveDate,
) -> Result<Vec<PlannedWorkout>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM planned_workout
         WHERE athlete_id = ?1 AND activity_id IS NOT NULL AND date >= ?2 ORDER BY date, id"
    ))?;
    let rows = stmt
        .query_map(params![athlete, from.to_string()], from_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter().map(to_planned).collect()
}

/// The planned workouts plan `plan` placed.
pub fn for_plan(conn: &Connection, athlete: AthleteId, plan: i64) -> Result<Vec<PlannedWorkout>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM planned_workout WHERE athlete_id = ?1 AND plan_id = ?2 ORDER BY date, id"
    ))?;
    let rows = stmt
        .query_map(params![athlete, plan], from_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter().map(to_planned).collect()
}

/// Records which activity did planned workout `id` (or none).
pub fn set_activity(
    conn: &Connection,
    athlete: AthleteId,
    id: i64,
    activity: Option<ActivityId>,
) -> Result<()> {
    conn.execute(
        "UPDATE planned_workout SET activity_id = ?3 WHERE athlete_id = ?1 AND id = ?2",
        params![athlete, id, activity],
    )?;
    Ok(())
}

pub fn get(conn: &Connection, athlete: AthleteId, id: i64) -> Result<Option<PlannedWorkout>> {
    conn.query_row(
        &format!("SELECT {COLUMNS} FROM planned_workout WHERE athlete_id = ?1 AND id = ?2"),
        params![athlete, id],
        from_row,
    )
    .optional()?
    .map(to_planned)
    .transpose()
}

/// Adds or replaces a planned workout and returns it as stored.
pub fn upsert(conn: &Connection, athlete: AthleteId, p: &PlannedWorkout) -> Result<PlannedWorkout> {
    let own = p.own.as_ref().map(serde_json::to_string).transpose()?;
    let id = match p.id {
        Some(id) => {
            let n = conn.execute(
                "UPDATE planned_workout SET date = ?3, time = ?4, workout_id = ?5, workout_version = ?6,
                        own_json = ?7, volume_scale = ?8, intensity_scale = ?9, notes = ?10, status = ?11,
                        activity_id = ?12, source = ?13, plan_id = ?14, taper_scale = ?15
                 WHERE athlete_id = ?1 AND id = ?2",
                params![
                    athlete,
                    id,
                    p.date.to_string(),
                    time_text(p.time),
                    p.workout_id,
                    p.workout_version,
                    own,
                    p.volume_scale,
                    p.intensity_scale,
                    p.notes,
                    status_str(p.status),
                    p.activity_id,
                    source_str(p.source),
                    p.plan_id,
                    p.taper_scale,
                ],
            )?;
            if n == 0 {
                return Err(StoreError::NotFound(format!("planned workout {id}")));
            }
            id
        }
        None => {
            conn.execute(
                "INSERT INTO planned_workout (athlete_id, date, time, workout_id, workout_version, own_json,
                        volume_scale, intensity_scale, notes, status, activity_id, source, plan_id, created_at,
                        taper_scale)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
                params![
                    athlete,
                    p.date.to_string(),
                    time_text(p.time),
                    p.workout_id,
                    p.workout_version,
                    own,
                    p.volume_scale,
                    p.intensity_scale,
                    p.notes,
                    status_str(p.status),
                    p.activity_id,
                    source_str(p.source),
                    p.plan_id,
                    Utc::now().timestamp(),
                    p.taper_scale,
                ],
            )?;
            conn.last_insert_rowid()
        }
    };
    get(conn, athlete, id)?.ok_or_else(|| StoreError::NotFound(format!("planned workout {id}")))
}

pub fn delete(conn: &Connection, athlete: AthleteId, id: i64) -> Result<()> {
    conn.execute(
        "DELETE FROM planned_workout WHERE athlete_id = ?1 AND id = ?2",
        params![athlete, id],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use harrier_workout::builtin_workout;

    fn d(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 5, day).unwrap()
    }

    #[test]
    fn stores_linked_and_own_planned_workouts() {
        let conn = crate::open_in_memory().unwrap();
        let lib = builtin_workout("builtin:bike-vo2-5x4").unwrap();
        let mut linked = PlannedWorkout::linked(d(3), &lib.id, 1);
        linked.time = NaiveTime::from_hms_opt(6, 30, 0);
        linked.volume_scale = 1.1;
        let a = upsert(&conn, 1, &linked).unwrap();
        let b = upsert(&conn, 1, &PlannedWorkout::own(d(2), lib.workout.clone())).unwrap();
        assert_eq!(a.time, linked.time);
        assert_eq!(a.volume_scale, 1.1);
        assert_eq!(b.own.as_ref(), Some(&lib.workout));

        let all = list(&conn, 1, Some(d(1)), Some(d(4))).unwrap();
        assert_eq!(
            all.iter().map(|p| p.id).collect::<Vec<_>>(),
            vec![b.id, a.id]
        );
        assert_eq!(linked_to(&conn, 1, &lib.id).unwrap().len(), 1);

        let mut moved = a.clone();
        moved.date = d(5);
        moved.status = PlannedStatus::Skipped;
        let moved = upsert(&conn, 1, &moved).unwrap();
        assert_eq!((moved.date, moved.status), (d(5), PlannedStatus::Skipped));
        delete(&conn, 1, b.id.unwrap()).unwrap();
        assert_eq!(list(&conn, 1, None, None).unwrap().len(), 1);
    }
}
