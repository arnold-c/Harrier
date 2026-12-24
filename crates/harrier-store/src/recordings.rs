//! What each activity read from a file recorded, as a hash of the activity
//! as read, so the same session in another file is known, and the sessions
//! the ignore list leaves alone.

use chrono::{DateTime, Utc};
use harrier_core::{ActivityId, AthleteId};
use rusqlite::{Connection, OptionalExtension, params};

use crate::Result;
use crate::activities::Stage;

/// The stages of activities a file's session may already be in: the
/// library, the review list, or hidden in a merge.
fn held() -> String {
    [Stage::Library, Stage::Review, Stage::Merged]
        .map(|s| s.code().to_string())
        .join(", ")
}

/// Saves what activity `id` recorded, as worked out by readers of
/// `reader_version`.
pub fn save(conn: &Connection, id: ActivityId, recording: &str, reader_version: u32) -> Result<()> {
    conn.execute(
        "INSERT INTO activity_recording (activity_id, recording, reader_version)
         VALUES (?1, ?2, ?3)
         ON CONFLICT (activity_id) DO UPDATE SET
           recording = excluded.recording, reader_version = excluded.reader_version",
        params![id, recording, reader_version],
    )?;
    Ok(())
}

/// What activity `id` recorded, if known.
pub fn get(conn: &Connection, id: ActivityId) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT recording FROM activity_recording WHERE activity_id = ?1",
            [id],
            |r| r.get(0),
        )
        .optional()?)
}

/// Leaves the session that recorded `recording` alone in any file, as the
/// ignore list's entry for `file_hash` (which must exist) says.
pub fn ignore(
    conn: &Connection,
    athlete: AthleteId,
    recording: &str,
    file_hash: &str,
) -> Result<()> {
    conn.execute(
        "INSERT INTO ignored_recording (athlete_id, recording, file_hash) VALUES (?1, ?2, ?3)
         ON CONFLICT (athlete_id, recording) DO UPDATE SET file_hash = excluded.file_hash",
        params![athlete, recording, file_hash],
    )?;
    Ok(())
}

/// Whether the session that recorded `recording` is left alone.
pub fn is_ignored(conn: &Connection, athlete: AthleteId, recording: &str) -> Result<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM ignored_recording WHERE athlete_id = ?1 AND recording = ?2",
            params![athlete, recording],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// An activity in the library, the review list or a merge that recorded
/// `recording`, if any.
pub fn find(conn: &Connection, athlete: AthleteId, recording: &str) -> Result<Option<ActivityId>> {
    Ok(conn
        .query_row(
            &format!(
                "SELECT a.id FROM activity_recording r JOIN activity a ON a.id = r.activity_id
                 WHERE a.athlete_id = ?1 AND r.recording = ?2 AND a.staged IN ({})
                 ORDER BY a.id LIMIT 1",
                held()
            ),
            params![athlete, recording],
            |r| r.get(0),
        )
        .optional()?)
}

/// An activity read from a file whose recording is not yet known, with
/// its file's hash and where the file was.
#[derive(Debug, Clone, PartialEq)]
pub struct Unrecorded {
    pub id: ActivityId,
    pub file_hash: String,
    pub source_path: Option<String>,
}

/// Activities read from a file, starting at `start` (to the second), whose
/// recording is not known as readers of `reader_version` see it: those
/// imported before recordings were kept, or worked out by older readers.
pub fn unrecorded_at(
    conn: &Connection,
    athlete: AthleteId,
    start: DateTime<Utc>,
    reader_version: u32,
) -> Result<Vec<Unrecorded>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT a.id, a.file_hash, a.source_path FROM activity a
         WHERE a.athlete_id = ?1 AND a.start_utc = ?2 AND a.file_hash IS NOT NULL
           AND a.staged IN ({})
           AND NOT EXISTS (SELECT 1 FROM activity_recording r
                           WHERE r.activity_id = a.id AND r.reader_version >= ?3)",
        held()
    ))?;
    let rows = stmt.query_map(params![athlete, start.timestamp(), reader_version], |r| {
        Ok(Unrecorded {
            id: r.get(0)?,
            file_hash: r.get(1)?,
            source_path: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}
