//! What merged activities were built from: the plan each was built with,
//! and the activities merged into it, kept hidden while the merge stands
//! so it can be undone.

use harrier_core::ActivityId;
use rusqlite::{Connection, OptionalExtension, params};

use crate::Result;
use crate::activities::Stage;

/// An activity merged into another, with the stage it had before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MergedPart {
    pub part: ActivityId,
    pub prior: Stage,
}

/// Saves the plan `activity` was built with, as JSON, replacing any.
pub fn save_plan(conn: &Connection, activity: ActivityId, plan_json: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO merge_plan (activity_id, plan_json) VALUES (?1, ?2)
         ON CONFLICT (activity_id) DO UPDATE SET plan_json = excluded.plan_json",
        params![activity, plan_json],
    )?;
    Ok(())
}

/// The plan `activity` was built with, as JSON, if it is a merge.
pub fn plan(conn: &Connection, activity: ActivityId) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT plan_json FROM merge_plan WHERE activity_id = ?1",
            [activity],
            |r| r.get(0),
        )
        .optional()?)
}

/// Saves why `activity` was merged automatically, as JSON (see
/// `imports::MatchVerdict`). Its plan must be saved first.
pub fn save_verdict(conn: &Connection, activity: ActivityId, verdict_json: &str) -> Result<()> {
    conn.execute(
        "UPDATE merge_plan SET verdict_json = ?2 WHERE activity_id = ?1",
        params![activity, verdict_json],
    )?;
    Ok(())
}

/// Why `activity` was merged automatically, as JSON, if it was.
pub fn verdict(conn: &Connection, activity: ActivityId) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT verdict_json FROM merge_plan WHERE activity_id = ?1",
            [activity],
            |r| r.get(0),
        )
        .optional()?
        .flatten())
}

/// Records the activities merged into `activity`, in plan order.
pub fn add_parts(conn: &Connection, activity: ActivityId, parts: &[MergedPart]) -> Result<()> {
    let mut stmt = conn.prepare(
        "INSERT OR REPLACE INTO merge_part (activity_id, part_id, position, prior_stage)
         VALUES (?1, ?2, ?3, ?4)",
    )?;
    for (i, p) in parts.iter().enumerate() {
        stmt.execute(params![activity, p.part, i as i64, p.prior.code()])?;
    }
    Ok(())
}

/// The activities merged into `activity` and still kept, in plan order.
pub fn parts(conn: &Connection, activity: ActivityId) -> Result<Vec<MergedPart>> {
    let mut stmt = conn.prepare(
        "SELECT part_id, prior_stage FROM merge_part WHERE activity_id = ?1 ORDER BY position",
    )?;
    let rows = stmt.query_map([activity], |r| Ok((r.get(0)?, r.get::<_, i64>(1)?)))?;
    rows.map(|row| {
        let (part, code) = row?;
        Ok(MergedPart {
            part,
            prior: Stage::from_code(code)?,
        })
    })
    .collect()
}

/// The activity `part` was merged into, if it is kept for a merge.
pub fn merged_into(conn: &Connection, part: ActivityId) -> Result<Option<ActivityId>> {
    Ok(conn
        .query_row(
            "SELECT activity_id FROM merge_part WHERE part_id = ?1",
            [part],
            |r| r.get(0),
        )
        .optional()?)
}

/// Forgets the activities merged into `activity`, leaving them as they are.
pub fn forget_parts(conn: &Connection, activity: ActivityId) -> Result<()> {
    conn.execute("DELETE FROM merge_part WHERE activity_id = ?1", [activity])?;
    Ok(())
}
