//! Files the auto-import leaves alone, by the hash of the whole file.

use chrono::{DateTime, Utc};
use harrier_core::AthleteId;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use specta::Type;

// Not `use crate::Result`: `string_enum!` names the std `Result`.
type StoreResult<T> = crate::Result<T>;

/// Why the auto-import does not offer a file again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum IgnoreReason {
    /// The user skipped it for good.
    Skipped,
    /// Its activity was merged into another.
    Merged,
    /// Its activity was imported and later deleted.
    Deleted,
    /// It holds no activity Harrier can read. A file still being written
    /// has other contents, so it is read again once complete.
    Unreadable,
}

harrier_core::string_enum!(IgnoreReason, "ignore reason", {
    Skipped => "skipped",
    Merged => "merged",
    Deleted => "deleted",
    Unreadable => "unreadable",
});

/// A file the auto-import leaves alone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct IgnoredFile {
    pub file_hash: String,
    /// Where the file was when it was ignored.
    pub path: Option<String>,
    pub reason: IgnoreReason,
    pub at: DateTime<Utc>,
}

/// Adds a file to the list, or updates its path and reason.
pub fn ignore(
    conn: &Connection,
    athlete: AthleteId,
    file_hash: &str,
    path: Option<&str>,
    reason: IgnoreReason,
) -> StoreResult<()> {
    conn.execute(
        "INSERT INTO import_ignore (athlete_id, file_hash, path, reason, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (athlete_id, file_hash) DO UPDATE SET
           path = COALESCE(excluded.path, path), reason = excluded.reason,
           created_at = excluded.created_at",
        params![
            athlete,
            file_hash,
            path,
            reason.as_str(),
            Utc::now().timestamp()
        ],
    )?;
    Ok(())
}

pub fn is_ignored(conn: &Connection, athlete: AthleteId, file_hash: &str) -> StoreResult<bool> {
    Ok(conn
        .query_row(
            "SELECT 1 FROM import_ignore WHERE athlete_id = ?1 AND file_hash = ?2",
            params![athlete, file_hash],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// The list, most recent first.
pub fn ignored(conn: &Connection, athlete: AthleteId) -> StoreResult<Vec<IgnoredFile>> {
    let mut stmt = conn.prepare(
        "SELECT file_hash, path, reason, created_at FROM import_ignore
         WHERE athlete_id = ?1 ORDER BY created_at DESC, file_hash",
    )?;
    let rows = stmt.query_map([athlete], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, i64>(3)?,
        ))
    })?;
    rows.map(|row| {
        let (file_hash, path, reason, at) = row?;
        Ok(IgnoredFile {
            file_hash,
            path,
            reason: reason.parse()?,
            at: DateTime::from_timestamp(at, 0).unwrap_or_default(),
        })
    })
    .collect()
}

/// Lets the auto-import offer the file again.
pub fn unignore(conn: &Connection, athlete: AthleteId, file_hash: &str) -> StoreResult<()> {
    conn.execute(
        "DELETE FROM import_ignore WHERE athlete_id = ?1 AND file_hash = ?2",
        params![athlete, file_hash],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ignores_files_until_allowed_again() {
        let conn = crate::open_in_memory().unwrap();
        assert!(!is_ignored(&conn, 1, "abc").unwrap());
        ignore(&conn, 1, "abc", Some("/in/a.fit"), IgnoreReason::Skipped).unwrap();
        assert!(is_ignored(&conn, 1, "abc").unwrap());
        // Ignoring again keeps the known path and takes the new reason.
        ignore(&conn, 1, "abc", None, IgnoreReason::Merged).unwrap();
        let list = ignored(&conn, 1).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].path.as_deref(), Some("/in/a.fit"));
        assert_eq!(list[0].reason, IgnoreReason::Merged);
        unignore(&conn, 1, "abc").unwrap();
        assert!(!is_ignored(&conn, 1, "abc").unwrap());
    }
}
