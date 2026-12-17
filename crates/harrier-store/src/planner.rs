//! Repository for the adaptive training planner tables (`018_adaptive_planner.sql`).

use chrono::{NaiveDate, Weekday};
use harrier_core::{ActivityId, AthleteId, Sport};
use harrier_model::capacity::{RpeTableKind, StateParams};
use harrier_model::epochs::{DeviceOffset, Epoch, EpochSource, EpochStatus};
use harrier_model::library::{
    SessionTemplate, SystemTags, TagLevels, TemplateContents, default_templates,
};
use harrier_model::plan::{
    AvailabilityDay, AvailabilityOverride, DayExplanation, PlanResult, PlannedDay, SolverMode,
    TestScheduleRule,
};
use harrier_model::response::ObservationKind;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{Result, StoreError};

/// Registered physiological capacity row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct CapacityRecord {
    pub key: String,
    pub name: String,
    pub sport: Sport,
    pub unit: String,
    pub model_kind: String,
}

/// Daily filtered estimate row from `capacity_estimate`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct CapacityEstimateRow {
    pub capacity: String,
    pub date: NaiveDate,
    pub state_json: String,
    pub mean: f64,
    pub sd: f64,
}

/// Smoothed CP history row from `capacity_history`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct CapacityHistoryRow {
    pub capacity: String,
    pub date: NaiveDate,
    pub cp: f64,
    pub w_prime: f64,
    pub pmax: f64,
    pub sd_json: String,
    pub epoch_id: Option<i64>,
    pub fit_run: i64,
}

/// Stored observation row from `observation`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ObservationRow {
    pub id: i64,
    pub capacity: String,
    pub activity_id: Option<ActivityId>,
    pub date: NaiveDate,
    pub value: f64,
    pub kind: ObservationKind,
    pub rpe: Option<f64>,
    pub rir: Option<f64>,
    pub noise_sd: Option<f64>,
}

/// Stored fitted model parameters from `model_params`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ModelParamsRow {
    pub id: i64,
    pub capacity: String,
    pub fitted_at: String,
    pub params: StateParams,
    pub log_lik: f64,
    pub window: String,
}

/// Registered forecast model metadata & backtest scores from `forecast_model`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ForecastModelRow {
    pub id: String,
    pub kind: String,
    pub target: String,
    pub version: u32,
    pub artifact_path: String,
    pub backtest_json: String,
    pub stack_weight: f64,
}

/// Goal row linking a target capacity to an optional season event or explicit date.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct GoalRow {
    pub id: i64,
    pub event_id: Option<i64>,
    pub date: Option<NaiveDate>,
    pub capacity: String,
    pub target_value: Option<f64>,
    pub weight: f64,
}

/// Stored plan run summary + days.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PlanRunRow {
    pub id: i64,
    pub solved_at: String,
    pub horizon_start: NaiveDate,
    pub objective: f64,
    pub model_version: String,
    pub notes: Vec<String>,
    pub days: Vec<PlannedDay>,
}

/// Forecast-vs-actual record from `prediction`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PredictionRow {
    pub id: i64,
    pub capacity: String,
    pub made_on: NaiveDate,
    pub for_date: NaiveDate,
    pub mean: f64,
    pub sd: f64,
    pub actual: Option<f64>,
    pub kind: ObservationKind,
    pub rpe: Option<f64>,
    pub model_id: String,
}

/// Per-athlete planner settings from `planner_settings`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PlannerSettings {
    pub horizon_days: u32,
    pub min_sessions_per_week: u32,
    pub max_sessions_per_week: u32,
    pub max_ramp_pct: f64,
    pub target_weekly_load: f64,
    pub rpe_table: RpeTableKind,
    pub tag_levels: TagLevels,
    pub solver_mode: SolverMode,
}

impl Default for PlannerSettings {
    fn default() -> Self {
        Self {
            horizon_days: 14,
            min_sessions_per_week: 4,
            max_sessions_per_week: 6,
            max_ramp_pct: 1.15,
            target_weekly_load: 360.0,
            rpe_table: RpeTableKind::TuchschererRts,
            tag_levels: TagLevels::default(),
            solver_mode: SolverMode::Milp,
        }
    }
}

pub fn weekday_to_i64(w: Weekday) -> i64 {
    w.num_days_from_monday() as i64
}

pub fn i64_to_weekday(v: i64) -> Weekday {
    match v.rem_euclid(7) {
        0 => Weekday::Mon,
        1 => Weekday::Tue,
        2 => Weekday::Wed,
        3 => Weekday::Thu,
        4 => Weekday::Fri,
        5 => Weekday::Sat,
        _ => Weekday::Sun,
    }
}

fn parse_date(s: &str) -> Result<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .map_err(|e| StoreError::Invalid(format!("invalid date '{s}': {e}")))
}

fn parse_obs_kind(s: &str) -> ObservationKind {
    match s {
        "lower" | "lower_bound" => ObservationKind::LowerBound,
        "upper" | "upper_bound" => ObservationKind::UpperBound,
        "submax" | "sub_maximal" => ObservationKind::SubMaximal,
        _ => ObservationKind::Exact,
    }
}

fn obs_kind_str(k: ObservationKind) -> &'static str {
    match k {
        ObservationKind::Exact => "exact",
        ObservationKind::LowerBound => "lower",
        ObservationKind::UpperBound => "upper",
        ObservationKind::SubMaximal => "submax",
    }
}

/// Seeds default capacities, weekly availability, templates, and planner settings if empty.
pub fn ensure_defaults(conn: &Connection, athlete: AthleteId) -> Result<()> {
    // Default capacities.
    let cap_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM capacity WHERE athlete_id = ?1",
        params![athlete],
        |r| r.get(0),
    )?;
    if cap_count == 0 {
        let defaults = [
            ("bike_cp_curve", "Bike CP", "bike", "W", "cp_curve"),
            ("run_cp_curve", "Run CP", "run", "W", "cp_curve"),
            (
                "e1rm_back_squat",
                "Back Squat e1RM",
                "strength",
                "kg",
                "strength_e1rm",
            ),
            (
                "e1rm_bench_press",
                "Bench Press e1RM",
                "strength",
                "kg",
                "strength_e1rm",
            ),
            (
                "bike_durability_20m",
                "Bike 20m after 2000 kJ",
                "bike",
                "W",
                "durability",
            ),
        ];
        for (key, name, sport, unit, kind) in defaults {
            conn.execute(
                "INSERT OR IGNORE INTO capacity (athlete_id, key, name, sport, unit, model_kind)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![athlete, key, name, sport, unit, kind],
            )?;
        }
    }

    // Default availability.
    let av_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM availability WHERE athlete_id = ?1",
        params![athlete],
        |r| r.get(0),
    )?;
    if av_count == 0 {
        for day in AvailabilityDay::default_week() {
            upsert_availability(conn, athlete, &day)?;
        }
    }

    // Default templates.
    let tpl_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM session_template WHERE athlete_id = ?1",
        params![athlete],
        |r| r.get(0),
    )?;
    if tpl_count == 0 {
        for (idx, tpl) in default_templates().iter().enumerate() {
            upsert_template_ordered(conn, athlete, tpl, idx as i64)?;
        }
    }

    // Default test schedules.
    let ts_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM test_schedule WHERE athlete_id = ?1",
        params![athlete],
        |r| r.get(0),
    )?;
    if ts_count == 0 {
        conn.execute(
            "INSERT OR IGNORE INTO test_schedule (athlete_id, capacity, spacing_days_min, spacing_days_max, preferred_weekday, max_sd)
             VALUES (?1, 'bike_cp_curve', 28, 42, 2, 12.0)",
            params![athlete],
        )?;
    }

    // Default planner settings.
    conn.execute(
        "INSERT OR IGNORE INTO planner_settings (athlete_id) VALUES (?1)",
        params![athlete],
    )?;

    Ok(())
}

// --- Settings ---

pub fn get_settings(conn: &Connection, athlete: AthleteId) -> Result<PlannerSettings> {
    ensure_defaults(conn, athlete)?;
    conn.query_row(
        "SELECT horizon_days, min_sessions_per_week, max_sessions_per_week, max_ramp_pct,
                target_weekly_load, rpe_table, tag_levels_json, solver_mode
         FROM planner_settings WHERE athlete_id = ?1",
        params![athlete],
        |r| {
            let rpe_str: String = r.get(5)?;
            let tag_json: String = r.get(6)?;
            let solver_str: String = r.get(7)?;
            Ok(PlannerSettings {
                horizon_days: r.get::<_, u32>(0)?,
                min_sessions_per_week: r.get::<_, u32>(1)?,
                max_sessions_per_week: r.get::<_, u32>(2)?,
                max_ramp_pct: r.get(3)?,
                target_weekly_load: r.get(4)?,
                rpe_table: match rpe_str.as_str() {
                    "helms_zourdos" => RpeTableKind::HelmsZourdos,
                    _ => RpeTableKind::TuchschererRts,
                },
                tag_levels: serde_json::from_str(&tag_json).unwrap_or_default(),
                solver_mode: match solver_str.as_str() {
                    "beam_search" => SolverMode::BeamSearch,
                    _ => SolverMode::Milp,
                },
            })
        },
    )
    .map_err(Into::into)
}

pub fn set_settings(conn: &Connection, athlete: AthleteId, s: &PlannerSettings) -> Result<()> {
    let rpe_str = match s.rpe_table {
        RpeTableKind::TuchschererRts => "tuchscherer_rts",
        RpeTableKind::HelmsZourdos => "helms_zourdos",
    };
    let solver_str = match s.solver_mode {
        SolverMode::Milp => "milp",
        SolverMode::BeamSearch => "beam_search",
    };
    let tag_json = serde_json::to_string(&s.tag_levels)?;
    conn.execute(
        "INSERT INTO planner_settings (
            athlete_id, horizon_days, min_sessions_per_week, max_sessions_per_week,
            max_ramp_pct, target_weekly_load, rpe_table, tag_levels_json, solver_mode
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
         ON CONFLICT(athlete_id) DO UPDATE SET
            horizon_days = excluded.horizon_days,
            min_sessions_per_week = excluded.min_sessions_per_week,
            max_sessions_per_week = excluded.max_sessions_per_week,
            max_ramp_pct = excluded.max_ramp_pct,
            target_weekly_load = excluded.target_weekly_load,
            rpe_table = excluded.rpe_table,
            tag_levels_json = excluded.tag_levels_json,
            solver_mode = excluded.solver_mode",
        params![
            athlete,
            s.horizon_days,
            s.min_sessions_per_week,
            s.max_sessions_per_week,
            s.max_ramp_pct,
            s.target_weekly_load,
            rpe_str,
            tag_json,
            solver_str,
        ],
    )?;
    Ok(())
}

// --- Capacities ---

pub fn list_capacities(conn: &Connection, athlete: AthleteId) -> Result<Vec<CapacityRecord>> {
    ensure_defaults(conn, athlete)?;
    let mut stmt = conn.prepare(
        "SELECT key, name, sport, unit, model_kind FROM capacity
         WHERE athlete_id = ?1 ORDER BY key",
    )?;
    let rows = stmt.query_map(params![athlete], |r| {
        let sport_str: String = r.get(2)?;
        Ok(CapacityRecord {
            key: r.get(0)?,
            name: r.get(1)?,
            sport: sport_str.parse().unwrap_or(Sport::Other),
            unit: r.get(3)?,
            model_kind: r.get(4)?,
        })
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

// --- Availability & Overrides ---

pub fn get_availability(conn: &Connection, athlete: AthleteId) -> Result<Vec<AvailabilityDay>> {
    ensure_defaults(conn, athlete)?;
    let mut stmt = conn.prepare(
        "SELECT weekday, available, max_minutes, pinned_sport, second_slot, preferred_long_day
         FROM availability WHERE athlete_id = ?1 ORDER BY weekday",
    )?;
    let rows = stmt.query_map(params![athlete], |r| {
        let wd: i64 = r.get(0)?;
        let avail: i64 = r.get(1)?;
        let max_min: u32 = r.get(2)?;
        let pinned: Option<String> = r.get(3)?;
        let second: i64 = r.get(4)?;
        let long: i64 = r.get(5)?;
        Ok(AvailabilityDay {
            weekday: i64_to_weekday(wd),
            available: avail != 0,
            max_minutes: max_min,
            pinned_sport: pinned.and_then(|s| s.parse().ok()),
            second_slot: second != 0,
            preferred_long_day: long != 0,
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

pub fn upsert_availability(
    conn: &Connection,
    athlete: AthleteId,
    day: &AvailabilityDay,
) -> Result<()> {
    conn.execute(
        "INSERT INTO availability (athlete_id, weekday, available, max_minutes, pinned_sport, second_slot, preferred_long_day)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(athlete_id, weekday) DO UPDATE SET
            available = excluded.available,
            max_minutes = excluded.max_minutes,
            pinned_sport = excluded.pinned_sport,
            second_slot = excluded.second_slot,
            preferred_long_day = excluded.preferred_long_day",
        params![
            athlete,
            weekday_to_i64(day.weekday),
            i64::from(day.available),
            day.max_minutes,
            day.pinned_sport.map(|s| s.as_str()),
            i64::from(day.second_slot),
            i64::from(day.preferred_long_day),
        ],
    )?;
    Ok(())
}

pub fn list_availability_overrides(
    conn: &Connection,
    athlete: AthleteId,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
) -> Result<Vec<AvailabilityOverride>> {
    let mut stmt = conn.prepare(
        "SELECT date, available, max_minutes FROM availability_override
         WHERE athlete_id = ?1
           AND (?2 IS NULL OR date >= ?2)
           AND (?3 IS NULL OR date <= ?3)
         ORDER BY date",
    )?;
    let rows = stmt.query_map(
        params![
            athlete,
            from.map(|d| d.to_string()),
            to.map(|d| d.to_string())
        ],
        |r| {
            let d: String = r.get(0)?;
            let avail: i64 = r.get(1)?;
            let max_min: u32 = r.get(2)?;
            Ok((d, avail != 0, max_min))
        },
    )?;
    let mut out = Vec::new();
    for r in rows {
        let (d, available, max_minutes) = r?;
        out.push(AvailabilityOverride {
            date: parse_date(&d)?,
            available,
            max_minutes,
        });
    }
    Ok(out)
}

pub fn upsert_availability_override(
    conn: &Connection,
    athlete: AthleteId,
    ov: &AvailabilityOverride,
) -> Result<()> {
    conn.execute(
        "INSERT INTO availability_override (athlete_id, date, available, max_minutes)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(athlete_id, date) DO UPDATE SET
            available = excluded.available,
            max_minutes = excluded.max_minutes",
        params![
            athlete,
            ov.date.to_string(),
            i64::from(ov.available),
            ov.max_minutes,
        ],
    )?;
    Ok(())
}

pub fn delete_availability_override(
    conn: &Connection,
    athlete: AthleteId,
    date: NaiveDate,
) -> Result<()> {
    conn.execute(
        "DELETE FROM availability_override WHERE athlete_id = ?1 AND date = ?2",
        params![athlete, date.to_string()],
    )?;
    Ok(())
}

// --- Session Templates ---

pub fn list_templates(conn: &Connection, athlete: AthleteId) -> Result<Vec<SessionTemplate>> {
    ensure_defaults(conn, athlete)?;
    let mut stmt = conn.prepare(
        "SELECT id, name, sport, tags_json, length_min, key, test_of, contents_json,
                enabled, expected_rpe, intensity_factor
         FROM session_template WHERE athlete_id = ?1
         ORDER BY sort_order, id",
    )?;
    let rows = stmt.query_map(params![athlete], |r| {
        let sport_opt: Option<String> = r.get(2)?;
        let tags_json: String = r.get(3)?;
        let contents_json: String = r.get(7)?;
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            sport_opt,
            tags_json,
            r.get::<_, u32>(4)?,
            r.get::<_, i64>(5)? != 0,
            r.get::<_, Option<String>>(6)?,
            contents_json,
            r.get::<_, i64>(8)? != 0,
            r.get::<_, f64>(9)?,
            r.get::<_, f64>(10)?,
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (
            id,
            name,
            sport_opt,
            tags_json,
            length_min,
            is_key,
            test_of,
            contents_json,
            enabled,
            expected_rpe,
            intensity_factor,
        ) = row?;
        let tags: SystemTags = serde_json::from_str(&tags_json)?;
        let contents: TemplateContents = serde_json::from_str(&contents_json)?;
        out.push(SessionTemplate {
            id,
            name,
            sport: sport_opt.and_then(|s| s.parse().ok()),
            tags,
            length_min,
            is_key,
            test_of,
            contents,
            enabled,
            expected_rpe,
            intensity_factor,
        });
    }
    Ok(out)
}

pub fn upsert_template(conn: &Connection, athlete: AthleteId, tpl: &SessionTemplate) -> Result<()> {
    let existing_order: Option<i64> = conn
        .query_row(
            "SELECT sort_order FROM session_template WHERE athlete_id = ?1 AND id = ?2",
            params![athlete, tpl.id],
            |r| r.get(0),
        )
        .optional()?;
    let order = match existing_order {
        Some(o) => o,
        None => conn.query_row(
            "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM session_template WHERE athlete_id = ?1",
            params![athlete],
            |r| r.get(0),
        )?,
    };
    upsert_template_ordered(conn, athlete, tpl, order)
}

fn upsert_template_ordered(
    conn: &Connection,
    athlete: AthleteId,
    tpl: &SessionTemplate,
    sort_order: i64,
) -> Result<()> {
    let tags_json = serde_json::to_string(&tpl.tags)?;
    let contents_json = serde_json::to_string(&tpl.contents)?;
    conn.execute(
        "INSERT INTO session_template (
            athlete_id, id, name, sport, tags_json, length_min, key, test_of,
            contents_json, enabled, expected_rpe, intensity_factor, sort_order
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
         ON CONFLICT(athlete_id, id) DO UPDATE SET
            name = excluded.name,
            sport = excluded.sport,
            tags_json = excluded.tags_json,
            length_min = excluded.length_min,
            key = excluded.key,
            test_of = excluded.test_of,
            contents_json = excluded.contents_json,
            enabled = excluded.enabled,
            expected_rpe = excluded.expected_rpe,
            intensity_factor = excluded.intensity_factor",
        params![
            athlete,
            tpl.id,
            tpl.name,
            tpl.sport.map(|s| s.as_str()),
            tags_json,
            tpl.length_min,
            i64::from(tpl.is_key),
            tpl.test_of,
            contents_json,
            i64::from(tpl.enabled),
            tpl.expected_rpe,
            tpl.intensity_factor,
            sort_order,
        ],
    )?;
    Ok(())
}

pub fn set_template_enabled(
    conn: &Connection,
    athlete: AthleteId,
    template_id: &str,
    enabled: bool,
) -> Result<()> {
    conn.execute(
        "UPDATE session_template SET enabled = ?3 WHERE athlete_id = ?1 AND id = ?2",
        params![athlete, template_id, i64::from(enabled)],
    )?;
    Ok(())
}

// --- Test Schedules ---

pub fn list_test_schedules(conn: &Connection, athlete: AthleteId) -> Result<Vec<TestScheduleRule>> {
    ensure_defaults(conn, athlete)?;
    let mut stmt = conn.prepare(
        "SELECT capacity, spacing_days_min, spacing_days_max, preferred_weekday, max_sd
         FROM test_schedule WHERE athlete_id = ?1 ORDER BY capacity",
    )?;
    let rows = stmt.query_map(params![athlete], |r| {
        let pref: Option<i64> = r.get(3)?;
        Ok(TestScheduleRule {
            capacity: r.get(0)?,
            spacing_days_min: r.get(1)?,
            spacing_days_max: r.get(2)?,
            preferred_weekday: pref.map(i64_to_weekday),
            max_sd: r.get(4)?,
            last_test_date: None,
            current_sd: None,
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

pub fn upsert_test_schedule(
    conn: &Connection,
    athlete: AthleteId,
    rule: &TestScheduleRule,
) -> Result<()> {
    conn.execute(
        "INSERT INTO test_schedule (athlete_id, capacity, spacing_days_min, spacing_days_max, preferred_weekday, max_sd)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(athlete_id, capacity) DO UPDATE SET
            spacing_days_min = excluded.spacing_days_min,
            spacing_days_max = excluded.spacing_days_max,
            preferred_weekday = excluded.preferred_weekday,
            max_sd = excluded.max_sd",
        params![
            athlete,
            rule.capacity,
            rule.spacing_days_min,
            rule.spacing_days_max,
            rule.preferred_weekday.map(weekday_to_i64),
            rule.max_sd,
        ],
    )?;
    Ok(())
}

// --- Goals ---

pub fn list_goals(conn: &Connection, athlete: AthleteId) -> Result<Vec<GoalRow>> {
    let mut stmt = conn.prepare(
        "SELECT g.id, g.event_id, COALESCE(g.date, e.date), g.capacity, g.target_value, g.weight
         FROM goal g
         LEFT JOIN event e ON e.id = g.event_id
         WHERE g.athlete_id = ?1
         ORDER BY COALESCE(g.date, e.date) ASC, g.id ASC",
    )?;
    let rows = stmt.query_map(params![athlete], |r| {
        let d_opt: Option<String> = r.get(2)?;
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, Option<i64>>(1)?,
            d_opt,
            r.get::<_, String>(3)?,
            r.get::<_, Option<f64>>(4)?,
            r.get::<_, f64>(5)?,
        ))
    })?;
    let mut out = Vec::new();
    for r in rows {
        let (id, event_id, d_opt, capacity, target_value, weight) = r?;
        out.push(GoalRow {
            id,
            event_id,
            date: d_opt.as_deref().map(parse_date).transpose()?,
            capacity,
            target_value,
            weight,
        });
    }
    Ok(out)
}

pub fn upsert_goal(conn: &Connection, athlete: AthleteId, goal: &GoalRow) -> Result<i64> {
    if goal.id > 0 {
        conn.execute(
            "UPDATE goal SET event_id = ?2, date = ?3, capacity = ?4, target_value = ?5, weight = ?6
             WHERE id = ?1 AND athlete_id = ?7",
            params![
                goal.id,
                goal.event_id,
                goal.date.map(|d| d.to_string()),
                goal.capacity,
                goal.target_value,
                goal.weight,
                athlete,
            ],
        )?;
        Ok(goal.id)
    } else {
        conn.execute(
            "INSERT INTO goal (athlete_id, event_id, date, capacity, target_value, weight)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                athlete,
                goal.event_id,
                goal.date.map(|d| d.to_string()),
                goal.capacity,
                goal.target_value,
                goal.weight,
            ],
        )?;
        Ok(conn.last_insert_rowid())
    }
}

pub fn delete_goal(conn: &Connection, athlete: AthleteId, id: i64) -> Result<()> {
    conn.execute(
        "DELETE FROM goal WHERE athlete_id = ?1 AND id = ?2",
        params![athlete, id],
    )?;
    Ok(())
}

// --- Capacity Estimates, History, Observations, Params, Epochs, Offsets, Predictions ---

pub fn save_capacity_estimates(
    conn: &Connection,
    athlete: AthleteId,
    rows: &[CapacityEstimateRow],
) -> Result<()> {
    let mut stmt = conn.prepare(
        "INSERT INTO capacity_estimate (athlete_id, capacity, date, state_json, mean, sd)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(athlete_id, capacity, date) DO UPDATE SET
            state_json = excluded.state_json,
            mean = excluded.mean,
            sd = excluded.sd",
    )?;
    for row in rows {
        stmt.execute(params![
            athlete,
            row.capacity,
            row.date.to_string(),
            row.state_json,
            row.mean,
            row.sd,
        ])?;
    }
    Ok(())
}

pub fn list_capacity_estimates(
    conn: &Connection,
    athlete: AthleteId,
    capacity: &str,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
) -> Result<Vec<CapacityEstimateRow>> {
    let mut stmt = conn.prepare(
        "SELECT capacity, date, state_json, mean, sd FROM capacity_estimate
         WHERE athlete_id = ?1 AND capacity = ?2
           AND (?3 IS NULL OR date >= ?3)
           AND (?4 IS NULL OR date <= ?4)
         ORDER BY date",
    )?;
    let rows = stmt.query_map(
        params![
            athlete,
            capacity,
            from.map(|d| d.to_string()),
            to.map(|d| d.to_string()),
        ],
        |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, f64>(3)?,
                r.get::<_, f64>(4)?,
            ))
        },
    )?;
    let mut out = Vec::new();
    for r in rows {
        let (cap, d, state_json, mean, sd) = r?;
        out.push(CapacityEstimateRow {
            capacity: cap,
            date: parse_date(&d)?,
            state_json,
            mean,
            sd,
        });
    }
    Ok(out)
}

pub fn save_capacity_history(
    conn: &Connection,
    athlete: AthleteId,
    rows: &[CapacityHistoryRow],
) -> Result<()> {
    let mut stmt = conn.prepare(
        "INSERT OR REPLACE INTO capacity_history (
            athlete_id, capacity, date, cp, w_prime, pmax, sd_json, epoch_id, fit_run
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
    )?;
    for r in rows {
        stmt.execute(params![
            athlete,
            r.capacity,
            r.date.to_string(),
            r.cp,
            r.w_prime,
            r.pmax,
            r.sd_json,
            r.epoch_id,
            r.fit_run,
        ])?;
    }
    Ok(())
}

pub fn save_observation(
    conn: &Connection,
    athlete: AthleteId,
    capacity: &str,
    activity_id: Option<ActivityId>,
    date: NaiveDate,
    value: f64,
    kind: ObservationKind,
    rpe: Option<f64>,
    rir: Option<f64>,
    noise_sd: Option<f64>,
) -> Result<i64> {
    conn.execute(
        "INSERT INTO observation (athlete_id, capacity, activity_id, date, value, kind, rpe, rir, noise_sd)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            athlete,
            capacity,
            activity_id,
            date.to_string(),
            value,
            obs_kind_str(kind),
            rpe,
            rir,
            noise_sd,
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

/// One observation from a named source.
#[derive(Debug, Clone, PartialEq)]
pub struct SourcedObservation {
    pub capacity: String,
    pub activity_id: Option<ActivityId>,
    pub date: NaiveDate,
    pub value: f64,
    pub kind: ObservationKind,
    pub rpe: Option<f64>,
}

/// Replaces every observation from `source` with `rows`.
pub fn replace_sourced_observations(
    conn: &Connection,
    athlete: AthleteId,
    source: &str,
    rows: &[SourcedObservation],
) -> Result<()> {
    conn.execute(
        "DELETE FROM observation WHERE athlete_id = ?1 AND source = ?2",
        params![athlete, source],
    )?;
    for o in rows {
        conn.execute(
            "INSERT INTO observation (athlete_id, capacity, activity_id, date, value, kind, rpe, source)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                athlete,
                o.capacity,
                o.activity_id,
                o.date.to_string(),
                o.value,
                obs_kind_str(o.kind),
                o.rpe,
                source,
            ],
        )?;
    }
    Ok(())
}

pub fn list_observations(
    conn: &Connection,
    athlete: AthleteId,
    capacity: &str,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
) -> Result<Vec<ObservationRow>> {
    let mut stmt = conn.prepare(
        "SELECT id, capacity, activity_id, date, value, kind, rpe, rir, noise_sd
         FROM observation
         WHERE athlete_id = ?1 AND capacity = ?2
           AND (?3 IS NULL OR date >= ?3)
           AND (?4 IS NULL OR date <= ?4)
         ORDER BY date, id",
    )?;
    let rows = stmt.query_map(
        params![
            athlete,
            capacity,
            from.map(|d| d.to_string()),
            to.map(|d| d.to_string()),
        ],
        |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<ActivityId>>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, f64>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, Option<f64>>(6)?,
                r.get::<_, Option<f64>>(7)?,
                r.get::<_, Option<f64>>(8)?,
            ))
        },
    )?;
    let mut out = Vec::new();
    for r in rows {
        let (id, cap, activity_id, d, value, kind_s, rpe, rir, noise_sd) = r?;
        out.push(ObservationRow {
            id,
            capacity: cap,
            activity_id,
            date: parse_date(&d)?,
            value,
            kind: parse_obs_kind(&kind_s),
            rpe,
            rir,
            noise_sd,
        });
    }
    Ok(out)
}

pub fn save_model_params(
    conn: &Connection,
    athlete: AthleteId,
    capacity: &str,
    fitted_at: &str,
    params_val: &StateParams,
    log_lik: f64,
    window: &str,
) -> Result<i64> {
    let json = serde_json::to_string(params_val)?;
    conn.execute(
        "INSERT INTO model_params (athlete_id, capacity, fitted_at, params_json, log_lik, window)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![athlete, capacity, fitted_at, json, log_lik, window],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn latest_model_params(
    conn: &Connection,
    athlete: AthleteId,
    capacity: &str,
) -> Result<Option<ModelParamsRow>> {
    let row = conn
        .query_row(
            "SELECT id, capacity, fitted_at, params_json, log_lik, window
             FROM model_params WHERE athlete_id = ?1 AND capacity = ?2
             ORDER BY id DESC LIMIT 1",
            params![athlete, capacity],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, f64>(4)?,
                    r.get::<_, String>(5)?,
                ))
            },
        )
        .optional()?;
    match row {
        Some((id, capacity, fitted_at, json, log_lik, window)) => Ok(Some(ModelParamsRow {
            id,
            capacity,
            fitted_at,
            params: serde_json::from_str(&json)?,
            log_lik,
            window,
        })),
        None => Ok(None),
    }
}

pub fn upsert_epoch(conn: &Connection, athlete: AthleteId, epoch: &Epoch) -> Result<i64> {
    let source = match epoch.source {
        EpochSource::Detected => "detected",
        EpochSource::Manual => "manual",
    };
    let status = match epoch.status {
        EpochStatus::Proposed => "proposed",
        EpochStatus::Confirmed => "confirmed",
        EpochStatus::Dismissed => "dismissed",
    };
    if epoch.id > 0 {
        conn.execute(
            "UPDATE epoch SET start_date = ?2, source = ?3, probability = ?4, status = ?5
             WHERE id = ?1 AND athlete_id = ?6",
            params![
                epoch.id,
                epoch.start_date.to_string(),
                source,
                epoch.probability,
                status,
                athlete,
            ],
        )?;
        Ok(epoch.id)
    } else {
        conn.execute(
            "INSERT INTO epoch (athlete_id, capacity, start_date, source, probability, status)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                athlete,
                epoch.capacity,
                epoch.start_date.to_string(),
                source,
                epoch.probability,
                status,
            ],
        )?;
        Ok(conn.last_insert_rowid())
    }
}

pub fn list_epochs(conn: &Connection, athlete: AthleteId, capacity: &str) -> Result<Vec<Epoch>> {
    let mut stmt = conn.prepare(
        "SELECT id, capacity, start_date, source, probability, status
         FROM epoch WHERE athlete_id = ?1 AND capacity = ?2
         ORDER BY start_date",
    )?;
    let rows = stmt.query_map(params![athlete, capacity], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, f64>(4)?,
            r.get::<_, String>(5)?,
        ))
    })?;
    let mut out = Vec::new();
    for r in rows {
        let (id, cap, d, src, prob, st) = r?;
        out.push(Epoch {
            id,
            capacity: cap,
            start_date: parse_date(&d)?,
            source: if src == "manual" {
                EpochSource::Manual
            } else {
                EpochSource::Detected
            },
            probability: prob,
            status: match st.as_str() {
                "confirmed" => EpochStatus::Confirmed,
                "dismissed" => EpochStatus::Dismissed,
                _ => EpochStatus::Proposed,
            },
        });
    }
    Ok(out)
}

pub fn set_epoch_status(
    conn: &Connection,
    athlete: AthleteId,
    epoch_id: i64,
    status: EpochStatus,
) -> Result<()> {
    let s = match status {
        EpochStatus::Proposed => "proposed",
        EpochStatus::Confirmed => "confirmed",
        EpochStatus::Dismissed => "dismissed",
    };
    conn.execute(
        "UPDATE epoch SET status = ?3 WHERE athlete_id = ?1 AND id = ?2",
        params![athlete, epoch_id, s],
    )?;
    Ok(())
}

pub fn upsert_device_offset(
    conn: &Connection,
    athlete: AthleteId,
    off: &DeviceOffset,
) -> Result<()> {
    conn.execute(
        "INSERT INTO device_offset (athlete_id, device_id, capacity, offset_mean, offset_sd)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(athlete_id, device_id, capacity) DO UPDATE SET
            offset_mean = excluded.offset_mean,
            offset_sd = excluded.offset_sd",
        params![
            athlete,
            off.device_id,
            off.capacity,
            off.offset_mean,
            off.offset_sd
        ],
    )?;
    Ok(())
}

pub fn list_device_offsets(
    conn: &Connection,
    athlete: AthleteId,
    capacity: &str,
) -> Result<Vec<DeviceOffset>> {
    let mut stmt = conn.prepare(
        "SELECT device_id, capacity, offset_mean, offset_sd FROM device_offset
         WHERE athlete_id = ?1 AND capacity = ?2",
    )?;
    let rows = stmt.query_map(params![athlete, capacity], |r| {
        Ok(DeviceOffset {
            device_id: r.get(0)?,
            capacity: r.get(1)?,
            offset_mean: r.get(2)?,
            offset_sd: r.get(3)?,
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

pub fn save_session_features(
    conn: &Connection,
    activity_id: ActivityId,
    features_json: &str,
    version: u32,
) -> Result<()> {
    conn.execute(
        "INSERT INTO session_features (activity_id, features_json, version)
         VALUES (?1, ?2, ?3)
         ON CONFLICT(activity_id) DO UPDATE SET
            features_json = excluded.features_json,
            version = excluded.version",
        params![activity_id, features_json, version],
    )?;
    Ok(())
}

pub fn upsert_forecast_model(
    conn: &Connection,
    athlete: AthleteId,
    row: &ForecastModelRow,
) -> Result<()> {
    conn.execute(
        "INSERT INTO forecast_model (id, athlete_id, kind, target, version, artifact_path, backtest_json, stack_weight)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(athlete_id, id) DO UPDATE SET
            kind = excluded.kind,
            target = excluded.target,
            version = excluded.version,
            artifact_path = excluded.artifact_path,
            backtest_json = excluded.backtest_json,
            stack_weight = excluded.stack_weight",
        params![
            row.id,
            athlete,
            row.kind,
            row.target,
            row.version,
            row.artifact_path,
            row.backtest_json,
            row.stack_weight,
        ],
    )?;
    Ok(())
}

pub fn list_forecast_models(
    conn: &Connection,
    athlete: AthleteId,
    target: Option<&str>,
) -> Result<Vec<ForecastModelRow>> {
    let mut stmt = conn.prepare(
        "SELECT id, kind, target, version, artifact_path, backtest_json, stack_weight
         FROM forecast_model
         WHERE athlete_id = ?1 AND (?2 IS NULL OR target = ?2)
         ORDER BY stack_weight DESC, id",
    )?;
    let rows = stmt.query_map(params![athlete, target], |r| {
        Ok(ForecastModelRow {
            id: r.get(0)?,
            kind: r.get(1)?,
            target: r.get(2)?,
            version: r.get(3)?,
            artifact_path: r.get(4)?,
            backtest_json: r.get(5)?,
            stack_weight: r.get(6)?,
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

pub fn save_prediction(conn: &Connection, athlete: AthleteId, row: &PredictionRow) -> Result<i64> {
    conn.execute(
        "INSERT INTO prediction (athlete_id, capacity, made_on, for_date, mean, sd, actual, kind, rpe, model_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            athlete,
            row.capacity,
            row.made_on.to_string(),
            row.for_date.to_string(),
            row.mean,
            row.sd,
            row.actual,
            obs_kind_str(row.kind),
            row.rpe,
            row.model_id,
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn list_predictions(
    conn: &Connection,
    athlete: AthleteId,
    capacity: &str,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
) -> Result<Vec<PredictionRow>> {
    let mut stmt = conn.prepare(
        "SELECT id, capacity, made_on, for_date, mean, sd, actual, kind, rpe, model_id
         FROM prediction
         WHERE athlete_id = ?1 AND capacity = ?2
           AND (?3 IS NULL OR for_date >= ?3)
           AND (?4 IS NULL OR for_date <= ?4)
         ORDER BY for_date, id",
    )?;
    let rows = stmt.query_map(
        params![
            athlete,
            capacity,
            from.map(|d| d.to_string()),
            to.map(|d| d.to_string()),
        ],
        |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, f64>(4)?,
                r.get::<_, f64>(5)?,
                r.get::<_, Option<f64>>(6)?,
                r.get::<_, String>(7)?,
                r.get::<_, Option<f64>>(8)?,
                r.get::<_, String>(9)?,
            ))
        },
    )?;
    let mut out = Vec::new();
    for r in rows {
        let (id, cap, made, for_d, mean, sd, actual, kind_s, rpe, model_id) = r?;
        out.push(PredictionRow {
            id,
            capacity: cap,
            made_on: parse_date(&made)?,
            for_date: parse_date(&for_d)?,
            mean,
            sd,
            actual,
            kind: parse_obs_kind(&kind_s),
            rpe,
            model_id,
        });
    }
    Ok(out)
}

// --- Plan Runs & Plan Days ---

pub fn save_plan_run(
    conn: &Connection,
    athlete: AthleteId,
    solved_at: &str,
    model_version: &str,
    plan: &PlanResult,
) -> Result<i64> {
    let notes_json = serde_json::to_string(&plan.notes)?;
    conn.execute(
        "INSERT INTO plan_run (athlete_id, solved_at, horizon_start, objective, model_version, notes_json)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            athlete,
            solved_at,
            plan.horizon_start.to_string(),
            plan.objective_value,
            model_version,
            notes_json,
        ],
    )?;
    let run_id = conn.last_insert_rowid();

    let mut stmt = conn.prepare(
        "INSERT INTO plan_day (plan_run, date, template_id, secondary_template_id, predicted_load_json, reasons_json, committed)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
    )?;
    for day in &plan.days {
        let load_json = serde_json::to_string(day)?;
        let reasons_json = serde_json::to_string(&day.explanation)?;
        stmt.execute(params![
            run_id,
            day.date.to_string(),
            day.template_id,
            day.secondary_template_id,
            load_json,
            reasons_json,
            i64::from(day.committed),
        ])?;
    }
    Ok(run_id)
}

pub fn latest_plan_run(conn: &Connection, athlete: AthleteId) -> Result<Option<PlanRunRow>> {
    let header = conn
        .query_row(
            "SELECT id, solved_at, horizon_start, objective, model_version, notes_json
             FROM plan_run WHERE athlete_id = ?1 ORDER BY id DESC LIMIT 1",
            params![athlete],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, f64>(3)?,
                    r.get::<_, String>(4)?,
                    r.get::<_, String>(5)?,
                ))
            },
        )
        .optional()?;
    let Some((id, solved_at, h_start, objective, model_version, notes_json)) = header else {
        return Ok(None);
    };
    let notes: Vec<String> = serde_json::from_str(&notes_json).unwrap_or_default();

    let mut stmt = conn.prepare(
        "SELECT predicted_load_json, reasons_json, committed FROM plan_day
         WHERE plan_run = ?1 ORDER BY date",
    )?;
    let rows = stmt.query_map(params![id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, i64>(2)? != 0,
        ))
    })?;
    let mut days = Vec::new();
    for r in rows {
        let (day_json, reasons_json, committed) = r?;
        let mut day: PlannedDay = serde_json::from_str(&day_json)?;
        day.explanation =
            serde_json::from_str::<DayExplanation>(&reasons_json).unwrap_or(day.explanation);
        day.committed = committed;
        days.push(day);
    }

    Ok(Some(PlanRunRow {
        id,
        solved_at,
        horizon_start: parse_date(&h_start)?,
        objective,
        model_version,
        notes,
        days,
    }))
}
