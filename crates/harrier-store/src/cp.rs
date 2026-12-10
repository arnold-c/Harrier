//! Test intervals and saved critical power fits.

use chrono::NaiveDate;
use harrier_core::{ActivityId, AthleteId, Sport};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{Result, StoreError};

/// A maximal effort inside a test activity, used for CP fitting.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct TestInterval {
    pub id: Option<i64>,
    pub activity_id: ActivityId,
    pub start_s: f64,
    pub end_s: f64,
    pub duration_s: f64,
    pub avg_power: Option<f64>,
    pub avg_speed: Option<f64>,
}

pub fn insert_test_interval(conn: &Connection, t: &TestInterval) -> Result<i64> {
    conn.execute(
        "INSERT INTO test_interval (activity_id, start_s, end_s, duration_s, avg_power, avg_speed)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            t.activity_id,
            t.start_s,
            t.end_s,
            t.duration_s,
            t.avg_power,
            t.avg_speed
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn delete_test_interval(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM test_interval WHERE id = ?1", [id])?;
    Ok(())
}

fn interval_rows(
    conn: &Connection,
    sql: &str,
    args: impl rusqlite::Params,
) -> Result<Vec<TestInterval>> {
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(args, |r| {
        Ok(TestInterval {
            id: r.get(0)?,
            activity_id: r.get(1)?,
            start_s: r.get(2)?,
            end_s: r.get(3)?,
            duration_s: r.get(4)?,
            avg_power: r.get(5)?,
            avg_speed: r.get(6)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn test_intervals(conn: &Connection, activity: ActivityId) -> Result<Vec<TestInterval>> {
    interval_rows(
        conn,
        "SELECT id, activity_id, start_s, end_s, duration_s, avg_power, avg_speed FROM test_interval
         WHERE activity_id = ?1 ORDER BY start_s",
        [activity],
    )
}

/// Test intervals of test activities of a sport in a date range, with each
/// activity's date.
pub fn test_intervals_in_range(
    conn: &Connection,
    athlete: AthleteId,
    sport: Sport,
    sub_sport: Option<&str>,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
) -> Result<Vec<(TestInterval, NaiveDate)>> {
    let mut stmt = conn.prepare(
        "SELECT t.id, t.activity_id, t.start_s, t.end_s, t.duration_s, t.avg_power, t.avg_speed, a.local_date
         FROM test_interval t JOIN activity a ON a.id = t.activity_id
         WHERE a.athlete_id = ?1 AND a.staged = 0 AND a.is_test = 1 AND a.sport = ?2
           AND (?3 IS NULL OR a.sub_sport = ?3) AND a.local_date >= ?4 AND a.local_date <= ?5
         ORDER BY a.start_utc, t.start_s",
    )?;
    let from = from.map_or("0000-01-01".to_string(), |d| d.to_string());
    let to = to.map_or("9999-12-31".to_string(), |d| d.to_string());
    let rows = stmt.query_map(params![athlete, sport.as_str(), sub_sport, from, to], |r| {
        Ok((
            TestInterval {
                id: r.get(0)?,
                activity_id: r.get(1)?,
                start_s: r.get(2)?,
                end_s: r.get(3)?,
                duration_s: r.get(4)?,
                avg_power: r.get(5)?,
                avg_speed: r.get(6)?,
            },
            r.get::<_, String>(7)?,
        ))
    })?;
    rows.map(|row| {
        let (t, d) = row?;
        Ok((
            t,
            d.parse()
                .map_err(|_| StoreError::Codec(format!("bad date {d}")))?,
        ))
    })
    .collect()
}

/// A saved CP fit. `fit_json` holds the full fit, points included.
#[derive(Debug, Clone, PartialEq)]
pub struct CpFitRow {
    pub id: Option<i64>,
    pub sport: Sport,
    pub sub_sport: Option<String>,
    pub season_id: Option<i64>,
    pub date_from: Option<NaiveDate>,
    pub date_to: Option<NaiveDate>,
    pub source_mode: String,
    pub model: String,
    pub window_min_s: f64,
    pub window_max_s: f64,
    pub cp: f64,
    pub w_prime: f64,
    pub pmax: Option<f64>,
    pub r2: f64,
    pub see: f64,
    pub fit_json: String,
    pub created_at: i64,
    pub saved: bool,
}

pub fn insert_cp_fit(conn: &Connection, athlete: AthleteId, f: &CpFitRow) -> Result<i64> {
    conn.execute(
        "INSERT INTO cp_fit (athlete_id, sport, sub_sport, season_id, date_from, date_to, source_mode, model,
           window_min_s, window_max_s, cp, w_prime, pmax, r2, see, fit_json, created_at, saved)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
        params![
            athlete,
            f.sport.as_str(),
            f.sub_sport,
            f.season_id,
            f.date_from.map(|d| d.to_string()),
            f.date_to.map(|d| d.to_string()),
            f.source_mode,
            f.model,
            f.window_min_s,
            f.window_max_s,
            f.cp,
            f.w_prime,
            f.pmax,
            f.r2,
            f.see,
            f.fit_json,
            f.created_at,
            i32::from(f.saved)
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

const FIT_COLUMNS: &str =
    "id, sport, sub_sport, season_id, date_from, date_to, source_mode, model, window_min_s,
    window_max_s, cp, w_prime, pmax, r2, see, fit_json, created_at, saved";

fn fit_from_row(r: &rusqlite::Row) -> rusqlite::Result<(CpFitRow, String)> {
    let d = |s: Option<String>| s.and_then(|s| s.parse().ok());
    Ok((
        CpFitRow {
            id: r.get(0)?,
            sport: Sport::Other,
            sub_sport: r.get(2)?,
            season_id: r.get(3)?,
            date_from: d(r.get(4)?),
            date_to: d(r.get(5)?),
            source_mode: r.get(6)?,
            model: r.get(7)?,
            window_min_s: r.get(8)?,
            window_max_s: r.get(9)?,
            cp: r.get(10)?,
            w_prime: r.get(11)?,
            pmax: r.get(12)?,
            r2: r.get(13)?,
            see: r.get(14)?,
            fit_json: r.get(15)?,
            created_at: r.get(16)?,
            saved: r.get::<_, i32>(17)? != 0,
        },
        r.get(1)?,
    ))
}

pub fn cp_fit(conn: &Connection, id: i64) -> Result<CpFitRow> {
    let (mut row, sport) = conn
        .query_row(
            &format!("SELECT {FIT_COLUMNS} FROM cp_fit WHERE id = ?1"),
            [id],
            fit_from_row,
        )
        .optional()?
        .ok_or_else(|| StoreError::NotFound(format!("cp fit {id}")))?;
    row.sport = sport.parse()?;
    Ok(row)
}

pub fn delete_cp_fit(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM cp_fit WHERE id = ?1", [id])?;
    Ok(())
}

/// Promotes a cached draft fit so it appears in "Previous fits".
pub fn mark_cp_fit_saved(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("UPDATE cp_fit SET saved = 1 WHERE id = ?1", [id])?;
    Ok(())
}

/// Saved fits, newest first, optionally for one sport.
pub fn cp_fits(
    conn: &Connection,
    athlete: AthleteId,
    sport: Option<Sport>,
) -> Result<Vec<CpFitRow>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {FIT_COLUMNS} FROM cp_fit WHERE athlete_id = ?1 AND saved = 1 AND (?2 IS NULL OR sport = ?2)
         ORDER BY created_at DESC, id DESC"
    ))?;
    let rows = stmt.query_map(params![athlete, sport.map(|s| s.as_str())], fit_from_row)?;
    rows.map(|row| {
        let (mut f, sport) = row?;
        f.sport = sport.parse()?;
        Ok(f)
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activities;
    use chrono::{TimeZone, Utc};

    #[test]
    fn intervals_of_test_activities_only() {
        let conn = crate::open_in_memory().unwrap();
        let start = Utc.with_ymd_and_hms(2025, 4, 1, 8, 0, 0).unwrap();
        let mut a = activities::tests::sample(start, Sport::Bike);
        a.is_test = true;
        let id = activities::insert(&conn, &a).unwrap();
        let t = TestInterval {
            id: None,
            activity_id: id,
            start_s: 600.0,
            end_s: 900.0,
            duration_s: 300.0,
            avg_power: Some(350.0),
            avg_speed: None,
        };
        let tid = insert_test_interval(&conn, &t).unwrap();
        assert_eq!(
            test_intervals(&conn, id).unwrap(),
            vec![TestInterval { id: Some(tid), ..t }]
        );
        assert_eq!(
            test_intervals_in_range(&conn, 1, Sport::Bike, None, None, None)
                .unwrap()
                .len(),
            1
        );
        assert!(
            test_intervals_in_range(&conn, 1, Sport::Run, None, None, None)
                .unwrap()
                .is_empty()
        );
        activities::update(
            &conn,
            id,
            &activities::ActivityPatch {
                is_test: Some(false),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(
            test_intervals_in_range(&conn, 1, Sport::Bike, None, None, None)
                .unwrap()
                .is_empty()
        );
        delete_test_interval(&conn, tid).unwrap();
        assert!(test_intervals(&conn, id).unwrap().is_empty());
    }

    #[test]
    fn saves_fits() {
        let conn = crate::open_in_memory().unwrap();
        let row = CpFitRow {
            id: None,
            sport: Sport::Bike,
            sub_sport: None,
            season_id: None,
            date_from: NaiveDate::from_ymd_opt(2025, 1, 1),
            date_to: None,
            source_mode: "all".into(),
            model: "two_param".into(),
            window_min_s: 120.0,
            window_max_s: 1200.0,
            cp: 280.0,
            w_prime: 20_000.0,
            pmax: None,
            r2: 0.99,
            see: 3.0,
            fit_json: "{}".into(),
            created_at: 1,
            saved: false,
        };
        let id = insert_cp_fit(&conn, 1, &row).unwrap();
        assert_eq!(
            cp_fit(&conn, id).unwrap(),
            CpFitRow {
                id: Some(id),
                ..row
            }
        );
        // Unsaved draft fits are cached by id but hidden from Previous fits until saved.
        assert!(cp_fits(&conn, 1, Some(Sport::Bike)).unwrap().is_empty());
        mark_cp_fit_saved(&conn, id).unwrap();
        assert_eq!(cp_fits(&conn, 1, Some(Sport::Bike)).unwrap().len(), 1);
        assert!(cp_fits(&conn, 1, Some(Sport::Run)).unwrap().is_empty());
    }
}
