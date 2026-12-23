//! The bike maintenance link's records: per activity, bike maintenance's
//! ID for it and the bike both apps last agreed on; conflicts; and bikes
//! the link must not bring back (docs/adr/0002-bike-maintenance-link.md).

use chrono::{DateTime, Utc};
use harrier_core::ActivityId;
use rusqlite::{Connection, params};

use crate::Result;

pub fn ensure(conn: &Connection, activity: ActivityId) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO bike_link_activity (activity_id) VALUES (?1)",
        [activity],
    )?;
    Ok(())
}

/// Takes the activity's current lack of a bike as agreed, so losing its
/// bike here (as deleting the bike does) is not sent to bike maintenance.
pub fn forget_agreement(conn: &Connection, activity: ActivityId) -> Result<()> {
    ensure(conn, activity)?;
    conn.execute(
        "UPDATE bike_link_activity SET synced_known = 1, synced_bike = NULL, force_send = 0
         WHERE activity_id = ?1",
        [activity],
    )?;
    Ok(())
}

/// Remembers not to create the bike `link_id` from bike maintenance again.
pub fn dismiss(conn: &Connection, link_id: &str, at: DateTime<Utc>) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO bike_link_dismissed (link_id, dismissed_at) VALUES (?1, ?2)",
        params![link_id, at.timestamp()],
    )?;
    Ok(())
}

pub fn is_dismissed(conn: &Connection, link_id: &str) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM bike_link_dismissed WHERE link_id = ?1)",
        [link_id],
        |r| r.get(0),
    )?)
}
