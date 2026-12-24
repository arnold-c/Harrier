//! Cached metric values and mean-max curves.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use harrier_core::{ActivityId, AthleteId, Channel, Sport};
use rusqlite::{Connection, params};

use crate::{Result, codec};

/// Replaces an activity's cached metrics and marks them current for `sig`.
pub fn save(
    conn: &Connection,
    id: ActivityId,
    values: &[(String, f64, u32)],
    sig: &str,
) -> Result<()> {
    conn.execute("DELETE FROM metric_value WHERE activity_id = ?1", [id])?;
    let mut stmt = conn.prepare(
        "INSERT INTO metric_value (activity_id, metric_key, value, metric_version) VALUES (?1, ?2, ?3, ?4)",
    )?;
    for (key, value, version) in values {
        stmt.execute(params![id, key, value, version])?;
    }
    conn.execute(
        "UPDATE activity SET metrics_sig = ?2 WHERE id = ?1",
        params![id, sig],
    )?;
    Ok(())
}

pub fn for_activity(conn: &Connection, id: ActivityId) -> Result<BTreeMap<String, f64>> {
    let mut stmt =
        conn.prepare("SELECT metric_key, value FROM metric_value WHERE activity_id = ?1")?;
    let rows = stmt.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// An activity's metric cache, with the activity's sport, which the
/// signature it should have depends on.
#[derive(Debug, Clone, PartialEq)]
pub struct Cache {
    pub id: ActivityId,
    pub sport: Sport,
    pub sub_sport: Option<String>,
    /// What the metrics were computed under; none when they were not, or
    /// were marked stale.
    pub sig: Option<String>,
}

/// Every activity's metric cache, oldest first.
pub fn caches(conn: &Connection, athlete: AthleteId) -> Result<Vec<Cache>> {
    let mut stmt = conn.prepare(
        "SELECT id, sport, sub_sport, metrics_sig FROM activity WHERE athlete_id = ?1
         ORDER BY start_utc",
    )?;
    let rows = stmt.query_map([athlete], |r| {
        Ok((
            r.get::<_, ActivityId>(0)?,
            r.get::<_, String>(1)?,
            r.get(2)?,
            r.get(3)?,
        ))
    })?;
    rows.map(|row| {
        let (id, sport, sub_sport, sig) = row?;
        Ok(Cache {
            id,
            sport: sport.parse()?,
            sub_sport,
            sig,
        })
    })
    .collect()
}

/// Marks activities on or after `from` (all when `None`) as stale. Returns
/// how many were marked.
pub fn mark_stale(conn: &Connection, athlete: AthleteId, from: Option<NaiveDate>) -> Result<usize> {
    let from = from.map_or("0000-01-01".to_string(), |d| d.to_string());
    Ok(conn.execute(
        "UPDATE activity SET metrics_sig = NULL WHERE athlete_id = ?1 AND local_date >= ?2",
        params![athlete, from],
    )?)
}

pub fn mark_activity_stale(conn: &Connection, id: ActivityId) -> Result<()> {
    conn.execute("UPDATE activity SET metrics_sig = NULL WHERE id = ?1", [id])?;
    Ok(())
}

/// One metric value of one activity, for trend charts and the PMC.
#[derive(Debug, Clone, PartialEq)]
pub struct MetricRow {
    pub activity_id: ActivityId,
    pub date: NaiveDate,
    pub sport: Sport,
    pub value: f64,
}

/// Values of `key` for activities in an inclusive date range, oldest first.
pub fn rows(
    conn: &Connection,
    athlete: AthleteId,
    key: &str,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
    sports: &[Sport],
) -> Result<Vec<MetricRow>> {
    let mut stmt = conn.prepare(
        "SELECT a.id, a.local_date, a.sport, m.value FROM metric_value m JOIN activity a ON a.id = m.activity_id
         WHERE a.athlete_id = ?1 AND a.staged = 0 AND m.metric_key = ?2 AND a.local_date >= ?3
           AND a.local_date <= ?4
         ORDER BY a.start_utc",
    )?;
    let from = from.map_or("0000-01-01".to_string(), |d| d.to_string());
    let to = to.map_or("9999-12-31".to_string(), |d| d.to_string());
    let rows = stmt.query_map(params![athlete, key, from, to], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, f64>(3)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (activity_id, date, sport, value) = row?;
        let sport: Sport = sport.parse()?;
        if sports.is_empty() || sports.contains(&sport) {
            let date = date
                .parse()
                .map_err(|_| crate::StoreError::Codec(format!("bad date {date}")))?;
            out.push(MetricRow {
                activity_id,
                date,
                sport,
                value,
            });
        }
    }
    Ok(out)
}

pub fn save_curves(
    conn: &Connection,
    id: ActivityId,
    curves: &[(Channel, Vec<f32>)],
) -> Result<()> {
    conn.execute("DELETE FROM mean_max WHERE activity_id = ?1", [id])?;
    let mut stmt = conn.prepare(
        "INSERT INTO mean_max (activity_id, channel, codec, data) VALUES (?1, ?2, ?3, ?4)",
    )?;
    for (channel, curve) in curves {
        stmt.execute(params![
            id,
            channel.as_str(),
            codec::F32_ZSTD,
            codec::encode(curve)?
        ])?;
    }
    Ok(())
}

/// A stored curve with its activity's date and sport.
#[derive(Debug, Clone, PartialEq)]
pub struct CurveRow {
    pub activity_id: ActivityId,
    pub date: NaiveDate,
    pub sport: Sport,
    /// The activity's own weight, if set.
    pub weight_kg: Option<f64>,
    pub curve: Vec<f32>,
}

/// Curves of `channel` for library activities in a date range, or of one
/// activity only (which may be staged).
pub fn curves(
    conn: &Connection,
    athlete: AthleteId,
    channel: Channel,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
    activity: Option<ActivityId>,
) -> Result<Vec<CurveRow>> {
    let mut stmt = conn.prepare(
        "SELECT a.id, a.local_date, a.sport, c.codec, c.data, a.weight_kg
         FROM mean_max c JOIN activity a ON a.id = c.activity_id
         WHERE a.athlete_id = ?1 AND c.channel = ?2 AND a.local_date >= ?3 AND a.local_date <= ?4
           AND ((?5 IS NULL AND a.staged = 0) OR a.id = ?5)
         ORDER BY a.start_utc",
    )?;
    let from = from.map_or("0000-01-01".to_string(), |d| d.to_string());
    let to = to.map_or("9999-12-31".to_string(), |d| d.to_string());
    let rows = stmt.query_map(
        params![athlete, channel.as_str(), from, to, activity],
        |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, Vec<u8>>(4)?,
                r.get::<_, Option<f64>>(5)?,
            ))
        },
    )?;
    let mut out = Vec::new();
    for row in rows {
        let (activity_id, date, sport, codec_name, data, weight_kg) = row?;
        out.push(CurveRow {
            activity_id,
            date: date
                .parse()
                .map_err(|_| crate::StoreError::Codec(format!("bad date {date}")))?,
            sport: sport.parse()?,
            weight_kg,
            curve: codec::decode(&codec_name, &data)?,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activities;
    use chrono::{TimeZone, Utc};

    #[test]
    fn caches_values_and_tracks_staleness() {
        let conn = crate::open_in_memory().unwrap();
        let start = Utc.with_ymd_and_hms(2025, 3, 10, 8, 0, 0).unwrap();
        let id = activities::insert(&conn, &activities::tests::sample(start, Sport::Bike)).unwrap();
        let sig = || -> Vec<Option<String>> {
            caches(&conn, 1)
                .unwrap()
                .into_iter()
                .map(|c| c.sig)
                .collect()
        };
        assert_eq!(sig(), vec![None]);
        assert_eq!(caches(&conn, 1).unwrap()[0].sport, Sport::Bike);

        save(&conn, id, &[("tss".into(), 80.0, 1)], "v1").unwrap();
        assert_eq!(sig(), vec![Some("v1".to_string())]);
        assert_eq!(for_activity(&conn, id).unwrap()["tss"], 80.0);

        let d = |day| NaiveDate::from_ymd_opt(2025, 3, day).unwrap();
        assert_eq!(
            rows(&conn, 1, "tss", Some(d(1)), Some(d(31)), &[]).unwrap()[0].value,
            80.0
        );
        assert!(
            rows(&conn, 1, "tss", None, None, &[Sport::Run])
                .unwrap()
                .is_empty()
        );

        assert_eq!(mark_stale(&conn, 1, Some(d(11))).unwrap(), 0);
        assert_eq!(mark_stale(&conn, 1, Some(d(10))).unwrap(), 1);
        assert_eq!(sig(), vec![None]);

        save_curves(&conn, id, &[(Channel::Power, vec![500.0, 400.0])]).unwrap();
        let c = curves(&conn, 1, Channel::Power, None, None, Some(id)).unwrap();
        assert_eq!(c[0].curve, vec![500.0, 400.0]);
        assert!(
            curves(&conn, 1, Channel::Hr, None, None, None)
                .unwrap()
                .is_empty()
        );

        // A staged activity shows its own curve but stays out of the rest.
        activities::set_stage(&conn, id, activities::Stage::Review).unwrap();
        assert!(rows(&conn, 1, "tss", None, None, &[]).unwrap().is_empty());
        assert!(
            curves(&conn, 1, Channel::Power, None, None, None)
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            curves(&conn, 1, Channel::Power, None, None, Some(id))
                .unwrap()
                .len(),
            1
        );
    }
}
