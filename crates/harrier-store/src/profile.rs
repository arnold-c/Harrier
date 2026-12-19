//! Athlete settings, body metrics, thresholds and zone sets.

use chrono::{NaiveDate, NaiveTime};
use harrier_core::{Athlete, AthleteId, BodyMetric, Profile, Sport, Threshold, ZoneSet};
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::{Result, StoreError};

fn date(s: String) -> rusqlite::Result<NaiveDate> {
    s.parse().map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
    })
}

fn sport(s: Option<String>) -> Result<Option<Sport>> {
    Ok(s.map(|s| s.parse()).transpose()?)
}

pub fn athlete(conn: &Connection, id: AthleteId) -> Result<Athlete> {
    let (a, priorities) = conn
        .query_row(
            "SELECT id, name, sex, birth_year, height_cm, default_weight_kg, zone_priority_json
             FROM athlete WHERE id = ?1",
            [id],
            |r| {
                Ok((
                    Athlete {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        sex: r.get(2)?,
                        birth_year: r.get(3)?,
                        height_cm: r.get(4)?,
                        default_weight_kg: r.get(5)?,
                        zone_priorities: Vec::new(),
                    },
                    r.get::<_, String>(6)?,
                ))
            },
        )
        .optional()?
        .ok_or_else(|| StoreError::NotFound(format!("athlete {id}")))?;
    Ok(Athlete {
        zone_priorities: serde_json::from_str(&priorities)?,
        ..a
    })
}

pub fn update_athlete(conn: &Connection, a: &Athlete) -> Result<()> {
    conn.execute(
        "UPDATE athlete SET name = ?2, sex = ?3, birth_year = ?4, height_cm = ?5, default_weight_kg = ?6,
           zone_priority_json = ?7 WHERE id = ?1",
        params![
            a.id,
            a.name,
            a.sex,
            a.birth_year,
            a.height_cm,
            a.default_weight_kg,
            serde_json::to_string(&a.zone_priorities)?,
        ],
    )?;
    Ok(())
}

// ---- body metrics -------------------------------------------------------

fn body_from_row(r: &Row) -> rusqlite::Result<BodyMetric> {
    Ok(BodyMetric {
        id: r.get(0)?,
        date: date(r.get(1)?)?,
        time: r
            .get::<_, Option<String>>(2)?
            .and_then(|t| t.parse::<NaiveTime>().ok()),
        kind: r.get(3)?,
        value: r.get(4)?,
        unit: r.get(5)?,
        source: r.get(6)?,
    })
}

/// Body metrics of the given kinds (all when empty) in an inclusive date
/// range, oldest first.
pub fn body_metrics(
    conn: &Connection,
    athlete: AthleteId,
    kinds: &[String],
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
) -> Result<Vec<BodyMetric>> {
    let mut stmt = conn.prepare(
        "SELECT id, local_date, local_time, kind, value, unit, source FROM body_metric
         WHERE athlete_id = ?1 AND local_date >= ?2 AND local_date <= ?3
         ORDER BY local_date, local_time",
    )?;
    let from = from.map_or("0000-01-01".into(), |d| d.to_string());
    let to = to.map_or("9999-12-31".into(), |d| d.to_string());
    let rows = stmt.query_map(params![athlete, from, to], body_from_row)?;
    let all = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(all
        .into_iter()
        .filter(|m| kinds.is_empty() || kinds.contains(&m.kind))
        .collect())
}

/// What happened to an upserted row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Upsert {
    Added(i64),
    Overwritten(i64),
    Skipped(i64),
}

/// Saves a body metric. An existing row for the same kind and date is
/// overwritten when `overwrite`, else left alone.
pub fn upsert_body_metric(
    conn: &Connection,
    athlete: AthleteId,
    m: &BodyMetric,
    overwrite: bool,
) -> Result<Upsert> {
    let existing: Option<i64> = match m.id {
        Some(id) => Some(id),
        None => conn
            .query_row(
                "SELECT id FROM body_metric WHERE athlete_id = ?1 AND kind = ?2 AND local_date = ?3",
                params![athlete, m.kind, m.date.to_string()],
                |r| r.get(0),
            )
            .optional()?,
    };
    let time = m.time.map(|t| t.format("%H:%M:%S").to_string());
    match existing {
        Some(id) if overwrite || m.id.is_some() => {
            conn.execute(
                "UPDATE body_metric SET local_date = ?2, local_time = ?3, kind = ?4, value = ?5, unit = ?6,
                   source = ?7 WHERE id = ?1",
                params![id, m.date.to_string(), time, m.kind, m.value, m.unit, m.source],
            )?;
            Ok(Upsert::Overwritten(id))
        }
        Some(id) => Ok(Upsert::Skipped(id)),
        None => {
            conn.execute(
                "INSERT INTO body_metric (athlete_id, local_date, local_time, kind, value, unit, source)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![athlete, m.date.to_string(), time, m.kind, m.value, m.unit, m.source],
            )?;
            Ok(Upsert::Added(conn.last_insert_rowid()))
        }
    }
}

pub fn delete_body_metric(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM body_metric WHERE id = ?1", [id])?;
    Ok(())
}

/// What [`sync_body_metrics`] changed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SyncChanges {
    pub added: u32,
    pub updated: u32,
    pub removed: u32,
    /// Days that already have a value from another source, left alone.
    pub skipped: u32,
    /// The first date added, updated or removed.
    pub earliest: Option<NaiveDate>,
}

impl SyncChanges {
    pub fn changed(&self) -> bool {
        self.earliest.is_some()
    }

    fn touch(&mut self, date: NaiveDate) {
        self.earliest = Some(self.earliest.map_or(date, |e| e.min(date)));
    }
}

/// Makes the `kind` values from `source` match `wanted` (one per day, in
/// `source`): adds new days, updates changed ones and removes days no
/// longer wanted. Days holding a value from another source are kept.
pub fn sync_body_metrics(
    conn: &Connection,
    athlete: AthleteId,
    kind: &str,
    source: &str,
    wanted: &[BodyMetric],
) -> Result<SyncChanges> {
    use std::collections::BTreeMap;

    let existing: BTreeMap<NaiveDate, BodyMetric> =
        body_metrics(conn, athlete, &[kind.to_string()], None, None)?
            .into_iter()
            .map(|m| (m.date, m))
            .collect();
    let same =
        |a: &BodyMetric, b: &BodyMetric| (a.value - b.value).abs() < 1e-9 && a.time == b.time;
    let mut changes = SyncChanges::default();
    let tx = conn.unchecked_transaction()?;
    for m in wanted {
        let m = BodyMetric {
            id: None,
            kind: kind.into(),
            source: source.into(),
            ..m.clone()
        };
        match existing.get(&m.date) {
            Some(old) if old.source != source => changes.skipped += 1,
            Some(old) if same(old, &m) => {}
            Some(old) => {
                let id = BodyMetric {
                    id: old.id,
                    ..m.clone()
                };
                upsert_body_metric(&tx, athlete, &id, true)?;
                changes.updated += 1;
                changes.touch(m.date);
            }
            None => {
                upsert_body_metric(&tx, athlete, &m, false)?;
                changes.added += 1;
                changes.touch(m.date);
            }
        }
    }
    for old in existing.values().filter(|o| o.source == source) {
        if !wanted.iter().any(|m| m.date == old.date) {
            delete_body_metric(&tx, old.id.unwrap_or_default())?;
            changes.removed += 1;
            changes.touch(old.date);
        }
    }
    tx.commit()?;
    Ok(changes)
}

// ---- thresholds -----------------------------------------------------------

pub fn thresholds(conn: &Connection, athlete: AthleteId) -> Result<Vec<Threshold>> {
    let mut stmt = conn.prepare(
        "SELECT id, sport, sub_sport, kind, value, valid_from, source FROM threshold
         WHERE athlete_id = ?1 ORDER BY valid_from, id",
    )?;
    let rows = stmt.query_map([athlete], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, f64>(4)?,
            date(r.get(5)?)?,
            r.get::<_, String>(6)?,
        ))
    })?;
    rows.map(|row| {
        let (id, s, sub_sport, kind, value, valid_from, source) = row?;
        Ok(Threshold {
            id: Some(id),
            sport: sport(s)?,
            sub_sport,
            kind: kind.parse()?,
            value,
            valid_from,
            source,
        })
    })
    .collect()
}

pub fn upsert_threshold(conn: &Connection, athlete: AthleteId, t: &Threshold) -> Result<i64> {
    let s = t.sport.map(|s| s.as_str());
    let from = t.valid_from.to_string();
    match t.id {
        Some(id) => {
            conn.execute(
                "UPDATE threshold SET sport = ?2, sub_sport = ?3, kind = ?4, value = ?5, valid_from = ?6,
                   source = ?7 WHERE id = ?1",
                params![id, s, t.sub_sport, t.kind.as_str(), t.value, from, t.source],
            )?;
            Ok(id)
        }
        None => {
            conn.execute(
                "INSERT INTO threshold (athlete_id, sport, sub_sport, kind, value, valid_from, source)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![athlete, s, t.sub_sport, t.kind.as_str(), t.value, from, t.source],
            )?;
            Ok(conn.last_insert_rowid())
        }
    }
}

pub fn delete_threshold(conn: &Connection, id: i64) -> Result<Option<Threshold>> {
    let all = conn
        .query_row(
            "SELECT athlete_id FROM threshold WHERE id = ?1",
            [id],
            |r| r.get::<_, i64>(0),
        )
        .optional()?;
    let Some(athlete) = all else { return Ok(None) };
    let found = thresholds(conn, athlete)?
        .into_iter()
        .find(|t| t.id == Some(id));
    conn.execute("DELETE FROM threshold WHERE id = ?1", [id])?;
    Ok(found)
}

// ---- zone sets --------------------------------------------------------------

pub fn zone_sets(conn: &Connection, athlete: AthleteId) -> Result<Vec<ZoneSet>> {
    let mut stmt = conn.prepare(
        "SELECT id, sport, sub_sport, kind, bounds_json, names_json, valid_from, source
         FROM zone_set WHERE athlete_id = ?1 ORDER BY valid_from, id",
    )?;
    let rows = stmt.query_map([athlete], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
            date(r.get(6)?)?,
            r.get::<_, String>(7)?,
        ))
    })?;
    rows.map(|row| {
        let (id, s, sub_sport, kind, bounds, names, valid_from, source) = row?;
        Ok(ZoneSet {
            id: Some(id),
            sport: sport(s)?,
            sub_sport,
            kind: kind.parse()?,
            bounds: serde_json::from_str(&bounds)?,
            names: serde_json::from_str(&names)?,
            valid_from,
            source,
        })
    })
    .collect()
}

pub fn upsert_zone_set(conn: &Connection, athlete: AthleteId, z: &ZoneSet) -> Result<i64> {
    let s = z.sport.map(|s| s.as_str());
    let bounds = serde_json::to_string(&z.bounds)?;
    let names = serde_json::to_string(&z.names)?;
    let from = z.valid_from.to_string();
    match z.id {
        Some(id) => {
            conn.execute(
                "UPDATE zone_set SET sport = ?2, sub_sport = ?3, kind = ?4, bounds_json = ?5,
                   names_json = ?6, valid_from = ?7, source = ?8 WHERE id = ?1",
                params![
                    id,
                    s,
                    z.sub_sport,
                    z.kind.as_str(),
                    bounds,
                    names,
                    from,
                    z.source
                ],
            )?;
            Ok(id)
        }
        None => {
            conn.execute(
                "INSERT INTO zone_set (athlete_id, sport, sub_sport, kind, bounds_json, names_json,
                   valid_from, source) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    athlete,
                    s,
                    z.sub_sport,
                    z.kind.as_str(),
                    bounds,
                    names,
                    from,
                    z.source
                ],
            )?;
            Ok(conn.last_insert_rowid())
        }
    }
}

pub fn delete_zone_set(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM zone_set WHERE id = ?1", [id])?;
    Ok(())
}

/// Loads everything dated about an athlete.
pub fn load_profile(conn: &Connection, athlete: AthleteId) -> Result<Profile> {
    let a = self::athlete(conn, athlete)?;
    Ok(Profile {
        sex: a.sex,
        default_weight_kg: a.default_weight_kg,
        height_cm: a.height_cm,
        thresholds: thresholds(conn, athlete)?,
        zone_sets: zone_sets(conn, athlete)?,
        weights: body_metrics(conn, athlete, &["weight".into()], None, None)?,
        trend_weights: Vec::new(),
        zone_priorities: a.zone_priorities,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use harrier_core::{ThresholdKind, ZoneBound, ZoneKind};

    fn d(m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2025, m, day).unwrap()
    }

    fn weight(date: NaiveDate, kg: f64) -> BodyMetric {
        BodyMetric {
            id: None,
            date,
            time: None,
            kind: "weight".into(),
            value: kg,
            unit: "kg".into(),
            source: "manual".into(),
        }
    }

    #[test]
    fn body_metrics_skip_or_overwrite_same_day() {
        let conn = crate::open_in_memory().unwrap();
        let Upsert::Added(id) =
            upsert_body_metric(&conn, 1, &weight(d(1, 1), 80.0), false).unwrap()
        else {
            panic!()
        };
        assert_eq!(
            upsert_body_metric(&conn, 1, &weight(d(1, 1), 81.0), false).unwrap(),
            Upsert::Skipped(id)
        );
        assert_eq!(
            upsert_body_metric(&conn, 1, &weight(d(1, 1), 82.0), true).unwrap(),
            Upsert::Overwritten(id)
        );
        upsert_body_metric(&conn, 1, &weight(d(1, 2), 79.0), false).unwrap();
        let all = body_metrics(&conn, 1, &[], None, None).unwrap();
        assert_eq!(
            all.iter().map(|m| m.value).collect::<Vec<_>>(),
            vec![82.0, 79.0]
        );
        let ranged = body_metrics(&conn, 1, &["weight".into()], Some(d(1, 2)), None).unwrap();
        assert_eq!(ranged.len(), 1);
        delete_body_metric(&conn, id).unwrap();
        assert_eq!(body_metrics(&conn, 1, &[], None, None).unwrap().len(), 1);
    }

    #[test]
    fn sync_follows_its_source_and_leaves_others_alone() {
        let conn = crate::open_in_memory().unwrap();
        let food = |date, kg| BodyMetric {
            source: "food".into(),
            ..weight(date, kg)
        };
        upsert_body_metric(&conn, 1, &weight(d(1, 2), 90.0), false).unwrap();
        let first = sync_body_metrics(
            &conn,
            1,
            "weight",
            "food",
            &[
                food(d(1, 1), 80.0),
                food(d(1, 2), 81.0),
                food(d(1, 3), 82.0),
            ],
        )
        .unwrap();
        assert_eq!(
            (first.added, first.skipped, first.earliest),
            (2, 1, Some(d(1, 1)))
        );

        let unchanged = sync_body_metrics(
            &conn,
            1,
            "weight",
            "food",
            &[food(d(1, 1), 80.0), food(d(1, 3), 82.0)],
        )
        .unwrap();
        assert!(!unchanged.changed());

        let edited = sync_body_metrics(&conn, 1, "weight", "food", &[food(d(1, 3), 81.5)]).unwrap();
        assert_eq!(
            (edited.updated, edited.removed, edited.earliest),
            (1, 1, Some(d(1, 1)))
        );
        let left: Vec<(f64, String)> = body_metrics(&conn, 1, &[], None, None)
            .unwrap()
            .into_iter()
            .map(|m| (m.value, m.source))
            .collect();
        assert_eq!(left, vec![(90.0, "manual".into()), (81.5, "food".into())]);
    }

    #[test]
    fn profile_round_trips() {
        let conn = crate::open_in_memory().unwrap();
        let mut a = athlete(&conn, 1).unwrap();
        a.default_weight_kg = Some(75.0);
        a.height_cm = Some(181.5);
        a.zone_priorities = vec![harrier_core::ZonePriority {
            sport: Some(Sport::Run),
            sub_sport: None,
            kinds: vec![ZoneKind::Pace, ZoneKind::Hr],
        }];
        update_athlete(&conn, &a).unwrap();
        assert_eq!(athlete(&conn, 1).unwrap(), a);

        let t = Threshold {
            id: None,
            sport: Some(Sport::Bike),
            sub_sport: None,
            kind: ThresholdKind::Ftp,
            value: 260.0,
            valid_from: d(2, 1),
            source: "manual".into(),
        };
        let tid = upsert_threshold(&conn, 1, &t).unwrap();
        let z = ZoneSet {
            id: None,
            sport: None,
            sub_sport: None,
            kind: ZoneKind::Hr,
            bounds: vec![
                ZoneBound::FLOOR,
                ZoneBound::percent(81.0, ThresholdKind::Lthr),
                ZoneBound::Fixed { value: 150.0 },
            ],
            names: vec!["Z1".into(), "Z2".into(), "Z3".into()],
            valid_from: d(1, 1),
            source: "manual".into(),
        };
        let zid = upsert_zone_set(&conn, 1, &z).unwrap();
        upsert_body_metric(&conn, 1, &weight(d(1, 10), 74.0), false).unwrap();

        let p = load_profile(&conn, 1).unwrap();
        assert_eq!(p.default_weight_kg, Some(75.0));
        assert_eq!(
            p.zone_order(Sport::Run, None),
            [ZoneKind::Pace, ZoneKind::Hr]
        );
        assert_eq!(
            p.thresholds,
            vec![Threshold {
                id: Some(tid),
                ..t.clone()
            }]
        );
        assert_eq!(p.zone_sets, vec![ZoneSet { id: Some(zid), ..z }]);
        assert_eq!(p.weight(d(3, 1)).unwrap().kg, 74.0);

        let changed = Threshold {
            id: Some(tid),
            value: 270.0,
            ..t
        };
        upsert_threshold(&conn, 1, &changed).unwrap();
        assert_eq!(thresholds(&conn, 1).unwrap()[0].value, 270.0);
        assert_eq!(delete_threshold(&conn, tid).unwrap().unwrap().value, 270.0);
        assert!(thresholds(&conn, 1).unwrap().is_empty());
    }
}
