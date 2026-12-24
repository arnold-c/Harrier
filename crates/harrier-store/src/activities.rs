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
    /// Every word must appear in the name, notes, workout code, sub-sport,
    /// a place, a keyword or the name of the activity's group.
    pub text: Option<String>,
    pub sports: Vec<Sport>,
    /// Sub-sports by their FIT names, such as `road` or `commuting`.
    pub sub_sports: Vec<String>,
    /// Whole RPE values; an RPE of 6.5 counts as 7.
    pub rpes: Vec<u8>,
    /// Training zones, 1 to 7.
    pub workout_zones: Vec<u8>,
    /// Every word must appear in the workout code.
    pub workout_code: Option<String>,
    /// Inclusive local dates.
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
    /// Only activities marked as tests.
    pub tests_only: bool,
    /// Only activities that match at least one unconfirmed segment.
    pub unconfirmed_segments_only: bool,
    /// Include activities hidden for a merge.
    pub with_hidden: bool,
    /// Leave out library activities, as when listing only hidden ones.
    pub without_active: bool,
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
    /// The user's own sport by its key; `null` or blank makes it the
    /// built-in `sport` again; leaving it out keeps it.
    #[serde(deserialize_with = "double_option")]
    #[specta(type = Option<String>, optional)]
    pub custom_sport: Option<Option<String>>,
    /// `null` clears the RPE; leaving it out keeps it.
    #[serde(deserialize_with = "double_option")]
    #[specta(type = Option<f64>, optional)]
    pub rpe: Option<Option<f64>>,
    /// `null` clears the weight, so the weight entries apply; leaving it
    /// out keeps it.
    #[serde(deserialize_with = "double_option")]
    #[specta(type = Option<f64>, optional)]
    pub weight_kg: Option<Option<f64>>,
    /// `null` clears the zone; leaving it out keeps it.
    #[serde(deserialize_with = "double_option")]
    #[specta(type = Option<u8>, optional)]
    pub workout_zone: Option<Option<u8>>,
    /// `null` or blank text clears the code; leaving it out keeps it.
    #[serde(deserialize_with = "double_option")]
    #[specta(type = Option<String>, optional)]
    pub workout_code: Option<Option<String>>,
    /// Replaces the activity's keywords when present.
    pub keywords: Option<Vec<String>>,
    pub notes_md: Option<String>,
    pub is_test: Option<bool>,
}

/// Training zones run from 1 to this, as in the 7-zone systems.
pub const WORKOUT_ZONES: u8 = 7;

/// Where an activity stands: in the library, or waiting outside it.
/// Activities outside the library can be shown and edited like any other,
/// but listings, the calendar, search and aggregates leave them out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Library,
    /// Read by the auto-import; waits for the user to accept it.
    Review,
    /// A merge being previewed; deleted unless the merge is committed.
    MergePreview,
    /// Built from an activity group's parts for the group's page.
    Group,
    /// Merged into another activity, and hidden while that merge stands so
    /// it can be undone (see `merges`).
    Merged,
}

impl Stage {
    pub(crate) fn code(self) -> i64 {
        match self {
            Stage::Library => 0,
            Stage::Review => 1,
            Stage::MergePreview => 2,
            Stage::Group => 3,
            Stage::Merged => 4,
        }
    }

    pub(crate) fn from_code(code: i64) -> Result<Self> {
        match code {
            0 => Ok(Stage::Library),
            1 => Ok(Stage::Review),
            2 => Ok(Stage::MergePreview),
            3 => Ok(Stage::Group),
            4 => Ok(Stage::Merged),
            _ => Err(StoreError::Invalid(format!("unknown stage {code}"))),
        }
    }
}

/// A workout code on one line with single spaces; `None` when blank.
fn tidy_code(code: &str) -> Option<String> {
    let tidy = code.split_whitespace().collect::<Vec<_>>().join(" ");
    (!tidy.is_empty()).then_some(tidy)
}

/// A custom sport's key trimmed; `None` when blank.
fn tidy_sport_key(key: &str) -> Option<String> {
    let tidy = key.trim();
    (!tidy.is_empty()).then(|| tidy.to_string())
}

/// A `LIKE … ESCAPE '\'` pattern matching `word` anywhere.
fn contains(word: &str) -> String {
    let escaped: String = word
        .chars()
        .flat_map(|c| match c {
            '\\' | '%' | '_' => vec!['\\', c],
            c => vec![c],
        })
        .collect();
    format!("%{escaped}%")
}

/// Tells a present `null` (clear) apart from a missing field (keep).
fn double_option<'de, T, D>(d: D) -> std::result::Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    Option::<T>::deserialize(d).map(Some)
}

/// Trims, removes blank entries, and deduplicates keywords case-insensitively.
pub fn clean_keywords(keywords: &[String]) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for k in keywords {
        let trimmed = k.split_whitespace().collect::<Vec<_>>().join(" ");
        if !trimmed.is_empty() && seen.insert(trimmed.to_ascii_lowercase()) {
            out.push(trimmed);
        }
    }
    out
}

const COLUMNS: &str = "id, athlete_id, start_utc, tz_offset_s, sport, sub_sport, name, \
    duration_s, moving_s, distance_m, ascent_m, device, format, file_hash, source_path, \
    rpe, notes_md, manual, is_test, workout_zone, workout_code, places_json, weight_kg, \
    keywords_json, edited_fields_json, custom_sport, \
    (SELECT json_group_array(equipment_id) FROM (SELECT equipment_id FROM activity_equipment \
      WHERE activity_id = activity.id AND equipment_id IS NOT NULL ORDER BY category)), staged";

/// A row with its enum and JSON columns still as text; see [`parse`].
type RawRow = (
    Activity,
    String,
    String,
    Option<String>,
    String,
    String,
    String,
);

fn from_row(row: &Row) -> rusqlite::Result<RawRow> {
    let start: i64 = row.get(2)?;
    let fields = NewActivity {
        athlete_id: row.get(1)?,
        start_utc: DateTime::<Utc>::from_timestamp(start, 0).unwrap_or_default(),
        tz_offset_s: row.get(3)?,
        sport: Sport::Other,
        sub_sport: row.get(5)?,
        custom_sport: row.get(25)?,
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
        weight_kg: row.get(22)?,
        workout_zone: row.get(19)?,
        workout_code: row.get(20)?,
        keywords: Vec::new(),
        places: Vec::new(),
        notes_md: row.get(16)?,
        manual: row.get(17)?,
        is_test: row.get(18)?,
        edited_fields: Vec::new(),
    };
    Ok((
        Activity {
            id: row.get(0)?,
            equipment_ids: Vec::new(),
            hidden: row.get::<_, i64>(27)? == Stage::Merged.code(),
            fields,
        },
        row.get(4)?,
        row.get(12)?,
        row.get(21)?,
        row.get(23)?,
        row.get(24)?,
        row.get(26)?,
    ))
}

/// Finishes a row read by parsing its enum and JSON columns.
fn parse((mut a, sport, format, places, keywords, edited, equipment): RawRow) -> Result<Activity> {
    a.fields.sport = sport.parse()?;
    a.fields.format = format.parse()?;
    a.fields.places = places
        .map(|p| serde_json::from_str(&p))
        .transpose()?
        .unwrap_or_default();
    a.fields.keywords = serde_json::from_str(&keywords).unwrap_or_default();
    a.fields.edited_fields = serde_json::from_str(&edited).unwrap_or_default();
    a.equipment_ids = serde_json::from_str(&equipment)?;
    Ok(a)
}

pub fn insert(conn: &Connection, a: &NewActivity) -> Result<ActivityId> {
    let keywords = clean_keywords(&a.keywords);
    let edited = clean_keywords(&a.edited_fields);
    conn.execute(
        "INSERT INTO activity (athlete_id, start_utc, tz_offset_s, local_date, sport, sub_sport,
           name, duration_s, moving_s, distance_m, ascent_m, device, format, file_hash,
           source_path, rpe, notes_md, manual, is_test, workout_zone, workout_code, places_json,
           weight_kg, keywords_json, edited_fields_json, custom_sport)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19,
           ?20, ?21, ?22, ?23, ?24, ?25, ?26)",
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
            a.workout_zone,
            a.workout_code.as_deref().and_then(tidy_code),
            serde_json::to_string(&a.places)?,
            a.weight_kg,
            serde_json::to_string(&keywords)?,
            serde_json::to_string(&edited)?,
            a.custom_sport.as_deref().and_then(tidy_sport_key),
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

/// Replaces what was read from an activity's recording (its start, totals,
/// device and places) with `a`'s, keeping what the user gives it (title,
/// sport, RPE, notes and the rest).
pub fn set_recorded(conn: &Connection, id: ActivityId, a: &NewActivity) -> Result<()> {
    conn.execute(
        "UPDATE activity SET start_utc = ?2, tz_offset_s = ?3, local_date = ?4, duration_s = ?5,
           moving_s = ?6, distance_m = ?7, ascent_m = ?8, device = ?9, places_json = ?10
         WHERE id = ?1",
        params![
            id,
            a.start_utc.timestamp(),
            a.tz_offset_s,
            local_date(a.start_utc, a.tz_offset_s).to_string(),
            a.duration_s,
            a.moving_s,
            a.distance_m,
            a.ascent_m,
            a.device,
            serde_json::to_string(&a.places)?,
        ],
    )?;
    Ok(())
}

/// Sets the activity's distance, as worked out from streams edited by hand.
pub fn set_distance(conn: &Connection, id: ActivityId, distance_m: Option<f64>) -> Result<()> {
    conn.execute(
        "UPDATE activity SET distance_m = ?2 WHERE id = ?1",
        params![id, distance_m],
    )?;
    Ok(())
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

pub fn stage(conn: &Connection, id: ActivityId) -> Result<Stage> {
    let code: i64 = conn
        .query_row("SELECT staged FROM activity WHERE id = ?1", [id], |r| {
            r.get(0)
        })
        .optional()?
        .ok_or_else(|| StoreError::NotFound(format!("activity {id}")))?;
    Stage::from_code(code)
}

pub fn set_stage(conn: &Connection, id: ActivityId, stage: Stage) -> Result<()> {
    conn.execute(
        "UPDATE activity SET staged = ?2 WHERE id = ?1",
        params![id, stage.code()],
    )?;
    Ok(())
}

/// Activities waiting outside the library at `stage`, oldest first.
pub fn staged(conn: &Connection, athlete: AthleteId, stage: Stage) -> Result<Vec<Activity>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM activity WHERE athlete_id = ?1 AND staged = ?2 ORDER BY start_utc, id"
    ))?;
    let rows = stmt.query_map(params![athlete, stage.code()], from_row)?;
    rows.map(|r| parse(r?)).collect()
}

/// Records where the file with `file_hash` now is, on every activity
/// that came from it.
pub fn set_file_path(
    conn: &Connection,
    athlete: AthleteId,
    file_hash: &str,
    path: &str,
) -> Result<()> {
    conn.execute(
        "UPDATE activity SET source_path = ?3 WHERE athlete_id = ?1
           AND (file_hash = ?2 OR substr(file_hash, 1, length(?2) + 1) = ?2 || '#')",
        params![athlete, file_hash, path],
    )?;
    Ok(())
}

/// Where each file activities came from was last seen: the whole-file
/// hash, the recorded path and the format, one row per file.
pub fn file_sources(
    conn: &Connection,
    athlete: AthleteId,
) -> Result<Vec<(String, Option<String>, harrier_core::SourceFormat)>> {
    let mut stmt = conn.prepare(
        "SELECT file_hash, source_path, format FROM activity
         WHERE athlete_id = ?1 AND file_hash IS NOT NULL ORDER BY id",
    )?;
    let rows = stmt.query_map([athlete], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, String>(2)?,
        ))
    })?;
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for row in rows {
        let (hash, path, format) = row?;
        let whole = hash
            .split_once('#')
            .map_or(hash.as_str(), |(h, _)| h)
            .to_string();
        if seen.insert(whole.clone()) {
            out.push((whole, path, format.parse()?));
        }
    }
    Ok(out)
}

/// An activity, in the library or staged, that came from the file with
/// `file_hash` (an activity of a file with several has `<hash>#<index>`).
pub fn find_file(
    conn: &Connection,
    athlete: AthleteId,
    file_hash: &str,
) -> Result<Option<ActivityId>> {
    Ok(conn
        .query_row(
            "SELECT id FROM activity WHERE athlete_id = ?1
               AND (file_hash = ?2 OR substr(file_hash, 1, length(?2) + 1) = ?2 || '#')
             ORDER BY id LIMIT 1",
            params![athlete, file_hash],
            |r| r.get(0),
        )
        .optional()?)
}

pub fn update(conn: &Connection, id: ActivityId, patch: &ActivityPatch) -> Result<Activity> {
    apply(conn, id, patch, true)
}

/// Applies `patch` as data read from a file rather than the user's edits:
/// the fields are not marked as edited.
pub fn fill(conn: &Connection, id: ActivityId, patch: &ActivityPatch) -> Result<Activity> {
    apply(conn, id, patch, false)
}

/// Applies `patch`; with `as_edit`, marks the fields it changes as edited.
fn apply(
    conn: &Connection,
    id: ActivityId,
    patch: &ActivityPatch,
    as_edit: bool,
) -> Result<Activity> {
    let mut a = get(conn, id)?.fields;
    let mark = |edited: &mut Vec<String>, key: &str| {
        if as_edit && !edited.iter().any(|k| k == key) {
            edited.push(key.to_string());
        }
    };
    if let Some(v) = &patch.name
        && *v != a.name
    {
        a.name = v.clone();
        mark(&mut a.edited_fields, "name");
    }
    if let Some(v) = patch.sport
        && v != a.sport
    {
        a.sport = v;
        mark(&mut a.edited_fields, "sport");
    }
    if let Some(v) = &patch.sub_sport
        && *v != a.sub_sport
    {
        a.sub_sport = v.clone();
        mark(&mut a.edited_fields, "sport");
    }
    if let Some(v) = &patch.custom_sport {
        let next = v.as_deref().and_then(tidy_sport_key);
        if next != a.custom_sport {
            a.custom_sport = next;
            mark(&mut a.edited_fields, "sport");
        }
    }
    if let Some(v) = patch.rpe
        && v != a.rpe
    {
        a.rpe = v;
        mark(&mut a.edited_fields, "rpe");
    }
    if let Some(v) = patch.weight_kg {
        if v.is_some_and(|kg| !(kg.is_finite() && kg > 0.0)) {
            return Err(StoreError::Invalid("a weight must be above zero".into()));
        }
        if v != a.weight_kg {
            a.weight_kg = v;
            mark(&mut a.edited_fields, "weight");
        }
    }
    if let Some(v) = patch.workout_zone {
        if v.is_some_and(|z| !(1..=WORKOUT_ZONES).contains(&z)) {
            return Err(StoreError::Invalid(format!(
                "training zones run from 1 to {WORKOUT_ZONES}"
            )));
        }
        if v != a.workout_zone {
            a.workout_zone = v;
            mark(&mut a.edited_fields, "workout_zone");
        }
    }
    if let Some(v) = &patch.workout_code {
        let next = v.as_deref().and_then(tidy_code);
        if next != a.workout_code {
            a.workout_code = next;
            mark(&mut a.edited_fields, "workout_code");
        }
    }
    if let Some(v) = &patch.keywords {
        let next = clean_keywords(v);
        if next != a.keywords {
            a.keywords = next;
            mark(&mut a.edited_fields, "keywords");
        }
    }
    if let Some(v) = &patch.notes_md
        && *v != a.notes_md
    {
        a.notes_md = v.clone();
        mark(&mut a.edited_fields, "notes");
    }
    if let Some(v) = patch.is_test
        && v != a.is_test
    {
        a.is_test = v;
        mark(&mut a.edited_fields, "is_test");
    }
    conn.execute(
        "UPDATE activity SET name = ?2, sport = ?3, sub_sport = ?4, rpe = ?5, notes_md = ?6,
           is_test = ?7, workout_zone = ?8, workout_code = ?9, weight_kg = ?10,
           keywords_json = ?11, edited_fields_json = ?12, custom_sport = ?13 WHERE id = ?1",
        params![
            id,
            a.name,
            a.sport.as_str(),
            a.sub_sport,
            a.rpe,
            a.notes_md,
            a.is_test,
            a.workout_zone,
            a.workout_code,
            a.weight_kg,
            serde_json::to_string(&a.keywords)?,
            serde_json::to_string(&a.edited_fields)?,
            a.custom_sport,
        ],
    )?;
    get(conn, id)
}

/// Activities whose places have not been looked up yet.
pub fn unplaced(conn: &Connection, athlete: AthleteId) -> Result<Vec<ActivityId>> {
    let mut stmt = conn.prepare(
        "SELECT id FROM activity WHERE athlete_id = ?1 AND places_json IS NULL ORDER BY id",
    )?;
    let rows = stmt.query_map([athlete], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Records the places an activity's route passes.
pub fn set_places(conn: &Connection, id: ActivityId, places: &[String]) -> Result<()> {
    conn.execute(
        "UPDATE activity SET places_json = ?2 WHERE id = ?1",
        params![id, serde_json::to_string(places)?],
    )?;
    Ok(())
}

/// Activities whose streams an importer older than `version` read.
pub fn read_before(conn: &Connection, athlete: AthleteId, version: u32) -> Result<Vec<ActivityId>> {
    let mut stmt = conn.prepare(
        "SELECT id FROM activity WHERE athlete_id = ?1 AND reader_version < ?2 ORDER BY id",
    )?;
    let rows = stmt.query_map(params![athlete, version], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Records the importer version that read an activity's streams.
pub fn set_reader_version(conn: &Connection, id: ActivityId, version: u32) -> Result<()> {
    conn.execute(
        "UPDATE activity SET reader_version = ?2 WHERE id = ?1",
        params![id, version],
    )?;
    Ok(())
}

/// The workout codes in use, the most used first, then the most recent.
pub fn workout_codes(conn: &Connection, athlete: AthleteId) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT workout_code FROM activity
         WHERE athlete_id = ?1 AND staged = 0 AND workout_code IS NOT NULL
         GROUP BY workout_code ORDER BY COUNT(*) DESC, MAX(start_utc) DESC",
    )?;
    let rows = stmt.query_map([athlete], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Lists library activities, newest first; with `with_hidden`, those
/// hidden for a merge too (only those, with `without_active`).
pub fn list(conn: &Connection, athlete: AthleteId, f: &ActivityFilter) -> Result<Vec<Activity>> {
    let stages: Vec<String> = [
        (!f.without_active).then(|| Stage::Library.code()),
        f.with_hidden.then(|| Stage::Merged.code()),
    ]
    .into_iter()
    .flatten()
    .map(|c| c.to_string())
    .collect();
    let stages = if stages.is_empty() {
        "NULL".to_string()
    } else {
        stages.join(", ")
    };
    let mut sql =
        format!("SELECT {COLUMNS} FROM activity WHERE athlete_id = ? AND staged IN ({stages})");
    let mut args: Vec<rusqlite::types::Value> = vec![athlete.into()];
    // Each word may match a different field: "toronto z4".
    const TEXT_FIELDS: [&str; 6] = [
        "name",
        "notes_md",
        "workout_code",
        "sub_sport",
        "places_json",
        "keywords_json",
    ];
    const GROUP_NAME: &str = "id IN (SELECT m.activity_id FROM activity_group_member m
        JOIN activity_group g ON g.id = m.group_id WHERE g.name LIKE ? ESCAPE '\\')";
    for word in f.text.iter().flat_map(|t| t.split_whitespace()) {
        let any: Vec<String> = TEXT_FIELDS
            .iter()
            .map(|c| format!("{c} LIKE ? ESCAPE '\\'"))
            .chain([GROUP_NAME.to_string()])
            .collect();
        sql.push_str(&format!(" AND ({})", any.join(" OR ")));
        args.extend(any.iter().map(|_| contains(word).into()));
    }
    for word in f.workout_code.iter().flat_map(|t| t.split_whitespace()) {
        sql.push_str(" AND workout_code LIKE ? ESCAPE '\\'");
        args.push(contains(word).into());
    }
    if !f.rpes.is_empty() {
        let marks = vec!["?"; f.rpes.len()].join(", ");
        sql.push_str(&format!(" AND CAST(ROUND(rpe) AS INTEGER) IN ({marks})"));
        args.extend(f.rpes.iter().map(|r| i64::from(*r).into()));
    }
    if !f.workout_zones.is_empty() {
        let marks = vec!["?"; f.workout_zones.len()].join(", ");
        sql.push_str(&format!(" AND workout_zone IN ({marks})"));
        args.extend(f.workout_zones.iter().map(|z| i64::from(*z).into()));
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
    if f.unconfirmed_segments_only {
        sql.push_str(
            " AND id IN (SELECT e.activity_id FROM segment_effort e JOIN segment s ON s.id = e.segment_id WHERE s.confirmed = 0)",
        );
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

/// Library activities starting within `window_s` seconds of `start`.
pub fn find_near(
    conn: &Connection,
    athlete: AthleteId,
    start: DateTime<Utc>,
    window_s: i64,
) -> Result<Vec<Activity>> {
    let t = start.timestamp();
    let mut stmt = conn.prepare(&format!(
        "SELECT {COLUMNS} FROM activity
         WHERE athlete_id = ?1 AND staged = 0 AND start_utc BETWEEN ?2 AND ?3
         ORDER BY start_utc"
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
            custom_sport: None,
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
            weight_kg: None,
            workout_zone: None,
            workout_code: None,
            keywords: Vec::new(),
            places: Vec::new(),
            notes_md: String::new(),
            manual: false,
            is_test: false,
            edited_fields: Vec::new(),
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
    fn filters_by_places_workouts_rpe_and_zone() {
        let conn = crate::open_in_memory().unwrap();
        let mut a = sample(at(1, 8), Sport::Bike);
        a.places = vec![
            "North York, Ontario, CA".into(),
            "Toronto, Ontario, CA".into(),
        ];
        a.workout_code = Some("5x10min  Z4 efforts\n".into());
        a.workout_zone = Some(4);
        a.rpe = Some(6.5);
        let a = insert(&conn, &a).unwrap();
        let mut b = sample(at(2, 8), Sport::Run);
        b.places = vec!["Hamilton, Ontario, CA".into()];
        b.workout_code = Some("Easy 45min".into());
        b.workout_zone = Some(2);
        b.rpe = Some(3.0);
        let b = insert(&conn, &b).unwrap();
        let mut c = sample(at(3, 8), Sport::Run);
        c.workout_code = Some("100% effort".into());
        c.notes_md = "Warmup easy.\nFelt hamstring tightness on last lap.".into();
        let c = insert(&conn, &c).unwrap();

        let ids = |f: ActivityFilter| -> Vec<ActivityId> {
            list(&conn, 1, &f).unwrap().iter().map(|x| x.id).collect()
        };
        let text = |t: &str| ActivityFilter {
            text: Some(t.into()),
            ..Default::default()
        };
        assert_eq!(ids(text("toronto")), vec![a]);
        assert_eq!(ids(text("ontario")), vec![b, a]);
        assert_eq!(
            ids(text("hamstring")),
            vec![c],
            "plain-text search matches notes_md"
        );
        assert_eq!(
            ids(text("HAMSTRING lap")),
            vec![c],
            "notes search is case-insensitive across words"
        );
        assert_eq!(
            ids(text("  toronto  z4 ")),
            vec![a],
            "words match any field"
        );
        assert!(
            ids(text("toronto easy")).is_empty(),
            "every word must match"
        );
        assert_eq!(ids(text("100%")), vec![c], "wildcards are literal");
        assert_eq!(
            ids(ActivityFilter {
                workout_code: Some("10min z4".into()),
                ..Default::default()
            }),
            vec![a]
        );
        assert_eq!(
            ids(ActivityFilter {
                rpes: vec![7, 3],
                ..Default::default()
            }),
            vec![b, a],
            "an RPE of 6.5 counts as 7"
        );
        assert_eq!(
            ids(ActivityFilter {
                workout_zones: vec![2],
                ..Default::default()
            }),
            vec![b]
        );
        assert_eq!(
            get(&conn, a).unwrap().fields.workout_code.as_deref(),
            Some("5x10min Z4 efforts"),
            "codes are kept on one line"
        );
    }

    #[test]
    fn text_matches_sub_sports_and_group_names() {
        use harrier_core::{ActivityGroup, GroupMember, MemberRole};
        let conn = crate::open_in_memory().unwrap();
        let mut a = sample(at(1, 8), Sport::Bike);
        a.sub_sport = Some("gravel_cycling".into());
        let a = insert(&conn, &a).unwrap();
        let b = insert(&conn, &sample(at(2, 8), Sport::Run)).unwrap();
        let group = ActivityGroup {
            id: None,
            name: "Harbour Brick".into(),
            kind: "brick".into(),
            notes_md: String::new(),
            members: vec![GroupMember::recorded(MemberRole::Leg, b)],
            combined_id: None,
        };
        crate::groups::insert(&conn, 1, &group).unwrap();

        let ids = |t: &str| -> Vec<ActivityId> {
            let f = ActivityFilter {
                text: Some(t.into()),
                ..Default::default()
            };
            list(&conn, 1, &f).unwrap().iter().map(|x| x.id).collect()
        };
        assert_eq!(ids("gravel"), vec![a]);
        assert_eq!(ids("harbour"), vec![b]);
        assert_eq!(
            ids("brick morning"),
            vec![b],
            "words match across the group and the activity"
        );
    }

    #[test]
    fn lists_workout_codes_most_used_first() {
        let conn = crate::open_in_memory().unwrap();
        for (day, code) in [
            (1, "Easy 45min"),
            (2, "5x10min Z4"),
            (3, "5x10min Z4"),
            (4, "Long ride"),
        ] {
            let mut a = sample(at(day, 8), Sport::Bike);
            a.workout_code = Some(code.into());
            insert(&conn, &a).unwrap();
        }
        insert(&conn, &sample(at(5, 8), Sport::Bike)).unwrap();
        assert_eq!(
            workout_codes(&conn, 1).unwrap(),
            vec!["5x10min Z4", "Long ride", "Easy 45min"]
        );
    }

    #[test]
    fn places_are_looked_up_once() {
        let conn = crate::open_in_memory().unwrap();
        let id = insert(&conn, &sample(at(1, 8), Sport::Bike)).unwrap();
        assert!(
            unplaced(&conn, 1).unwrap().is_empty(),
            "new rows are looked up on import"
        );
        // Rows from before the places column have none yet.
        conn.execute("UPDATE activity SET places_json = NULL", [])
            .unwrap();
        assert_eq!(unplaced(&conn, 1).unwrap(), vec![id]);
        assert!(get(&conn, id).unwrap().fields.places.is_empty());
        set_places(&conn, id, &["Toronto, Ontario, CA".into()]).unwrap();
        assert!(unplaced(&conn, 1).unwrap().is_empty());
        assert_eq!(
            get(&conn, id).unwrap().fields.places,
            vec!["Toronto, Ontario, CA"]
        );
    }

    #[test]
    fn patches_workout_zone_and_code() {
        let conn = crate::open_in_memory().unwrap();
        let id = insert(&conn, &sample(at(1, 8), Sport::Bike)).unwrap();
        let patch: ActivityPatch =
            serde_json::from_str(r#"{"workout_zone": 4, "workout_code": " 5x10min Z4 "}"#).unwrap();
        let a = update(&conn, id, &patch).unwrap();
        assert_eq!(a.fields.workout_zone, Some(4));
        assert_eq!(a.fields.workout_code.as_deref(), Some("5x10min Z4"));

        let clear: ActivityPatch =
            serde_json::from_str(r#"{"workout_zone": null, "workout_code": "  "}"#).unwrap();
        let a = update(&conn, id, &clear).unwrap();
        assert_eq!((a.fields.workout_zone, a.fields.workout_code), (None, None));

        let bad = ActivityPatch {
            workout_zone: Some(Some(8)),
            ..Default::default()
        };
        assert!(matches!(
            update(&conn, id, &bad),
            Err(StoreError::Invalid(_))
        ));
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
    fn keeps_the_users_own_sport_beside_the_built_in_one() {
        let conn = crate::open_in_memory().unwrap();
        let mut kayak = sample(at(1, 8), Sport::Row);
        kayak.custom_sport = Some(" kayak ".into());
        let id = insert(&conn, &kayak).unwrap();
        let a = get(&conn, id).unwrap();
        assert_eq!(
            (a.fields.sport, a.fields.custom_sport.as_deref()),
            (Sport::Row, Some("kayak"))
        );

        let canoe: ActivityPatch = serde_json::from_str(r#"{"custom_sport": "canoe"}"#).unwrap();
        let a = update(&conn, id, &canoe).unwrap();
        assert_eq!(a.fields.custom_sport.as_deref(), Some("canoe"));
        assert!(a.fields.edited_fields.iter().any(|f| f == "sport"));

        // Leaving it out keeps it; null or blank makes it the built-in sport again.
        let a = update(&conn, id, &ActivityPatch::default()).unwrap();
        assert_eq!(a.fields.custom_sport.as_deref(), Some("canoe"));
        let clear: ActivityPatch = serde_json::from_str(r#"{"custom_sport": "  "}"#).unwrap();
        assert_eq!(update(&conn, id, &clear).unwrap().fields.custom_sport, None);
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

        let weigh = |kg| ActivityPatch {
            weight_kg: Some(kg),
            ..Default::default()
        };
        assert_eq!(
            update(&conn, id, &weigh(Some(71.5)))
                .unwrap()
                .fields
                .weight_kg,
            Some(71.5)
        );
        assert_eq!(
            update(&conn, id, &ActivityPatch::default())
                .unwrap()
                .fields
                .weight_kg,
            Some(71.5)
        );
        assert!(update(&conn, id, &weigh(Some(0.0))).is_err());
        assert_eq!(
            update(&conn, id, &weigh(None)).unwrap().fields.weight_kg,
            None
        );
    }

    #[test]
    fn staged_activities_stay_out_of_listings() {
        let conn = crate::open_in_memory().unwrap();
        let kept = insert(&conn, &sample(at(1, 8), Sport::Bike)).unwrap();
        let mut a = sample(at(1, 8), Sport::Bike);
        a.file_hash = Some("abc#1".into());
        a.name = "Waiting ride".into();
        a.workout_code = Some("Staged code".into());
        let waiting = insert(&conn, &a).unwrap();
        set_stage(&conn, waiting, Stage::Review).unwrap();

        assert_eq!(stage(&conn, waiting).unwrap(), Stage::Review);
        assert_eq!(stage(&conn, kept).unwrap(), Stage::Library);
        let listed: Vec<ActivityId> = list(&conn, 1, &ActivityFilter::default())
            .unwrap()
            .iter()
            .map(|a| a.id)
            .collect();
        assert_eq!(listed, vec![kept]);
        assert_eq!(find_near(&conn, 1, at(1, 8), 60).unwrap().len(), 1);
        assert!(workout_codes(&conn, 1).unwrap().is_empty());
        assert!(
            crate::calendar::search(&conn, 1, "waiting", 10)
                .unwrap()
                .is_empty()
        );
        let review: Vec<ActivityId> = staged(&conn, 1, Stage::Review)
            .unwrap()
            .iter()
            .map(|a| a.id)
            .collect();
        assert_eq!(review, vec![waiting]);
        assert!(staged(&conn, 1, Stage::MergePreview).unwrap().is_empty());

        // Staged or not, the file is known.
        assert_eq!(find_file(&conn, 1, "abc").unwrap(), Some(waiting));
        assert_eq!(find_file(&conn, 1, "hash-1740816000").unwrap(), Some(kept));
        assert_eq!(find_file(&conn, 1, "ab").unwrap(), None);

        set_stage(&conn, waiting, Stage::Library).unwrap();
        assert_eq!(list(&conn, 1, &ActivityFilter::default()).unwrap().len(), 2);
        assert_eq!(
            crate::calendar::search(&conn, 1, "waiting", 10)
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn hidden_activities_list_only_when_asked() {
        let conn = crate::open_in_memory().unwrap();
        let kept = insert(&conn, &sample(at(1, 8), Sport::Bike)).unwrap();
        let hidden = insert(&conn, &sample(at(1, 9), Sport::Swim)).unwrap();
        set_stage(&conn, hidden, Stage::Merged).unwrap();
        let ids = |f: ActivityFilter| -> Vec<(ActivityId, bool)> {
            list(&conn, 1, &f)
                .unwrap()
                .iter()
                .map(|a| (a.id, a.hidden))
                .collect()
        };
        assert_eq!(ids(ActivityFilter::default()), vec![(kept, false)]);
        let with_hidden = ActivityFilter {
            with_hidden: true,
            ..Default::default()
        };
        assert_eq!(
            ids(with_hidden.clone()),
            vec![(hidden, true), (kept, false)]
        );
        let only_hidden = ActivityFilter {
            without_active: true,
            ..with_hidden
        };
        assert_eq!(ids(only_hidden), vec![(hidden, true)]);
        let neither = ActivityFilter {
            without_active: true,
            ..Default::default()
        };
        assert!(ids(neither).is_empty());
        assert!(get(&conn, hidden).unwrap().hidden);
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
