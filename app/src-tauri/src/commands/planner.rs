//! Adaptive training planner, capacity modelling, availability, templates, goals, and backtesting.

use chrono::{NaiveDate, Utc};
use harrier_model::backtest::BacktestReport;
use harrier_model::epochs::EpochStatus;
use harrier_model::library::SessionTemplate;
use harrier_model::plan::{AvailabilityDay, AvailabilityOverride, TestScheduleRule};
use harrier_service::jobs::Job;
use harrier_service::planner::{AvailabilityState, CapacitySeries, TodayPlan};
use harrier_store::planner::{
    CapacityRecord, ForecastModelRow, GoalRow, PlanRunRow, PlannerSettings,
};
use harrier_workout::PlanSpec;
use tauri::State;

use crate::error::AppResult;
use crate::state::AppState;

fn default_tomorrow() -> NaiveDate {
    Utc::now().date_naive() + chrono::Duration::days(1)
}

#[tauri::command(async)]
#[specta::specta]
pub fn plan_today(state: State<'_, AppState>, date: Option<NaiveDate>) -> AppResult<TodayPlan> {
    Ok(state
        .lib
        .plan_today(date.unwrap_or_else(default_tomorrow))?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn plan_solve(
    state: State<'_, AppState>,
    horizon_start: Option<NaiveDate>,
    horizon_days: Option<u32>,
    fixed_days: Option<Vec<(NaiveDate, String)>>,
) -> AppResult<u64> {
    Ok(state.jobs.submit(Job::PlanSolve {
        horizon_start: horizon_start.unwrap_or_else(default_tomorrow),
        horizon_days,
        fixed_days: fixed_days.unwrap_or_default(),
    }))
}

#[tauri::command(async)]
#[specta::specta]
pub fn plan_swap_day(
    state: State<'_, AppState>,
    date: NaiveDate,
    template_id: String,
) -> AppResult<PlanRunRow> {
    Ok(state.lib.plan_swap_day(date, template_id)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn availability_get(state: State<'_, AppState>) -> AppResult<AvailabilityState> {
    Ok(state.lib.availability_get()?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn availability_set_pattern(
    state: State<'_, AppState>,
    days: Vec<AvailabilityDay>,
) -> AppResult<AvailabilityState> {
    Ok(state.lib.availability_set_pattern(&days)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn availability_add_override(
    state: State<'_, AppState>,
    ov: AvailabilityOverride,
) -> AppResult<AvailabilityState> {
    Ok(state.lib.availability_add_override(&ov)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn availability_delete_override(
    state: State<'_, AppState>,
    date: NaiveDate,
) -> AppResult<AvailabilityState> {
    Ok(state.lib.availability_delete_override(date)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn templates_list(state: State<'_, AppState>) -> AppResult<Vec<SessionTemplate>> {
    Ok(state.lib.templates_list()?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn templates_upsert(
    state: State<'_, AppState>,
    template: SessionTemplate,
) -> AppResult<Vec<SessionTemplate>> {
    Ok(state.lib.templates_upsert(&template)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn templates_set_enabled(
    state: State<'_, AppState>,
    id: String,
    enabled: bool,
) -> AppResult<Vec<SessionTemplate>> {
    Ok(state.lib.templates_set_enabled(&id, enabled)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn test_schedule_get(state: State<'_, AppState>) -> AppResult<Vec<TestScheduleRule>> {
    Ok(state.lib.test_schedules_get()?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn test_schedule_set(
    state: State<'_, AppState>,
    rule: TestScheduleRule,
) -> AppResult<Vec<TestScheduleRule>> {
    Ok(state.lib.test_schedule_set(&rule)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn goals_list(state: State<'_, AppState>) -> AppResult<Vec<GoalRow>> {
    Ok(state.lib.goals_list()?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn goals_upsert(state: State<'_, AppState>, goal: GoalRow) -> AppResult<Vec<GoalRow>> {
    Ok(state.lib.goals_upsert(&goal)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn goals_delete(state: State<'_, AppState>, id: i64) -> AppResult<Vec<GoalRow>> {
    Ok(state.lib.goals_delete(id)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn capacities_list(state: State<'_, AppState>) -> AppResult<Vec<CapacityRecord>> {
    Ok(state.lib.list_capacities()?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn capacities_get(
    state: State<'_, AppState>,
    capacity: String,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
    include_planned: Option<bool>,
) -> AppResult<CapacitySeries> {
    Ok(state
        .lib
        .capacities_get(&capacity, from, to, include_planned.unwrap_or(true))?)
}

/// Capacity forecast under the calendar's planned workouts, with plan
/// `spec` laid out from `start` in place of plan `replacing`'s workouts
/// still to do.
#[tauri::command(async)]
#[specta::specta]
pub fn capacities_for_plan(
    state: State<'_, AppState>,
    capacity: String,
    spec: Option<PlanSpec>,
    start: Option<NaiveDate>,
    replacing: Option<i64>,
) -> AppResult<CapacitySeries> {
    Ok(state
        .lib
        .capacities_with_plan(&capacity, spec.as_ref(), start, replacing)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn model_refit(state: State<'_, AppState>, capacity: Option<String>) -> AppResult<u64> {
    Ok(state.jobs.submit(Job::ModelRefit { capacity }))
}

#[tauri::command(async)]
#[specta::specta]
pub fn backtest_run(
    state: State<'_, AppState>,
    capacity: String,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
) -> AppResult<BacktestReport> {
    Ok(state.lib.backtest_run(&capacity, from, to)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn planner_settings_get(state: State<'_, AppState>) -> AppResult<PlannerSettings> {
    Ok(state.lib.planner_settings()?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn planner_settings_set(
    state: State<'_, AppState>,
    settings: PlannerSettings,
) -> AppResult<PlannerSettings> {
    state.lib.set_planner_settings(&settings)?;
    Ok(state.lib.planner_settings()?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn epoch_set_status(
    state: State<'_, AppState>,
    epoch_id: i64,
    status: EpochStatus,
) -> AppResult<()> {
    Ok(state.lib.epoch_set_status(epoch_id, status)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn forecast_models_list(
    state: State<'_, AppState>,
    target: Option<String>,
) -> AppResult<Vec<ForecastModelRow>> {
    Ok(state.lib.forecast_models_list(target.as_deref())?)
}
