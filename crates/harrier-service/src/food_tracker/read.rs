//! Reading weigh-ins from the food tracker's SQLite database, opened
//! read-only: its `weigh_ins` table, one row per weigh-in, soft-deleted
//! rows marked with `deleted_at`.

use std::path::Path;
use std::time::Duration;

use chrono::{DateTime, NaiveDate, NaiveTime, Timelike, Utc};
use chrono_tz::Tz;
use harrier_store::rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{Result, ServiceError};

/// A user of the food tracker with weigh-ins.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct FoodTrackerUser {
    pub id: String,
    /// The login name, where the tracker has one.
    pub name: Option<String>,
    pub weigh_ins: u32,
}

/// The weigh-ins of one day: their mean (worked out incrementally, as
/// the tracker does), at the first one's local time.
#[derive(Debug, Clone, PartialEq)]
pub struct DailyWeight {
    pub date: NaiveDate,
    pub time: Option<NaiveTime>,
    pub kg: f64,
}

fn invalid(path: &Path, e: impl std::fmt::Display) -> ServiceError {
    ServiceError::Invalid(format!("reading the food tracker {}: {e}", path.display()))
}

fn open(path: &Path) -> Result<Connection> {
    if !path.is_file() {
        return Err(invalid(path, "no such file"));
    }
    let conn = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|e| invalid(path, e))?;
    // The tracker may be writing; wait for it rather than fail.
    conn.busy_timeout(Duration::from_secs(5))
        .map_err(|e| invalid(path, e))?;
    Ok(conn)
}

/// Users with weigh-ins, the most weigh-ins first.
pub fn users(path: &Path) -> Result<Vec<FoodTrackerUser>> {
    let conn = open(path)?;
    users_in(&conn).map_err(|e| invalid(path, e))
}

fn users_in(conn: &Connection) -> harrier_store::rusqlite::Result<Vec<FoodTrackerUser>> {
    let named = conn
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'auth_accounts'",
            [],
            |_| Ok(()),
        )
        .optional()?
        .is_some();
    let sql = if named {
        "SELECT w.user_id, a.username, COUNT(*) FROM weigh_ins w
         LEFT JOIN auth_accounts a ON a.user_id = w.user_id
         WHERE w.deleted_at IS NULL GROUP BY w.user_id ORDER BY COUNT(*) DESC, w.user_id"
    } else {
        "SELECT user_id, NULL, COUNT(*) FROM weigh_ins
         WHERE deleted_at IS NULL GROUP BY user_id ORDER BY COUNT(*) DESC, user_id"
    };
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map([], |r| {
        Ok(FoodTrackerUser {
            id: r.get(0)?,
            name: r.get(1)?,
            weigh_ins: r.get(2)?,
        })
    })?;
    rows.collect()
}

/// The user's weigh-ins by day, oldest first. Without a user, the only
/// user with weigh-ins; several are an error, as the choice is the user's.
pub fn daily_weights(path: &Path, user: Option<&str>) -> Result<Vec<DailyWeight>> {
    let conn = open(path)?;
    let user = match user {
        Some(u) => u.to_string(),
        None => {
            let all = users_in(&conn).map_err(|e| invalid(path, e))?;
            match all.as_slice() {
                [] => return Ok(Vec::new()),
                [only] => only.id.clone(),
                _ => {
                    return Err(invalid(
                        path,
                        "it has several users; choose whose weight to read in Settings → Import",
                    ));
                }
            }
        }
    };
    let rows = weigh_ins(&conn, &user).map_err(|e| invalid(path, e))?;
    Ok(by_day(rows))
}

/// (local date, local time, kg), oldest first.
fn weigh_ins(
    conn: &Connection,
    user: &str,
) -> harrier_store::rusqlite::Result<Vec<(NaiveDate, Option<NaiveTime>, f64)>> {
    let mut stmt = conn.prepare(
        "SELECT local_date, measured_at, time_zone, kg FROM weigh_ins
         WHERE user_id = ?1 AND deleted_at IS NULL ORDER BY local_date, measured_at",
    )?;
    let rows = stmt.query_map(params![user], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, f64>(3)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (date, at, zone, kg) = row?;
        // A row with a date the tracker would not write is left out.
        if let Ok(date) = date.parse() {
            out.push((date, local_time(&at, &zone), kg));
        }
    }
    Ok(out)
}

/// The local time of a UTC timestamp in an IANA time zone.
fn local_time(at: &str, zone: &str) -> Option<NaiveTime> {
    let utc = at.parse::<DateTime<Utc>>().ok()?;
    let tz = zone.parse::<Tz>().ok()?;
    utc.with_timezone(&tz).time().with_nanosecond(0)
}

/// Rows by day, in order; a running mean keeps the tracker's rounding.
fn by_day(rows: Vec<(NaiveDate, Option<NaiveTime>, f64)>) -> Vec<DailyWeight> {
    let mut out: Vec<(DailyWeight, u32)> = Vec::new();
    for (date, time, kg) in rows {
        match out.last_mut() {
            Some((day, n)) if day.date == date => {
                *n += 1;
                day.kg += (kg - day.kg) / f64::from(*n);
            }
            _ => out.push((DailyWeight { date, time, kg }, 1)),
        }
    }
    out.into_iter().map(|(day, _)| day).collect()
}
