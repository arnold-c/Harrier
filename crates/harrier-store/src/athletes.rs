//! The library's athletes: listing, adding, renaming and removing them,
//! and which was used most recently. Their details are in
//! [`crate::profile`]; removing one removes everything that is theirs, by
//! the foreign keys.

use harrier_core::AthleteId;
use rusqlite::{Connection, OptionalExtension, params};

use crate::{Result, StoreError};

/// Every athlete's id and name, by name.
pub fn list(conn: &Connection) -> Result<Vec<(AthleteId, String)>> {
    let mut stmt = conn.prepare("SELECT id, name FROM athlete ORDER BY name COLLATE NOCASE, id")?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Adds an athlete. Returns their id.
pub fn create(conn: &Connection, name: &str) -> Result<AthleteId> {
    conn.execute("INSERT INTO athlete (name) VALUES (?1)", [name])?;
    Ok(conn.last_insert_rowid())
}

pub fn rename(conn: &Connection, id: AthleteId, name: &str) -> Result<()> {
    match conn.execute(
        "UPDATE athlete SET name = ?2 WHERE id = ?1",
        params![id, name],
    )? {
        0 => Err(StoreError::NotFound(format!("athlete {id}"))),
        _ => Ok(()),
    }
}

/// Removes an athlete and everything that is theirs.
pub fn delete(conn: &Connection, id: AthleteId) -> Result<()> {
    match conn.execute("DELETE FROM athlete WHERE id = ?1", [id])? {
        0 => Err(StoreError::NotFound(format!("athlete {id}"))),
        _ => Ok(()),
    }
}

pub fn exists(conn: &Connection, id: AthleteId) -> Result<bool> {
    Ok(conn
        .query_row("SELECT 1 FROM athlete WHERE id = ?1", [id], |_| Ok(()))
        .optional()?
        .is_some())
}

/// Records that the athlete was used at `at` (Unix milliseconds), or just
/// after the last athlete used if that is later, so the athlete used last
/// is always the most recent.
pub fn touch(conn: &Connection, id: AthleteId, at: i64) -> Result<()> {
    conn.execute(
        "UPDATE athlete SET last_used_at =
           MAX(?2, (SELECT COALESCE(MAX(last_used_at), 0) + 1 FROM athlete))
         WHERE id = ?1",
        params![id, at],
    )?;
    Ok(())
}

/// The athlete used most recently; the first added when none has been.
pub fn most_recent(conn: &Connection) -> Result<Option<AthleteId>> {
    Ok(conn
        .query_row(
            "SELECT id FROM athlete ORDER BY last_used_at DESC NULLS LAST, id LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DEFAULT_ATHLETE;

    #[test]
    fn athletes_are_added_used_and_removed_with_what_is_theirs() {
        let conn = crate::open_in_memory().unwrap();
        assert_eq!(list(&conn).unwrap(), [(DEFAULT_ATHLETE, "Me".to_string())]);
        assert_eq!(most_recent(&conn).unwrap(), Some(DEFAULT_ATHLETE));

        let sam = create(&conn, "Sam").unwrap();
        rename(&conn, DEFAULT_ATHLETE, "Alex").unwrap();
        let names: Vec<String> = list(&conn).unwrap().into_iter().map(|a| a.1).collect();
        assert_eq!(names, ["Alex", "Sam"]);
        touch(&conn, sam, 10).unwrap();
        assert_eq!(most_recent(&conn).unwrap(), Some(sam));
        touch(&conn, DEFAULT_ATHLETE, 20).unwrap();
        assert_eq!(most_recent(&conn).unwrap(), Some(DEFAULT_ATHLETE));
        // Used again at the same moment, or with the clock set back.
        touch(&conn, sam, 20).unwrap();
        assert_eq!(most_recent(&conn).unwrap(), Some(sam));
        touch(&conn, DEFAULT_ATHLETE, 5).unwrap();
        assert_eq!(most_recent(&conn).unwrap(), Some(DEFAULT_ATHLETE));

        let start = "2026-01-01T00:00:00Z".parse().unwrap();
        let mut ride = crate::activities::tests::sample(start, harrier_core::Sport::Bike);
        ride.athlete_id = sam;
        crate::activities::insert(&conn, &ride).unwrap();
        delete(&conn, sam).unwrap();
        assert!(!exists(&conn, sam).unwrap());
        let left: i64 = conn
            .query_row("SELECT COUNT(*) FROM activity", [], |r| r.get(0))
            .unwrap();
        assert_eq!(left, 0, "their activities go with them");
        assert!(delete(&conn, sam).is_err());
        assert!(rename(&conn, sam, "x").is_err());
    }
}
