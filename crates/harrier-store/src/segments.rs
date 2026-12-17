//! Activity bounding boxes, segments and their efforts.
//!
//! Segment geometry is stored as JSON produced by the geo crate, so the
//! store does not depend on it.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use harrier_core::{ActivityId, AthleteId, Sport};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{Result, StoreError};

/// `[min_lat, min_lon, max_lat, max_lon]`.
pub type Box4 = [f64; 4];

pub fn save_bounds(conn: &Connection, id: ActivityId, b: Option<Box4>) -> Result<()> {
    conn.execute("DELETE FROM activity_bounds WHERE activity_id = ?1", [id])?;
    if let Some([a, b2, c, d]) = b {
        conn.execute(
            "INSERT INTO activity_bounds (activity_id, min_lat, min_lon, max_lat, max_lon) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, a, b2, c, d],
        )?;
    }
    Ok(())
}

/// Bounds of every library activity of `sport` (all when `None`).
pub fn all_bounds(
    conn: &Connection,
    athlete: AthleteId,
    sport: Option<Sport>,
) -> Result<Vec<(ActivityId, Box4)>> {
    let mut stmt = conn.prepare(
        "SELECT b.activity_id, b.min_lat, b.min_lon, b.max_lat, b.max_lon FROM activity_bounds b
         JOIN activity a ON a.id = b.activity_id
         WHERE a.athlete_id = ?1 AND a.staged = 0 AND (?2 IS NULL OR a.sport = ?2)",
    )?;
    let rows = stmt.query_map(params![athlete, sport.map(|s| s.as_str())], |r| {
        Ok((r.get(0)?, [r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?]))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[derive(Debug, Clone, PartialEq)]
pub struct SegmentRow {
    pub id: Option<i64>,
    pub name: String,
    pub sport: Sport,
    pub sub_sport: Option<String>,
    pub geometry_json: String,
    pub length_m: f64,
    pub gain_m: f64,
    pub created_at: i64,
    /// `false` for imported segments whose sport was inferred and awaits user confirmation.
    pub confirmed: bool,
    /// `true` when this segment represents a full activity GPS route rather than a partial stretch.
    pub is_route: bool,
}

pub fn insert_segment(conn: &Connection, athlete: AthleteId, s: &SegmentRow) -> Result<i64> {
    conn.execute(
        "INSERT INTO segment (athlete_id, name, sport, sub_sport, geometry_json, length_m, gain_m, created_at, confirmed, is_route)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            athlete,
            s.name,
            s.sport.as_str(),
            s.sub_sport.as_deref(),
            s.geometry_json,
            s.length_m,
            s.gain_m,
            s.created_at,
            i32::from(s.confirmed),
            i32::from(s.is_route),
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn rename_segment(conn: &Connection, id: i64, name: &str) -> Result<()> {
    conn.execute(
        "UPDATE segment SET name = ?2 WHERE id = ?1",
        params![id, name],
    )?;
    Ok(())
}

pub fn update_segment_sport(
    conn: &Connection,
    id: i64,
    sport: Sport,
    confirmed: bool,
) -> Result<()> {
    conn.execute(
        "UPDATE segment SET sport = ?2, confirmed = ?3 WHERE id = ?1",
        params![id, sport.as_str(), i32::from(confirmed)],
    )?;
    Ok(())
}

pub fn update_segment_sub_sport(conn: &Connection, id: i64, sub_sport: Option<&str>) -> Result<()> {
    let cleaned = sub_sport.map(str::trim).filter(|s| !s.is_empty());
    conn.execute(
        "UPDATE segment SET sub_sport = ?2 WHERE id = ?1",
        params![id, cleaned],
    )?;
    Ok(())
}

pub fn set_segment_confirmed(conn: &Connection, id: i64, confirmed: bool) -> Result<()> {
    conn.execute(
        "UPDATE segment SET confirmed = ?2 WHERE id = ?1",
        params![id, i32::from(confirmed)],
    )?;
    Ok(())
}

pub fn clear_segment_efforts(conn: &Connection, segment_id: i64) -> Result<()> {
    conn.execute(
        "DELETE FROM segment_effort WHERE segment_id = ?1",
        [segment_id],
    )?;
    Ok(())
}

pub fn activities_with_unconfirmed_segments(
    conn: &Connection,
    athlete: AthleteId,
) -> Result<Vec<ActivityId>> {
    let mut stmt = conn.prepare(
        "SELECT DISTINCT e.activity_id FROM segment_effort e
         JOIN segment s ON s.id = e.segment_id
         JOIN activity a ON a.id = e.activity_id
         WHERE s.athlete_id = ?1 AND s.confirmed = 0 AND a.staged = 0
         ORDER BY e.activity_id",
    )?;
    let rows = stmt.query_map([athlete], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub fn delete_segment(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM segment WHERE id = ?1", [id])?;
    Ok(())
}

fn segment_rows(
    conn: &Connection,
    sql: &str,
    args: impl rusqlite::Params,
) -> Result<Vec<SegmentRow>> {
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(args, |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, f64>(5)?,
            r.get::<_, f64>(6)?,
            r.get::<_, i64>(7)?,
            r.get::<_, i32>(8)? != 0,
            r.get::<_, i32>(9)? != 0,
        ))
    })?;
    rows.map(|row| {
        let (
            id,
            name,
            sport,
            sub_sport,
            geometry_json,
            length_m,
            gain_m,
            created_at,
            confirmed,
            is_route,
        ) = row?;
        Ok(SegmentRow {
            id: Some(id),
            name,
            sport: sport.parse()?,
            sub_sport,
            geometry_json,
            length_m,
            gain_m,
            created_at,
            confirmed,
            is_route,
        })
    })
    .collect()
}

const SEGMENT_COLUMNS: &str =
    "id, name, sport, sub_sport, geometry_json, length_m, gain_m, created_at, confirmed, is_route";

pub fn segments(conn: &Connection, athlete: AthleteId) -> Result<Vec<SegmentRow>> {
    segment_rows(
        conn,
        &format!("SELECT {SEGMENT_COLUMNS} FROM segment WHERE athlete_id = ?1 ORDER BY name"),
        [athlete],
    )
}

pub fn segment(conn: &Connection, id: i64) -> Result<SegmentRow> {
    segment_rows(
        conn,
        &format!("SELECT {SEGMENT_COLUMNS} FROM segment WHERE id = ?1"),
        [id],
    )?
    .pop()
    .ok_or_else(|| StoreError::NotFound(format!("segment {id}")))
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct SegmentEffort {
    pub id: Option<i64>,
    pub segment_id: i64,
    pub activity_id: ActivityId,
    /// Filled when read back.
    pub date: Option<NaiveDate>,
    /// Filled when read back.
    pub segment_name: Option<String>,
    /// Filled when read back: whether the segment has been confirmed by the user.
    #[serde(default = "default_true")]
    pub segment_confirmed: bool,
    /// Filled when read back: the segment's sport.
    #[serde(default)]
    pub segment_sport: Option<Sport>,
    /// Filled when read back.
    pub activity_name: Option<String>,
    pub start_s: f64,
    pub end_s: f64,
    pub elapsed_s: f64,
    pub avg_speed: Option<f64>,
    pub avg_power: Option<f64>,
    pub avg_hr: Option<f64>,
    /// Vertical ascent rate, m/h.
    pub vam: Option<f64>,
}

/// Replaces the efforts of one segment on one activity.
pub fn replace_efforts(
    conn: &Connection,
    segment: i64,
    activity: ActivityId,
    efforts: &[SegmentEffort],
) -> Result<()> {
    conn.execute(
        "DELETE FROM segment_effort WHERE segment_id = ?1 AND activity_id = ?2",
        params![segment, activity],
    )?;
    for e in efforts {
        conn.execute(
            "INSERT INTO segment_effort (segment_id, activity_id, start_s, end_s, elapsed_s, avg_speed, avg_power,
               avg_hr, vam) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![segment, activity, e.start_s, e.end_s, e.elapsed_s, e.avg_speed, e.avg_power, e.avg_hr, e.vam],
        )?;
    }
    Ok(())
}

const EFFORT_SQL: &str =
    "SELECT e.id, e.segment_id, e.activity_id, a.local_date, e.start_s, e.end_s, e.elapsed_s,
    e.avg_speed, e.avg_power, e.avg_hr, e.vam, s.name, a.name, s.confirmed, s.sport FROM segment_effort e
    JOIN activity a ON a.id = e.activity_id JOIN segment s ON s.id = e.segment_id";

fn effort_rows(
    conn: &Connection,
    sql: &str,
    args: impl rusqlite::Params,
) -> Result<Vec<SegmentEffort>> {
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map(args, |r| {
        Ok((
            SegmentEffort {
                id: r.get(0)?,
                segment_id: r.get(1)?,
                activity_id: r.get(2)?,
                date: r.get::<_, String>(3)?.parse().ok(),
                segment_name: r.get(11)?,
                segment_confirmed: r.get::<_, i32>(13)? != 0,
                segment_sport: None,
                activity_name: r.get(12)?,
                start_s: r.get(4)?,
                end_s: r.get(5)?,
                elapsed_s: r.get(6)?,
                avg_speed: r.get(7)?,
                avg_power: r.get(8)?,
                avg_hr: r.get(9)?,
                vam: r.get(10)?,
            },
            r.get::<_, String>(14)?,
        ))
    })?;
    rows.map(|row| {
        let (mut e, sport) = row?;
        e.segment_sport = sport.parse().ok();
        Ok(e)
    })
    .collect()
}

/// Efforts on a segment, fastest first.
pub fn efforts(conn: &Connection, segment: i64) -> Result<Vec<SegmentEffort>> {
    effort_rows(
        conn,
        &format!("{EFFORT_SQL} WHERE e.segment_id = ?1 ORDER BY e.elapsed_s"),
        [segment],
    )
}

/// Efforts within one activity, in time order.
pub fn activity_efforts(conn: &Connection, activity: ActivityId) -> Result<Vec<SegmentEffort>> {
    effort_rows(
        conn,
        &format!("{EFFORT_SQL} WHERE e.activity_id = ?1 ORDER BY e.start_s"),
        [activity],
    )
}

pub fn effort(conn: &Connection, id: i64) -> Result<Option<SegmentEffort>> {
    Ok(effort_rows(conn, &format!("{EFFORT_SQL} WHERE e.id = ?1"), [id])?.pop())
}

/// Number of efforts, best time, and mean time per segment.
pub fn effort_summary(conn: &Connection, segment: i64) -> Result<(u32, Option<f64>, Option<f64>)> {
    Ok(conn
        .query_row(
            "SELECT COUNT(*), MIN(elapsed_s), AVG(elapsed_s) FROM segment_effort WHERE segment_id = ?1",
            [segment],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .unwrap_or((0, None, None)))
}

/// Most common non-empty sub-sport across activities matched to this segment.
pub fn common_sub_sport(conn: &Connection, segment: i64) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT a.sub_sport FROM segment_effort e
             JOIN activity a ON a.id = e.activity_id
             WHERE e.segment_id = ?1 AND a.staged = 0 AND a.sub_sport IS NOT NULL AND a.sub_sport != ''
             GROUP BY a.sub_sport
             ORDER BY COUNT(*) DESC, a.sub_sport ASC
             LIMIT 1",
            [segment],
            |r| r.get(0),
        )
        .optional()?)
}

/// A partial segment ridden inside a route: on how many of the route's
/// efforts it was matched, and where along the route it starts on average.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct RouteSegmentLink {
    pub segment_id: i64,
    /// Route efforts that contain an effort on this segment.
    pub effort_count: u32,
    /// Mean seconds from the start of the route effort to the segment effort.
    pub mean_offset_s: f64,
}

/// The partial segments ridden inside efforts on route `route`, in the order
/// they come along it. An effort counts when it lies within a route effort on
/// the same activity (with `slack_s` of leeway at either end).
pub fn route_segments(
    conn: &Connection,
    route: i64,
    slack_s: f64,
) -> Result<Vec<RouteSegmentLink>> {
    let mut stmt = conn.prepare(
        "SELECT e.segment_id, COUNT(DISTINCT r.id), AVG(e.start_s - r.start_s)
         FROM segment_effort r
         JOIN segment_effort e ON e.activity_id = r.activity_id AND e.segment_id != r.segment_id
         JOIN segment s ON s.id = e.segment_id
         WHERE r.segment_id = ?1 AND s.is_route = 0
           AND e.start_s >= r.start_s - ?2 AND e.end_s <= r.end_s + ?2
         GROUP BY e.segment_id
         ORDER BY AVG(e.start_s - r.start_s), e.segment_id",
    )?;
    let rows = stmt.query_map(params![route, slack_s], |r| {
        Ok(RouteSegmentLink {
            segment_id: r.get(0)?,
            effort_count: r.get(1)?,
            mean_offset_s: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Whether `activity` matches at least one full-route segment (`is_route = 1`).
pub fn activity_has_route_segment(conn: &Connection, activity: ActivityId) -> Result<bool> {
    let found: i32 = conn.query_row(
        "SELECT EXISTS(
            SELECT 1 FROM segment_effort e
            JOIN segment s ON s.id = e.segment_id
            WHERE e.activity_id = ?1 AND s.is_route = 1
        )",
        [activity],
        |r| r.get(0),
    )?;
    Ok(found != 0)
}

pub fn set_route_proposal_skipped(
    conn: &Connection,
    activity: ActivityId,
    skipped: bool,
) -> Result<()> {
    conn.execute(
        "UPDATE activity SET route_proposal_skipped = ?2 WHERE id = ?1",
        params![activity, i32::from(skipped)],
    )?;
    Ok(())
}

pub fn is_route_proposal_skipped(conn: &Connection, activity: ActivityId) -> Result<bool> {
    let flag: i32 = conn
        .query_row(
            "SELECT route_proposal_skipped FROM activity WHERE id = ?1",
            [activity],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or(0);
    Ok(flag != 0)
}

/// Library GPS activities not yet covered by any route segment and not permanently skipped,
/// newest first, paired with their bounding box and sport.
pub fn unrouted_gps_activities(
    conn: &Connection,
    athlete: AthleteId,
) -> Result<Vec<(ActivityId, Sport, Box4)>> {
    let mut stmt = conn.prepare(
        "SELECT a.id, a.sport, b.min_lat, b.min_lon, b.max_lat, b.max_lon
         FROM activity a
         JOIN activity_bounds b ON b.activity_id = a.id
         WHERE a.athlete_id = ?1
           AND a.staged = 0
           AND a.route_proposal_skipped = 0
           AND NOT EXISTS (
             SELECT 1 FROM segment_effort e
             JOIN segment s ON s.id = e.segment_id
             WHERE e.activity_id = a.id AND s.is_route = 1
           )
         ORDER BY a.start_utc DESC",
    )?;
    let rows = stmt.query_map([athlete], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            [r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?],
        ))
    })?;
    rows.map(|row| {
        let (id, sport, bounds) = row?;
        Ok((id, sport.parse()?, bounds))
    })
    .collect()
}

/// Lightweight per-activity stream & segment/route metadata for client-side
/// expression search and multi-criterion filtering.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ActivitySearchEntry {
    pub activity_id: ActivityId,
    /// Available stream names (e.g. "power", "hr", "cadence", "speed", "alt", "gps").
    pub streams: Vec<String>,
    /// Matched segment and route IDs on this activity.
    pub segment_ids: Vec<i64>,
}

/// Returns stream availability and matched segment/route IDs for every library
/// activity of `athlete` in two fast SQL queries.
pub fn activity_search_index(
    conn: &Connection,
    athlete: AthleteId,
) -> Result<Vec<ActivitySearchEntry>> {
    let mut by_id: BTreeMap<ActivityId, (Vec<String>, Vec<i64>)> = BTreeMap::new();

    {
        let mut stmt = conn.prepare(
            "SELECT s.activity_id, s.channel FROM stream s
             JOIN activity a ON a.id = s.activity_id
             WHERE a.athlete_id = ?1 AND a.staged = 0",
        )?;
        let rows = stmt.query_map([athlete], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (aid, raw) = row?;
            let key = raw.strip_prefix("field:").unwrap_or(&raw).to_string();
            let entry = by_id.entry(aid).or_default();
            if !entry.0.contains(&key) {
                entry.0.push(key.clone());
            }
            if (key == "lat" || key == "lon") && !entry.0.iter().any(|s| s == "gps") {
                entry.0.push("gps".into());
            }
        }
    }

    {
        let mut stmt = conn.prepare(
            "SELECT DISTINCT e.activity_id, e.segment_id FROM segment_effort e
             JOIN activity a ON a.id = e.activity_id
             WHERE a.athlete_id = ?1 AND a.staged = 0
             ORDER BY e.segment_id",
        )?;
        let rows = stmt.query_map([athlete], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
        })?;
        for row in rows {
            let (aid, sid) = row?;
            let entry = by_id.entry(aid).or_default();
            if !entry.1.contains(&sid) {
                entry.1.push(sid);
            }
        }
    }

    Ok(by_id
        .into_iter()
        .map(|(activity_id, (mut streams, segment_ids))| {
            streams.sort();
            ActivitySearchEntry {
                activity_id,
                streams,
                segment_ids,
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activities;
    use chrono::{TimeZone, Utc};

    #[test]
    fn segments_efforts_and_bounds() {
        let conn = crate::open_in_memory().unwrap();
        let start = Utc.with_ymd_and_hms(2025, 5, 1, 8, 0, 0).unwrap();
        let a = activities::insert(&conn, &activities::tests::sample(start, Sport::Bike)).unwrap();
        save_bounds(&conn, a, Some([47.0, 8.0, 47.1, 8.1])).unwrap();
        assert_eq!(all_bounds(&conn, 1, Some(Sport::Bike)).unwrap().len(), 1);
        assert!(all_bounds(&conn, 1, Some(Sport::Run)).unwrap().is_empty());

        let row = SegmentRow {
            id: None,
            name: "Climb".into(),
            sport: Sport::Bike,
            sub_sport: Some("road".into()),
            geometry_json: "{}".into(),
            length_m: 2000.0,
            gain_m: 120.0,
            created_at: 0,
            confirmed: true,
            is_route: false,
        };
        let s = insert_segment(&conn, 1, &row).unwrap();
        let effort = |elapsed| SegmentEffort {
            id: None,
            segment_id: s,
            activity_id: a,
            date: None,
            segment_name: None,
            segment_confirmed: true,
            segment_sport: None,
            activity_name: None,
            start_s: 100.0,
            end_s: 100.0 + elapsed,
            elapsed_s: elapsed,
            avg_speed: Some(2000.0 / elapsed),
            avg_power: None,
            avg_hr: None,
            vam: None,
        };
        replace_efforts(&conn, s, a, &[effort(400.0), effort(380.0)]).unwrap();
        let e = efforts(&conn, s).unwrap();
        assert_eq!(e[0].elapsed_s, 380.0);
        assert_eq!(e[0].date, NaiveDate::from_ymd_opt(2025, 5, 1));
        assert_eq!(e[0].segment_name.as_deref(), Some("Climb"));
        assert!(e[0].activity_name.is_some());
        assert_eq!(
            effort_summary(&conn, s).unwrap(),
            (2, Some(380.0), Some(390.0))
        );
        assert_eq!(activity_efforts(&conn, a).unwrap().len(), 2);
        update_segment_sub_sport(&conn, s, Some("gravel")).unwrap();
        assert_eq!(
            segment(&conn, s).unwrap().sub_sport.as_deref(),
            Some("gravel")
        );
        set_route_proposal_skipped(&conn, a, true).unwrap();
        assert!(is_route_proposal_skipped(&conn, a).unwrap());
        // A route over the whole ride contains the climb; the climb contains nothing.
        let route = insert_segment(
            &conn,
            1,
            &SegmentRow {
                name: "Loop".into(),
                is_route: true,
                ..row.clone()
            },
        )
        .unwrap();
        replace_efforts(
            &conn,
            route,
            a,
            &[SegmentEffort {
                segment_id: route,
                start_s: 0.0,
                end_s: 3600.0,
                ..effort(3600.0)
            }],
        )
        .unwrap();
        assert_eq!(
            route_segments(&conn, route, 5.0).unwrap(),
            vec![RouteSegmentLink {
                segment_id: s,
                effort_count: 1,
                mean_offset_s: 100.0
            }]
        );
        assert!(route_segments(&conn, s, 5.0).unwrap().is_empty());
        rename_segment(&conn, s, "Big climb").unwrap();
        assert_eq!(segment(&conn, s).unwrap().name, "Big climb");
        delete_segment(&conn, s).unwrap();
        delete_segment(&conn, route).unwrap();
        assert!(segments(&conn, 1).unwrap().is_empty());
    }
}
