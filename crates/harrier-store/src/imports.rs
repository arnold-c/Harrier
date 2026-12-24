//! Files the auto-import leaves alone, by the hash of the whole file, and
//! how imported activities match library activities.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use harrier_core::{ActivityId, AthleteId, Sport};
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
    /// It matched a library activity within the tolerances when imported;
    /// anything it added went into that activity.
    Matched,
}

harrier_core::string_enum!(IgnoreReason, "ignore reason", {
    Skipped => "skipped",
    Merged => "merged",
    Deleted => "deleted",
    Unreadable => "unreadable",
    Matched => "matched",
});

/// A stream compared when matching an imported activity to a library one.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Type,
)]
#[serde(rename_all = "snake_case")]
pub enum MatchStream {
    Hr,
    Speed,
    Power,
    Cadence,
    Alt,
    /// Latitude and longitude together.
    Position,
}

impl MatchStream {
    pub const ALL: [MatchStream; 6] = [
        MatchStream::Hr,
        MatchStream::Speed,
        MatchStream::Power,
        MatchStream::Cadence,
        MatchStream::Alt,
        MatchStream::Position,
    ];
}

/// How an imported activity lies in time against a library one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum MatchKind {
    /// Recordings of one session: their starts or their ends agree.
    Same,
    /// One starts where the other ends: parts of one session.
    Continues,
}

/// How far one stream both recordings have differs where they overlap.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct StreamDiff {
    pub stream: MatchStream,
    /// The mean absolute difference as a percentage of the library
    /// stream's spread (its 5th to 95th percentile).
    pub diff_pct: f64,
    /// Seconds compared.
    pub seconds: u32,
}

/// How an imported activity compares with the library activity it
/// matches by time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ImportMatch {
    pub existing: ActivityId,
    pub kind: MatchKind,
    /// Seconds from the library activity's start to the imported one's,
    /// as their streams line up best (by the clock when none are shared).
    pub offset_s: i64,
    /// Seconds the imported activity runs beyond the library one, before
    /// and after it together.
    pub extends_s: i64,
    /// The streams compared; none for `Continues`.
    pub streams: Vec<StreamDiff>,
    /// Metadata both hold with different values, by edit key (`name`,
    /// `sport`, `rpe`, ...).
    pub conflicts: Vec<String>,
}

impl ImportMatch {
    /// The largest stream difference, if any stream was compared.
    pub fn worst_pct(&self) -> Option<f64> {
        self.streams.iter().map(|s| s.diff_pct).reduce(f64::max)
    }
}

/// Why a file was left out as matching a library activity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct MatchVerdict {
    pub measured: ImportMatch,
    pub time_tolerance_s: i64,
    /// The tolerance applied to each stream compared, in percent.
    pub tolerances: BTreeMap<MatchStream, f64>,
    /// What it added to the library activity (streams, fields and
    /// metadata, by name); empty when it added nothing.
    pub added: Vec<String>,
}

/// What an ignored file holds, for finding it: its first activity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct IgnoredActivity {
    pub start_utc: DateTime<Utc>,
    /// Local time minus UTC, in seconds.
    pub tz_offset_s: i32,
    pub sport: Sport,
    pub sub_sport: Option<String>,
    pub name: String,
    pub duration_s: f64,
}

/// A file the auto-import leaves alone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct IgnoredFile {
    pub file_hash: String,
    /// Where the file was when it was ignored.
    pub path: Option<String>,
    pub reason: IgnoreReason,
    pub at: DateTime<Utc>,
    /// For `Matched`, what was measured and decided.
    pub matched: Option<MatchVerdict>,
    /// What the file holds, once known; never for unreadable files.
    #[serde(default)]
    pub activity: Option<IgnoredActivity>,
}

/// Adds a file to the list, or updates its path and reason.
pub fn ignore(
    conn: &Connection,
    athlete: AthleteId,
    file_hash: &str,
    path: Option<&str>,
    reason: IgnoreReason,
) -> StoreResult<()> {
    record(conn, athlete, file_hash, path, reason, None)
}

/// Adds a file that matched a library activity, with the verdict.
pub fn ignore_matched(
    conn: &Connection,
    athlete: AthleteId,
    file_hash: &str,
    path: Option<&str>,
    verdict: &MatchVerdict,
) -> StoreResult<()> {
    let json = serde_json::to_string(verdict)?;
    record(
        conn,
        athlete,
        file_hash,
        path,
        IgnoreReason::Matched,
        Some(&json),
    )
}

fn record(
    conn: &Connection,
    athlete: AthleteId,
    file_hash: &str,
    path: Option<&str>,
    reason: IgnoreReason,
    match_json: Option<&str>,
) -> StoreResult<()> {
    conn.execute(
        "INSERT INTO import_ignore (athlete_id, file_hash, path, reason, created_at, match_json)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT (athlete_id, file_hash) DO UPDATE SET
           path = COALESCE(excluded.path, path), reason = excluded.reason,
           created_at = excluded.created_at, match_json = excluded.match_json",
        params![
            athlete,
            file_hash,
            path,
            reason.as_str(),
            Utc::now().timestamp(),
            match_json
        ],
    )?;
    Ok(())
}

/// Saves what an ignored file holds (`None` when it could not be read),
/// marking it as looked at.
pub fn describe(
    conn: &Connection,
    athlete: AthleteId,
    file_hash: &str,
    activity: Option<&IgnoredActivity>,
) -> StoreResult<()> {
    let json = activity.map(serde_json::to_string).transpose()?;
    conn.execute(
        "UPDATE import_ignore SET activity_json = ?3, activity_read = 1
         WHERE athlete_id = ?1 AND file_hash = ?2",
        params![athlete, file_hash, json],
    )?;
    Ok(())
}

/// Ignored files not yet looked at for what they hold, with where they
/// were; never unreadable ones.
pub fn undescribed(
    conn: &Connection,
    athlete: AthleteId,
) -> StoreResult<Vec<(String, Option<String>)>> {
    let mut stmt = conn.prepare(
        "SELECT file_hash, path FROM import_ignore
         WHERE athlete_id = ?1 AND activity_read = 0 AND reason != 'unreadable'",
    )?;
    let rows = stmt.query_map([athlete], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// One entry of the list, if the file is in it.
pub fn ignored_file(
    conn: &Connection,
    athlete: AthleteId,
    file_hash: &str,
) -> StoreResult<Option<IgnoredFile>> {
    Ok(ignored(conn, athlete)?
        .into_iter()
        .find(|f| f.file_hash == file_hash))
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
        "SELECT file_hash, path, reason, created_at, match_json, activity_json FROM import_ignore
         WHERE athlete_id = ?1 ORDER BY created_at DESC, file_hash",
    )?;
    let rows = stmt.query_map([athlete], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, i64>(3)?,
            r.get::<_, Option<String>>(4)?,
            r.get::<_, Option<String>>(5)?,
        ))
    })?;
    rows.map(|row| {
        let (file_hash, path, reason, at, match_json, activity_json) = row?;
        Ok(IgnoredFile {
            file_hash,
            path,
            reason: reason.parse()?,
            at: DateTime::from_timestamp(at, 0).unwrap_or_default(),
            matched: match_json.map(|j| serde_json::from_str(&j)).transpose()?,
            activity: activity_json.and_then(|j| serde_json::from_str(&j).ok()),
        })
    })
    .collect()
}

/// Remembers the match measured for a staged activity.
pub fn save_match(conn: &Connection, activity: ActivityId, m: &ImportMatch) -> StoreResult<()> {
    conn.execute(
        "INSERT INTO import_match (activity_id, existing_id, match_json) VALUES (?1, ?2, ?3)
         ON CONFLICT (activity_id) DO UPDATE SET
           existing_id = excluded.existing_id, match_json = excluded.match_json",
        params![activity, m.existing, serde_json::to_string(m)?],
    )?;
    Ok(())
}

/// The match remembered for a staged activity against `existing`, if any.
pub fn saved_match(
    conn: &Connection,
    activity: ActivityId,
    existing: ActivityId,
) -> StoreResult<Option<ImportMatch>> {
    let json: Option<String> = conn
        .query_row(
            "SELECT match_json FROM import_match WHERE activity_id = ?1 AND existing_id = ?2",
            params![activity, existing],
            |r| r.get(0),
        )
        .optional()?;
    Ok(json.map(|j| serde_json::from_str(&j)).transpose()?)
}

/// Marks a library activity a duplicate scan moved to the review list.
pub fn mark_duplicate(conn: &Connection, activity: ActivityId) -> StoreResult<()> {
    conn.execute(
        "INSERT OR IGNORE INTO library_duplicate (activity_id) VALUES (?1)",
        [activity],
    )?;
    Ok(())
}

/// Clears the mark, as the activity goes back into the library.
pub fn unmark_duplicate(conn: &Connection, activity: ActivityId) -> StoreResult<()> {
    conn.execute(
        "DELETE FROM library_duplicate WHERE activity_id = ?1",
        [activity],
    )?;
    Ok(())
}

/// Every activity marked as a library duplicate.
pub fn duplicates(conn: &Connection) -> StoreResult<std::collections::HashSet<ActivityId>> {
    let mut stmt = conn.prepare("SELECT activity_id FROM library_duplicate")?;
    let rows = stmt.query_map([], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The pair as stored: the lower id first.
fn ordered(a: ActivityId, b: ActivityId) -> (ActivityId, ActivityId) {
    (a.min(b), a.max(b))
}

/// Pairs of activities the user decided about, by merging them or keeping
/// them separate, so they are not offered as duplicates again.
#[derive(Debug, Default)]
pub struct DecidedPairs(std::collections::HashSet<(ActivityId, ActivityId)>);

impl DecidedPairs {
    /// Whether `a` and `b` were decided about together, in either order.
    pub fn contains(&self, a: ActivityId, b: ActivityId) -> bool {
        self.0.contains(&ordered(a, b))
    }

    /// The activities `id` was decided about with.
    pub fn partners(&self, id: ActivityId) -> impl Iterator<Item = ActivityId> + '_ {
        self.0.iter().filter_map(move |&(a, b)| {
            if a == id {
                Some(b)
            } else if b == id {
                Some(a)
            } else {
                None
            }
        })
    }
}

/// Remembers that the user decided about `ids` together: every pair among
/// them.
pub fn decide(conn: &Connection, ids: &[ActivityId]) -> StoreResult<()> {
    let mut stmt =
        conn.prepare("INSERT OR IGNORE INTO decided_pair (first_id, second_id) VALUES (?1, ?2)")?;
    for (i, a) in ids.iter().enumerate() {
        for b in ids[i + 1..].iter().filter(|b| *b != a) {
            let (first, second) = ordered(*a, *b);
            stmt.execute(params![first, second])?;
        }
    }
    Ok(())
}

/// Every pair the user decided about.
pub fn decided(conn: &Connection) -> StoreResult<DecidedPairs> {
    let mut stmt = conn.prepare("SELECT first_id, second_id FROM decided_pair")?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(DecidedPairs(rows.collect::<rusqlite::Result<_>>()?))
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
    fn remembers_what_ignored_files_hold() {
        let conn = crate::open_in_memory().unwrap();
        ignore(&conn, 1, "abc", Some("/in/a.fit"), IgnoreReason::Merged).unwrap();
        ignore(&conn, 1, "bad", None, IgnoreReason::Unreadable).unwrap();
        assert_eq!(
            undescribed(&conn, 1).unwrap(),
            vec![("abc".into(), Some("/in/a.fit".into()))]
        );
        let swim = IgnoredActivity {
            start_utc: DateTime::from_timestamp(1_700_000_000, 0).unwrap(),
            tz_offset_s: 3600,
            sport: Sport::Swim,
            sub_sport: Some("lap_swimming".into()),
            name: "Morning swim".into(),
            duration_s: 1800.0,
        };
        describe(&conn, 1, "abc", Some(&swim)).unwrap();
        assert!(undescribed(&conn, 1).unwrap().is_empty());
        assert_eq!(
            ignored_file(&conn, 1, "abc").unwrap().unwrap().activity,
            Some(swim.clone())
        );
        // Ignoring it again keeps what it holds.
        ignore(&conn, 1, "abc", None, IgnoreReason::Deleted).unwrap();
        assert_eq!(
            ignored_file(&conn, 1, "abc").unwrap().unwrap().activity,
            Some(swim)
        );
    }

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
        assert_eq!(list[0].matched, None);
        unignore(&conn, 1, "abc").unwrap();
        assert!(!is_ignored(&conn, 1, "abc").unwrap());
    }

    fn measured(existing: ActivityId) -> ImportMatch {
        ImportMatch {
            existing,
            kind: MatchKind::Same,
            offset_s: 1,
            extends_s: 0,
            streams: vec![StreamDiff {
                stream: MatchStream::Hr,
                diff_pct: 0.25,
                seconds: 3600,
            }],
            conflicts: vec![],
        }
    }

    #[test]
    fn keeps_why_a_matched_file_was_left_out() {
        let conn = crate::open_in_memory().unwrap();
        let verdict = MatchVerdict {
            measured: measured(7),
            time_tolerance_s: 60,
            tolerances: BTreeMap::from([(MatchStream::Hr, 1.0)]),
            added: vec!["weight".into()],
        };
        ignore_matched(&conn, 1, "abc", Some("/in/a.fit"), &verdict).unwrap();
        let found = ignored_file(&conn, 1, "abc").unwrap().unwrap();
        assert_eq!(found.reason, IgnoreReason::Matched);
        assert_eq!(found.matched, Some(verdict));
        assert_eq!(found.matched.unwrap().measured.worst_pct(), Some(0.25));
        // Ignored again for another reason, the verdict goes.
        ignore(&conn, 1, "abc", None, IgnoreReason::Skipped).unwrap();
        assert_eq!(
            ignored_file(&conn, 1, "abc").unwrap().unwrap().matched,
            None
        );
    }
}
