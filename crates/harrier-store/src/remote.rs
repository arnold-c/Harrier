//! Activities fetched from accounts such as Garmin Connect, by the
//! account's own id.

use std::collections::HashSet;

use chrono::{DateTime, Utc};
use harrier_core::AthleteId;
use rusqlite::{Connection, params};

use crate::Result;

/// The ids of the activities fetched from `provider`.
pub fn fetched(conn: &Connection, athlete: AthleteId, provider: &str) -> Result<HashSet<String>> {
    let mut stmt = conn
        .prepare("SELECT remote_id FROM remote_activity WHERE athlete_id = ?1 AND provider = ?2")?;
    let ids = stmt
        .query_map(params![athlete, provider], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ids)
}

/// Records an activity as fetched.
pub fn record(
    conn: &Connection,
    athlete: AthleteId,
    provider: &str,
    remote_id: &str,
    start: Option<DateTime<Utc>>,
    fetched_at: DateTime<Utc>,
) -> Result<()> {
    conn.execute(
        "INSERT INTO remote_activity (athlete_id, provider, remote_id, start_utc, fetched_at)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT (athlete_id, provider, remote_id)
         DO UPDATE SET start_utc = excluded.start_utc, fetched_at = excluded.fetched_at",
        params![
            athlete,
            provider,
            remote_id,
            start.map(|t| t.timestamp()),
            fetched_at.timestamp()
        ],
    )?;
    Ok(())
}

/// Forgets every activity fetched from `provider` since `from` (all when
/// `None`), so the next sync fetches them again. Returns how many.
pub fn forget(
    conn: &Connection,
    athlete: AthleteId,
    provider: &str,
    from: Option<DateTime<Utc>>,
) -> Result<usize> {
    Ok(conn.execute(
        "DELETE FROM remote_activity WHERE athlete_id = ?1 AND provider = ?2
         AND (?3 IS NULL OR start_utc IS NULL OR start_utc >= ?3)",
        params![athlete, provider, from.map(|t| t.timestamp())],
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DEFAULT_ATHLETE as ME;

    #[test]
    fn records_and_forgets_fetched_activities() {
        let conn = crate::open_in_memory().unwrap();
        let t = |s: i64| DateTime::from_timestamp(s, 0).unwrap();
        record(&conn, ME, "garmin", "1", Some(t(100)), t(1000)).unwrap();
        record(&conn, ME, "garmin", "2", Some(t(200)), t(1000)).unwrap();
        record(&conn, ME, "garmin", "2", Some(t(200)), t(2000)).unwrap();
        record(&conn, ME, "other", "1", None, t(1000)).unwrap();
        let ids = fetched(&conn, ME, "garmin").unwrap();
        assert_eq!(ids, HashSet::from(["1".to_string(), "2".to_string()]));

        assert_eq!(forget(&conn, ME, "garmin", Some(t(150))).unwrap(), 1);
        assert_eq!(
            fetched(&conn, ME, "garmin").unwrap(),
            HashSet::from(["1".to_string()])
        );
        assert_eq!(forget(&conn, ME, "garmin", None).unwrap(), 1);
        assert!(fetched(&conn, ME, "garmin").unwrap().is_empty());
        assert_eq!(fetched(&conn, ME, "other").unwrap().len(), 1);
    }
}
