//! Activity summary rows and their laps.

use chrono::{DateTime, NaiveDate, Utc};
use harrier_core::activity::local_date;
use harrier_core::{Activity, ActivityId, AthleteId, Lap, NewActivity, Sport};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{Result, StoreError};

/// Narrows an activity listing. Empty fields do not filter.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct ActivityFilter {
    /// Matched against the name and notes.
    pub text: Option<String>,
    pub sports: Vec<Sport>,
    /// Sub-sports by their FIT names, such as `road` or `commuting`.
    pub sub_sports: Vec<String>,
    /// Inclusive local dates.
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
    /// Only activities marked as tests.
    pub tests_only: bool,
}

/// Fields the user can edit on an existing activity. `None` leaves a field
/// unchanged.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct ActivityPatch {
    pub name: Option<String>,
    pub sport: Option<Sport>,
    /// `null` clears the sub-sport; leaving it out keeps it.
    #[serde(deserialize_with = "double_option")]
    #[specta(type = Option<String>, optional)]
    pub sub_sport: Option<Option<String>>,
    /// `null` clears the RPE; leaving it out keeps it.
    #[serde(deserialize_with = "double_option")]
    #[specta(type = Option<f64>, optional)]
    pub rpe: Option<Option<f64>>,
    pub notes_md: Option<String>,
    pub is_test: Option<bool>,
}

/// Tells a present `null` (clear) apart from a missing field (keep).
fn double_option<'de, T, D>(d: D) -> std::result::Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

const COLUMNS: &str = "id, athlete_id, start_utc, tz_offset_s, sport, sub_sport, name, \
    duration_s, moving_s, distance_m, ascent_m, device, format, file_hash, source_path, \
    rpe, notes_md, manual, is_test";

fn from_row(row: &Row) -> rusqlite::Result<(Activity, String, String)> {
    let start: i64 = row.get(2)?;
    let fields = NewActivity {
        athlete_id: row.get(1)?,
        start_utc: DateTime::<Utc>::from_timestamp(start, 0).unwrap_or_default(),
        tz_offset_s: row.get(3)?,
        sport: Sport::Other,
        sub_sport: row.get(5)?,
        name: row.get(6)?,
        duration_s: row.get(7)?,
        moving_s: row.get(8)?,
        distance_m: row.get(9)?,
        ascent_m: row.get(10)?,
        device: row.get(11)?,
        format: harrier_core::SourceFormat::Manual,
        file_hash: row.get(13)?,
        source_path: row.get(14)?,
        rpe: row.get(15)?,
        notes_md: row.get(16)?,
        manual: row.get(17)?,
        is_test: row.get(18)?,
    };
    Ok((
        Activity {
            id: row.get(0)?,
            fields,
        },
        row.get(4)?,
        row.get(12)?,
    ))
}

/// Finishes a row read by parsing its enum columns.
fn parse((mut a, sport, format): (Activity, String, String)) -> Result<Activity> {
    a.fields.sport = sport.parse()?;
    a.fields.format = format.parse()?;
    Ok(a)
}

pub fn insert(conn: &Connection, a: &NewActivity) -> Result<ActivityId> {
    conn.execute(
        "INSERT INTO activity (athlete_id, start_utc, tz_offset_s, local_date, sport, sub_sport,
           name, duration_s, moving_s, distance_m, ascent_m, device, format, file_hash,
           source_path, rpe, notes_md, manual, is_test)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)",
        params![
            a.athlete_id,
            a.start_utc.timestamp(),
            a.tz_offset_s,
            local_date(a.start_utc, a.tz_offset_s).to_string(),
            a.sport.as_str(),
            a.sub_sport,
            a.name,
            a.duration_s,
            a.moving_s,
            a.distance_m,
            a.ascent_m,
            a.device,
            a.format.as_str(),
            a.file_hash,
            a.source_path,
            a.rpe,
            a.notes_md,
            a.manual,
            a.is_test,
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn get(conn: &Connection, id: ActivityId) -> Result<Activity> {
    let row = conn
        .query_row(
            &format!("SELECT {COLUMNS} FROM activity WHERE id = ?1"),
            [id],
            from_row,
        )
        .optional()?
        .ok_or_else(|| StoreError::NotFound(format!("activity {id}")))?;
    parse(row)
}

pub fn delete(conn: &Connection, id: ActivityId) -> Result<()> {
    conn.execute("DELETE FROM activity WHERE id = ?1", [id])?;
    Ok(())
}

pub fn update(conn: &Connection, id: ActivityId, patch: &ActivityPatch) -> Result<Activity> {
    let mut a = get(conn, id)?.fields;
    if let Some(v) = &patch.name {
        a.name = v.clone();
    }
    if let Some(v) = patch.sport {
        a.sport = v;
    }
    if let Some(v) = &patch.sub_sport {
        a.sub_sport = v.clone();
    }
    if let Some(v) = patch.rpe {
        a.rpe = v;
    }
    if let Some(v) = &patch.notes_md {
        a.notes_md = v.clone();
    }
    if let Some(v) = patch.is_test {
        a.is_test = v;
    }
    conn.execute(
        "UPDATE activity SET name = ?2, sport = ?3, sub_sport = ?4, rpe = ?5, notes_md = ?6,
           is_test = ?7 WHERE id = ?1",
        params![
            id,
            a.name,
            a.sport.as_str(),
            a.sub_sport,
            a.rpe,
            a.notes_md,
            a.is_test
        ],
    )?;
    get(conn, id)
}

/// Lists activities, newest first.
pub fn list(conn: &Connection, athlete: AthleteId, f: &ActivityFilter) -> Result<Vec<Activity>> {
    let mut sql = format!("SELECT {COLUMNS} FROM activity WHERE athlete_id = ?");
    let mut args: Vec<rusqlite::types::Value> = vec![athlete.into()];
    if let Some(text) = f.text.as_deref().filter(|t| !t.trim().is_empty()) {
        sql.push_str(" AND (name LIKE ? OR notes_md LIKE ?)");
        let pattern = format!("%{}%", text.trim());
        args.push(pattern.clone().into());
        args.push(pattern.into());
    }
    if !f.sports.is_empty() {
        let marks = vec!["?"; f.sports.len()].join(", ");
        sql.push_str(&format!(" AND sport IN ({marks})"));
        args.extend(f.sports.iter().map(|s| s.as_str().to_string().into()));
    }
    if !f.sub_sports.is_empty() {
        let marks = vec!["?"; f.sub_sports.len()].join(", ");
        sql.push_str(&format!(" AND sub_sport IN ({marks})"));
        args.extend(f.sub_sports.iter().map(|s| s.clone().into()));
    }
    if let Some(from) = f.from {
        sql.push_str(" AND local_date >= ?");
        args.push(from.to_string().into());
    }
    if f.tests_only {
        sql.push_str(" AND is_test = 1");
    }
    if let Some(to) = f.to {
        sql.push_str(" AND local_date <= ?");
        args.push(to.to_string().into());
    }
    sql.push_str(" ORDER BY start_utc DESC LIMIT ? OFFSET ?");
    args.push(f.limit.map_or(-1, i64::from).into());
    args.push(i64::from(f.offset.unwrap_or(0)).into());

    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(rusqlite::params_from_iter(args), from_row)?;
    rows.map(|r| parse(r?)).collect()
}

pub fn find_by_hash(
    conn: &Connection,
    athlete: AthleteId,
    hash: &str,
) -> Result<Option<ActivityId>> {
    Ok(conn
        .query_row(
            "SELECT id FROM activity WHERE athlete_id = ?1 AND file_hash = ?2",
            params![athlete, hash],
            |r| r.get(0),
        )
        .optional()?)
}

/// Activities of `sport` starting within `window_s` seconds of `start`.
pub fn find_near(
    conn: &Connection,
    athlete: AthleteId,
    start: DateTime<Utc>,
    window_s: i64,
) -> Result<Vec<Activity>> {
    let t = start.timestamp();
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM activity
         WHERE athlete_id = ?1 AND start_utc BETWEEN ?2 AND ?3 ORDER BY start_utc"
    ))?;
    let rows = stmt.query_map(params![athlete, t - window_s, t + window_s], from_row)?;
    rows.map(|r| parse(r?)).collect()
}

pub fn insert_laps(conn: &Connection, id: ActivityId, laps: &[Lap]) -> Result<()> {
    conn.execute("DELETE FROM lap WHERE activity_id = ?1", [id])?;
    let mut stmt = conn.prepare(
        "INSERT INTO lap (activity_id, idx, start_s, end_s, trigger) VALUES (?1, ?2, ?3, ?4, ?5)",
    )?;
    for lap in laps {
        stmt.execute(params![id, lap.idx, lap.start_s, lap.end_s, lap.trigger])?;
    }
    Ok(())
}

pub fn laps(conn: &Connection, id: ActivityId) -> Result<Vec<Lap>> {
    let mut stmt = conn.prepare(
        "SELECT idx, start_s, end_s, trigger FROM lap WHERE activity_id = ?1 ORDER BY idx",
    )?;
    let rows = stmt.query_map([id], |r| {
        Ok(Lap {
            idx: r.get(0)?,
            start_s: r.get(1)?,
            end_s: r.get(2)?,
            trigger: r.get(3)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use chrono::TimeZone;
    use harrier_core::SourceFormat;

    pub fn sample(start: DateTime<Utc>, sport: Sport) -> NewActivity {
        NewActivity {
            athlete_id: crate::DEFAULT_ATHLETE,
            start_utc: start,
            tz_offset_s: 3600,
            sport,
            sub_sport: None,
            name: "Morning ride".into(),
            duration_s: 3600.0,
            moving_s: 3500.0,
            distance_m: Some(30_000.0),
            ascent_m: Some(250.0),
            device: Some("Edge".into()),
            format: SourceFormat::Fit,
            file_hash: Some(format!("hash-{}", start.timestamp())),
            source_path: None,
            rpe: None,
            notes_md: String::new(),
            manual: false,
            is_test: false,
        }
    }

    fn at(d: u32, h: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2025, 3, d, h, 0, 0).unwrap()
    }

    #[test]
    fn inserts_and_reads_back() {
        let conn = crate::open_in_memory().unwrap();
        let a = sample(at(1, 8), Sport::Bike);
        let id = insert(&conn, &a).unwrap();
        assert_eq!(get(&conn, id).unwrap().fields, a);
        assert_eq!(
            find_by_hash(&conn, 1, a.file_hash.as_deref().unwrap()).unwrap(),
            Some(id)
        );
    }

    #[test]
    fn lists_with_filters_newest_first() {
        let conn = crate::open_in_memory().unwrap();
        insert(&conn, &sample(at(1, 8), Sport::Bike)).unwrap();
        let mut run = sample(at(2, 8), Sport::Run);
        run.name = "Tempo run".into();
        insert(&conn, &run).unwrap();
        let mut commute = sample(at(3, 8), Sport::Bike);
        commute.sub_sport = Some("commuting".into());
        insert(&conn, &commute).unwrap();

        let all = list(&conn, 1, &ActivityFilter::default()).unwrap();
        assert_eq!(all.len(), 3);
        assert!(all[0].fields.start_utc > all[1].fields.start_utc);

        let bikes = ActivityFilter {
            sports: vec![Sport::Bike],
            ..Default::default()
        };
        assert_eq!(list(&conn, 1, &bikes).unwrap().len(), 2);

        let commutes = ActivityFilter {
            sports: vec![Sport::Bike],
            sub_sports: vec!["commuting".into()],
            ..Default::default()
        };
        let found = list(&conn, 1, &commutes).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].fields.sub_sport.as_deref(), Some("commuting"));

        let text = ActivityFilter {
            text: Some("tempo".into()),
            ..Default::default()
        };
        assert_eq!(list(&conn, 1, &text).unwrap()[0].fields.sport, Sport::Run);

        let range = ActivityFilter {
            from: NaiveDate::from_ymd_opt(2025, 3, 2),
            to: NaiveDate::from_ymd_opt(2025, 3, 2),
            ..Default::default()
        };
        assert_eq!(list(&conn, 1, &range).unwrap().len(), 1);
    }

    #[test]
    fn patch_json_tells_null_from_missing() {
        let keep: ActivityPatch = serde_json::from_str(r#"{"name": "x"}"#).unwrap();
        assert_eq!((keep.rpe, keep.sub_sport), (None, None));
        let clear: ActivityPatch = serde_json::from_str(r#"{"rpe": null}"#).unwrap();
        assert_eq!(clear.rpe, Some(None));
        let set: ActivityPatch = serde_json::from_str(r#"{"rpe": 6}"#).unwrap();
        assert_eq!(set.rpe, Some(Some(6.0)));
    }

    #[test]
    fn patches_fields() {
        let conn = crate::open_in_memory().unwrap();
        let id = insert(&conn, &sample(at(1, 8), Sport::Bike)).unwrap();
        let patch = ActivityPatch {
            notes_md: Some("legs *heavy*".into()),
            rpe: Some(Some(7.0)),
            is_test: Some(true),
            ..Default::default()
        };
        let a = update(&conn, id, &patch).unwrap();
        assert_eq!(a.fields.notes_md, "legs *heavy*");
        assert_eq!(a.fields.rpe, Some(7.0));
        assert!(a.fields.is_test);
        assert_eq!(a.fields.name, "Morning ride");
    }

    #[test]
    fn finds_near_and_deletes_with_laps() {
        let conn = crate::open_in_memory().unwrap();
        let id = insert(&conn, &sample(at(1, 8), Sport::Bike)).unwrap();
        let laps_in = vec![Lap {
            idx: 0,
            start_s: 0.0,
            end_s: 60.0,
            trigger: Some("manual".into()),
        }];
        insert_laps(&conn, id, &laps_in).unwrap();
        assert_eq!(laps(&conn, id).unwrap(), laps_in);
        assert_eq!(
            find_near(&conn, 1, at(1, 8) + chrono::Duration::seconds(30), 60)
                .unwrap()
                .len(),
            1
        );
        delete(&conn, id).unwrap();
        assert!(get(&conn, id).is_err());
        assert!(laps(&conn, id).unwrap().is_empty());
    }
}
