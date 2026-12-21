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

use crate::{AppResult, Host};

fn default_tomorrow() -> NaiveDate {
    Utc::now().date_naive() + chrono::Duration::days(1)
}

commands! {
    fn plan_today(state: &Host, date: Option<NaiveDate>) -> AppResult<TodayPlan> {
        Ok(state
            .lib
            .plan_today(date.unwrap_or_else(default_tomorrow))?)
    }

    fn plan_solve(
        state: &Host,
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

    fn plan_swap_day(
        state: &Host,
        date: NaiveDate,
        template_id: String,
    ) -> AppResult<PlanRunRow> {
        Ok(state.lib.plan_swap_day(date, template_id)?)
    }

    fn availability_get(state: &Host) -> AppResult<AvailabilityState> {
        Ok(state.lib.availability_get()?)
    }

    fn availability_set_pattern(
        state: &Host,
        days: Vec<AvailabilityDay>,
    ) -> AppResult<AvailabilityState> {
        Ok(state.lib.availability_set_pattern(&days)?)
    }

    fn availability_add_override(
        state: &Host,
        ov: AvailabilityOverride,
    ) -> AppResult<AvailabilityState> {
        Ok(state.lib.availability_add_override(&ov)?)
    }

    fn availability_delete_override(
        state: &Host,
        date: NaiveDate,
    ) -> AppResult<AvailabilityState> {
        Ok(state.lib.availability_delete_override(date)?)
    }

    fn templates_list(state: &Host) -> AppResult<Vec<SessionTemplate>> {
        Ok(state.lib.templates_list()?)
    }

    fn templates_upsert(
        state: &Host,
        template: SessionTemplate,
    ) -> AppResult<Vec<SessionTemplate>> {
        Ok(state.lib.templates_upsert(&template)?)
    }

    fn templates_set_enabled(
        state: &Host,
        id: String,
        enabled: bool,
    ) -> AppResult<Vec<SessionTemplate>> {
        Ok(state.lib.templates_set_enabled(&id, enabled)?)
    }

    fn test_schedule_get(state: &Host) -> AppResult<Vec<TestScheduleRule>> {
        Ok(state.lib.test_schedules_get()?)
    }

    fn test_schedule_set(
        state: &Host,
        rule: TestScheduleRule,
    ) -> AppResult<Vec<TestScheduleRule>> {
        Ok(state.lib.test_schedule_set(&rule)?)
    }

    fn goals_list(state: &Host) -> AppResult<Vec<GoalRow>> {
        Ok(state.lib.goals_list()?)
    }

    fn goals_upsert(state: &Host, goal: GoalRow) -> AppResult<Vec<GoalRow>> {
        Ok(state.lib.goals_upsert(&goal)?)
    }

    fn goals_delete(state: &Host, id: i64) -> AppResult<Vec<GoalRow>> {
        Ok(state.lib.goals_delete(id)?)
    }

    fn capacities_list(state: &Host) -> AppResult<Vec<CapacityRecord>> {
        Ok(state.lib.list_capacities()?)
    }

    fn capacities_get(
        state: &Host,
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
    fn capacities_for_plan(
        state: &Host,
        capacity: String,
        spec: Option<PlanSpec>,
        start: Option<NaiveDate>,
        replacing: Option<i64>,
    ) -> AppResult<CapacitySeries> {
        Ok(state
            .lib
            .capacities_with_plan(&capacity, spec.as_ref(), start, replacing)?)
    }

    fn model_refit(state: &Host, capacity: Option<String>) -> AppResult<u64> {
        Ok(state.jobs.submit(Job::ModelRefit { capacity }))
    }

    fn backtest_run(
        state: &Host,
        capacity: String,
        from: Option<NaiveDate>,
        to: Option<NaiveDate>,
    ) -> AppResult<BacktestReport> {
        Ok(state.lib.backtest_run(&capacity, from, to)?)
    }

    fn planner_settings_get(state: &Host) -> AppResult<PlannerSettings> {
        Ok(state.lib.planner_settings()?)
    }

    fn planner_settings_set(
        state: &Host,
        settings: PlannerSettings,
    ) -> AppResult<PlannerSettings> {
        state.lib.set_planner_settings(&settings)?;
        Ok(state.lib.planner_settings()?)
    }

    fn epoch_set_status(
        state: &Host,
        epoch_id: i64,
        status: EpochStatus,
    ) -> AppResult<()> {
        Ok(state.lib.epoch_set_status(epoch_id, status)?)
    }

    fn forecast_models_list(
        state: &Host,
        target: Option<String>,
    ) -> AppResult<Vec<ForecastModelRow>> {
        Ok(state.lib.forecast_models_list(target.as_deref())?)
    }
}
