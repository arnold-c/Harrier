//! Adaptive training planner services on [`Library`].
//!
//! Bridges Harrier's SQLite store (activities, streams, strength sets, body
//! metrics, thresholds, day notes, events) with `harrier-model`.

use std::collections::{BTreeMap, HashMap};

use chrono::{Duration, Local, NaiveDate, Utc};
use harrier_core::{Channel, Profile, Sport, ThresholdKind};
use harrier_model::backtest::{BacktestReport, run_backtest};
use harrier_model::capacity::{KalmanState, StateParams, forecast_sequence, strength_set_to_e1rm};
use harrier_model::epochs::{Epoch, EpochStatus, HazardMarker, HazardPrior, detect_change_points};
use harrier_model::fit::{
    FilterOptions, HierarchicalPrior, evaluate_likelihood_with_options, fit_parameters,
};
use harrier_model::library::{
    LoadLevel, LoadVector, SessionTemplate, ThresholdSnapshot, template_to_load,
};
use harrier_model::load::{
    LoadModel, LoadThresholds, SessionInput, StrengthSetInput, ThreeDimLoadModel,
    durability_efforts,
};
use harrier_model::ml::{
    ForecastModel, GbdtConfig, GbdtForecastModel, StackedWeights, extract_session_features,
};
use harrier_model::plan::{
    AdherenceSummary, AvailabilityDay, AvailabilityOverride, CapacityContext, GoalSpec,
    PlanObjective, PlanProblem, PlannedDay, PriorDaySummary, TestScheduleRule, compute_adherence,
    plan_morning_adaptive,
};
use harrier_model::readiness::{
    BaselineConfig, HealthTag, HealthTagKind, ReadinessBand, ReadinessReading, ReadinessStatus,
    build_readiness_overrides, compute_readiness_series, learn_readiness_weight,
    parse_day_note_tag,
};
use harrier_model::response::{
    CapacityObservation, DailyHistory, ElasticNetResponseModel, ObservationKind,
};
use harrier_store::activities::ActivityFilter;
use harrier_store::planner::{
    self as store, CapacityEstimateRow, CapacityRecord, ForecastModelRow, GoalRow, PlanRunRow,
    PlannerSettings, PredictionRow,
};
use harrier_workout::{PlanSpec, PlannedStatus};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::one_planner::template_for_day;
use crate::{Library, Result};

/// Days a forecast under the calendar's planned workouts runs at least.
const PLAN_FORECAST_MIN_DAYS: i64 = 28;

/// Response for `plan_today`: tomorrow's session, targets, readiness indicator, and current plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct TodayPlan {
    pub date: NaiveDate,
    pub session: Option<PlannedDay>,
    pub readiness: Option<ReadinessStatus>,
    pub readiness_band: ReadinessBand,
    pub plan: PlanRunRow,
    pub adherence: AdherenceSummary,
}

/// Summary returned after refitting one capacity model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct RefitSummary {
    pub capacity: String,
    pub n_observations: usize,
    pub log_likelihood: f64,
    pub readiness_weight: f64,
    pub epochs_detected: usize,
    pub current_mean: f64,
    pub current_sd: f64,
}

/// One point on the capacity forecast chart (`capacities_get` and `capacity-forecast` request).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct CapacityPoint {
    pub date: NaiveDate,
    pub mean: f64,
    pub sd: f64,
    pub is_forecast: bool,
}

/// Observation marker on the capacity forecast chart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct CapacityObsPoint {
    pub date: NaiveDate,
    pub value: f64,
    pub kind: ObservationKind,
    pub rpe: Option<f64>,
}

/// Full series returned by `capacities_get` and `DataRequest::CapacityForecast`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct CapacitySeries {
    pub capacity: String,
    pub unit: String,
    pub points: Vec<CapacityPoint>,
    pub observations: Vec<CapacityObsPoint>,
    pub epochs: Vec<Epoch>,
    pub goals: Vec<GoalRow>,
    pub predictions: Vec<PredictionRow>,
}

/// One day of planned vs actual load for the `DataRequest::Plan` chart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PlanVsActualDay {
    pub date: NaiveDate,
    pub template_id: Option<String>,
    pub template_name: Option<String>,
    pub sport: Option<Sport>,
    pub planned_load: f64,
    pub actual_load: f64,
    pub is_test: bool,
    pub pinned: bool,
    pub committed: bool,
}

/// Availability pattern + overrides bundle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct AvailabilityState {
    pub days: Vec<AvailabilityDay>,
    pub overrides: Vec<AvailabilityOverride>,
}

impl Library {
    // --- Settings & CRUD ---

    pub fn planner_settings(&self) -> Result<PlannerSettings> {
        Ok(store::get_settings(&self.conn(), self.athlete())?)
    }

    pub fn set_planner_settings(&self, settings: &PlannerSettings) -> Result<()> {
        Ok(store::set_settings(&self.conn(), self.athlete(), settings)?)
    }

    pub fn list_capacities(&self) -> Result<Vec<CapacityRecord>> {
        Ok(store::list_capacities(&self.conn(), self.athlete())?)
    }

    pub fn availability_get(&self) -> Result<AvailabilityState> {
        let conn = self.conn();
        Ok(AvailabilityState {
            days: store::get_availability(&conn, self.athlete())?,
            overrides: store::list_availability_overrides(&conn, self.athlete(), None, None)?,
        })
    }

    pub fn availability_set_pattern(&self, days: &[AvailabilityDay]) -> Result<AvailabilityState> {
        let conn = self.conn();
        for d in days {
            store::upsert_availability(&conn, self.athlete(), d)?;
        }
        drop(conn);
        self.availability_get()
    }

    pub fn availability_add_override(
        &self,
        ov: &AvailabilityOverride,
    ) -> Result<AvailabilityState> {
        store::upsert_availability_override(&self.conn(), self.athlete(), ov)?;
        self.availability_get()
    }

    pub fn availability_delete_override(&self, date: NaiveDate) -> Result<AvailabilityState> {
        store::delete_availability_override(&self.conn(), self.athlete(), date)?;
        self.availability_get()
    }

    pub fn templates_list(&self) -> Result<Vec<SessionTemplate>> {
        Ok(store::list_templates(&self.conn(), self.athlete())?)
    }

    pub fn templates_upsert(&self, tpl: &SessionTemplate) -> Result<Vec<SessionTemplate>> {
        store::upsert_template(&self.conn(), self.athlete(), tpl)?;
        self.templates_list()
    }

    pub fn templates_set_enabled(&self, id: &str, enabled: bool) -> Result<Vec<SessionTemplate>> {
        store::set_template_enabled(&self.conn(), self.athlete(), id, enabled)?;
        self.templates_list()
    }

    pub fn test_schedules_get(&self) -> Result<Vec<TestScheduleRule>> {
        Ok(store::list_test_schedules(&self.conn(), self.athlete())?)
    }

    pub fn test_schedule_set(&self, rule: &TestScheduleRule) -> Result<Vec<TestScheduleRule>> {
        store::upsert_test_schedule(&self.conn(), self.athlete(), rule)?;
        self.test_schedules_get()
    }

    pub fn goals_list(&self) -> Result<Vec<GoalRow>> {
        Ok(store::list_goals(&self.conn(), self.athlete())?)
    }

    pub fn goals_upsert(&self, goal: &GoalRow) -> Result<Vec<GoalRow>> {
        store::upsert_goal(&self.conn(), self.athlete(), goal)?;
        self.goals_list()
    }

    pub fn goals_delete(&self, id: i64) -> Result<Vec<GoalRow>> {
        store::delete_goal(&self.conn(), self.athlete(), id)?;
        self.goals_list()
    }

    pub fn epoch_set_status(&self, epoch_id: i64, status: EpochStatus) -> Result<()> {
        Ok(store::set_epoch_status(
            &self.conn(),
            self.athlete(),
            epoch_id,
            status,
        )?)
    }

    pub fn forecast_models_list(&self, target: Option<&str>) -> Result<Vec<ForecastModelRow>> {
        Ok(store::list_forecast_models(
            &self.conn(),
            self.athlete(),
            target,
        )?)
    }

    // --- Core adaptive planning & modelling ---

    /// Returns tomorrow's planned session, readiness status, adherence, and active 14-day plan.
    /// Automatically solves a fresh plan if none exists covering `horizon_start`.
    pub fn plan_today(&self, horizon_start: NaiveDate) -> Result<TodayPlan> {
        let existing = store::latest_plan_run(&self.conn(), self.athlete())?;
        let plan = match existing {
            Some(run) if run.days.iter().any(|d| d.date == horizon_start) => run,
            _ => self.plan_solve(horizon_start, None, vec![])?,
        };

        let readiness_series = self.compute_readiness_history(Some(horizon_start))?;
        let latest_ready = readiness_series.last().cloned();
        let band = latest_ready
            .as_ref()
            .map(|r| r.band)
            .unwrap_or(ReadinessBand::InsufficientData);

        let session = plan
            .days
            .iter()
            .find(|d| d.date == horizon_start)
            .or_else(|| plan.days.first())
            .cloned();

        let adherence = self.compute_recent_adherence(
            horizon_start - Duration::days(14),
            horizon_start - Duration::days(1),
        )?;

        Ok(TodayPlan {
            date: horizon_start,
            session,
            readiness: latest_ready,
            readiness_band: band,
            plan,
            adherence,
        })
    }

    /// Re-solves the active horizon with `date` fixed to `template_id` (e.g. Swap or Skip -> `"rest"`).
    pub fn plan_swap_day(&self, date: NaiveDate, template_id: String) -> Result<PlanRunRow> {
        let horizon_start = store::latest_plan_run(&self.conn(), self.athlete())?
            .map(|r| r.horizon_start)
            .unwrap_or(date)
            .min(date);
        self.plan_solve(horizon_start, None, vec![(date, template_id)])
    }

    /// Runs a full planning solve for `horizon_start` (defaulting horizon length from settings)
    /// and saves the resulting `plan_run` + `plan_day` rows.
    pub fn plan_solve(
        &self,
        horizon_start: NaiveDate,
        horizon_days: Option<u32>,
        fixed_days: Vec<(NaiveDate, String)>,
    ) -> Result<PlanRunRow> {
        let settings = self.planner_settings()?;
        let avail = self.availability_get()?;
        let mut templates = self.templates_list()?;
        let mut test_schedules = self.test_schedules_get()?;
        let goal_rows = self.goals_list()?;
        let thresholds = self.threshold_snapshot_on(horizon_start)?;

        let h_days = horizon_days.unwrap_or(settings.horizon_days).clamp(1, 28) as usize;

        // Planned workouts on the calendar are fixed days; an explicit swap
        // for a day wins over them.
        let mut fixed_days = fixed_days;
        for (date, tpl) in self.planned_pins(horizon_start, h_days)? {
            if !fixed_days.iter().any(|(d, _)| *d == date) {
                fixed_days.push((date, tpl.id.clone()));
            }
            templates.push(tpl);
        }

        // Gather recent activity history for prior 2 days + 4-week average load.
        let lookback_start = horizon_start - Duration::days(30);
        let daily_loads =
            self.daily_load_vectors(lookback_start, horizon_start - Duration::days(1))?;

        let mut prior_days = Vec::new();
        for back in [2i64, 1] {
            let dt = horizon_start - Duration::days(back);
            if let Some(lv) = daily_loads.get(&dt) {
                let high_legs = lv.leg_strength >= 30.0 || lv.glycolytic >= 15.0;
                let high_upper = lv.upper_strength >= 30.0;
                let hard = lv.total_load() >= 75.0 || high_legs;
                prior_days.push(PriorDaySummary {
                    date: dt,
                    legs_load: if high_legs {
                        LoadLevel::High
                    } else if lv.total_load() >= 35.0 {
                        LoadLevel::Medium
                    } else {
                        LoadLevel::Low
                    },
                    upper_load: if high_upper {
                        LoadLevel::High
                    } else {
                        LoadLevel::None
                    },
                    is_hard_or_test: hard,
                });
            }
        }

        let total_28d: f64 = (1..=28)
            .filter_map(|i| daily_loads.get(&(horizon_start - Duration::days(i))))
            .map(|lv| lv.total_load())
            .sum();
        let active_days_28d = (1..=28)
            .filter(|&i| {
                daily_loads
                    .get(&(horizon_start - Duration::days(i)))
                    .is_some_and(|lv| lv.total_load() > 5.0)
            })
            .count();
        // Only enforce the 4-week ramp cap once there is a meaningful 4-week baseline
        // (>= 8 active days and >= 150 avg weekly load) so sparse imports or returning athletes
        // don't get an impossibly low cap.
        let prior_4wk_avg_load = if active_days_28d >= 8 && total_28d >= 600.0 {
            total_28d / 4.0
        } else {
            0.0
        };

        // Enrich test schedules with last test date and current SD from stored observations / estimates.
        {
            let conn = self.conn();
            for ts in &mut test_schedules {
                let obs = store::list_observations(
                    &conn,
                    self.athlete(),
                    &ts.capacity,
                    None,
                    Some(horizon_start),
                )?;
                ts.last_test_date = obs
                    .iter()
                    .rev()
                    .find(|o| o.kind == ObservationKind::Exact)
                    .map(|o| o.date);
                let ests = store::list_capacity_estimates(
                    &conn,
                    self.athlete(),
                    &ts.capacity,
                    None,
                    Some(horizon_start),
                )?;
                ts.current_sd = ests.last().map(|e| e.sd);
            }
        }

        // Readiness status and health tags from day notes / events.
        let readiness_series = self.compute_readiness_history(Some(horizon_start))?;
        let latest_ready = readiness_series.last();
        let health_tags = self.collect_health_tags(
            horizon_start - Duration::days(21),
            horizon_start + Duration::days(h_days as i64),
        )?;
        let readiness_overrides =
            build_readiness_overrides(horizon_start, h_days, latest_ready, &health_tags);

        let readiness_penalty = latest_ready
            .and_then(|r| if r.active { r.fatigue_z } else { None })
            .map(|z| z.max(0.0) * 0.25)
            .unwrap_or(0.0);

        let problem = PlanProblem {
            horizon_start,
            horizon_days: h_days,
            templates,
            availability: avail.days,
            overrides: avail.overrides,
            test_schedules,
            readiness_overrides,
            prior_days,
            thresholds,
            tag_levels: settings.tag_levels,
            min_sessions_per_week: settings.min_sessions_per_week,
            max_sessions_per_week: settings.max_sessions_per_week,
            max_ramp_pct: settings.max_ramp_pct,
            prior_4wk_avg_load,
            fixed_days,
            long_day_bonus: 5.0,
            objective: PlanObjective::RulesOnly {
                target_weekly_load: settings.target_weekly_load,
            },
            solver_mode: settings.solver_mode,
        };

        // Check if we have fitted capacity models that beat baselines; otherwise use rules-only.
        let (cap_contexts, use_rules_only) = self.load_capacity_contexts(horizon_start)?;
        let goals: Vec<GoalSpec> = goal_rows
            .iter()
            .filter_map(|g| {
                g.date.map(|date| GoalSpec {
                    event_id: g.event_id,
                    date,
                    capacity: g.capacity.clone(),
                    target_value: g.target_value,
                    weight: g.weight,
                })
            })
            .collect();

        let plan = plan_morning_adaptive(
            &problem,
            &cap_contexts,
            &goals,
            &[],
            readiness_penalty,
            use_rules_only,
            1,
        )?;

        let model_version = if use_rules_only {
            "rules_only_v1"
        } else {
            "adaptive_forecast_v1"
        };
        let solved_at = Utc::now().to_rfc3339();
        let conn = self.conn();
        store::save_plan_run(&conn, self.athlete(), &solved_at, model_version, &plan)?;
        let saved =
            store::latest_plan_run(&conn, self.athlete())?.expect("plan_run was just inserted");
        Ok(saved)
    }

    /// Refits one capacity (or all registered capacities when `capacity` is `None`).
    pub fn model_refit(&self, capacity: Option<&str>) -> Result<Vec<RefitSummary>> {
        let caps = self.list_capacities()?;
        let targets: Vec<CapacityRecord> = match capacity {
            Some(key) => caps.into_iter().filter(|c| c.key == key).collect(),
            None => caps,
        };
        let today = Utc::now().date_naive();
        let from = today - Duration::days(540); // rolling 18 months
        let mut summaries = Vec::new();

        for cap in &targets {
            let (history, base_params, prior_mean, prior_sd) =
                self.build_capacity_history(&cap.key, from, today)?;
            let prior = HierarchicalPrior::from_defaults(&base_params);
            let fit = fit_parameters(&history, &base_params, prior_mean, prior_sd, &prior);

            // Learn readiness fatigue weight.
            let rw = learn_readiness_weight(&history, &fit.params, prior_mean, prior_sd);
            let mut final_params = fit.params.clone();
            final_params.readiness_weight = rw.weight;

            // Run forward filter with Student-t robust errors and collect innovations for BOCPD.
            let opts = FilterOptions {
                student_t_df: Some(4.0),
                ..Default::default()
            };
            let eval = evaluate_likelihood_with_options(
                &history,
                &final_params,
                prior_mean,
                prior_sd,
                &prior,
                &opts,
            );

            // Detect change points (epochs), honouring manual markers and dismissed epochs.
            let existing_epochs = store::list_epochs(&self.conn(), self.athlete(), &cap.key)?;
            let dismissed: Vec<NaiveDate> = existing_epochs
                .iter()
                .filter(|e| e.status == EpochStatus::Dismissed)
                .map(|e| e.start_date)
                .collect();
            let health_tags = self.collect_health_tags(from, today)?;
            let markers: Vec<HazardMarker> = health_tags
                .iter()
                .filter(|t| {
                    !t.cleared
                        && matches!(t.tag, HealthTagKind::Illness | HealthTagKind::Injury { .. })
                })
                .map(|t| HazardMarker {
                    date: t.date,
                    label: format!("{:?}", t.tag),
                    hazard_multiplier: 5.0,
                    window_days: 7,
                })
                .collect();
            let det = detect_change_points(
                &cap.key,
                &eval.innovations,
                &HazardPrior::default(),
                &markers,
                &dismissed,
                0.55,
            );

            // Persist fitted parameters, daily estimates, epochs, and ML models.
            let now_iso = Utc::now().to_rfc3339();
            let conn = self.conn();
            store::save_model_params(
                &conn,
                self.athlete(),
                &cap.key,
                &now_iso,
                &final_params,
                fit.log_likelihood,
                "18m",
            )?;

            let est_rows: Vec<CapacityEstimateRow> = history
                .iter()
                .zip(&eval.steps)
                .map(|(d, st)| {
                    let (mean, sd) = st.filtered.predicted_capacity(&final_params);
                    CapacityEstimateRow {
                        capacity: cap.key.clone(),
                        date: d.date,
                        state_json: serde_json::to_string(&st.filtered).unwrap_or_default(),
                        mean,
                        sd,
                    }
                })
                .collect();
            store::save_capacity_estimates(&conn, self.athlete(), &est_rows)?;

            let mut epochs_added = 0usize;
            for ep in &det.epochs {
                if !existing_epochs
                    .iter()
                    .any(|e| (e.start_date - ep.start_date).num_days().abs() <= 7)
                {
                    store::upsert_epoch(&conn, self.athlete(), ep)?;
                    epochs_added += 1;
                }
            }

            // Train pure-Rust GBDT and Elastic Net models and register them in `forecast_model`.
            let gbdt = GbdtForecastModel::fit(&history, &GbdtConfig::default());
            let enet = ElasticNetResponseModel::fit(&history, 0.8, 0.5);
            let _ = (&gbdt, &enet);
            let models_to_save = [
                ("linear_ff", "mechanistic", 0.65),
                ("elastic_net", "statistical", 0.15),
                ("gbdt_rust", "gbdt", 0.20),
            ];
            for (mid, kind, w) in models_to_save {
                store::upsert_forecast_model(
                    &conn,
                    self.athlete(),
                    &ForecastModelRow {
                        id: format!("{}_{}", cap.key, mid),
                        kind: kind.into(),
                        target: cap.key.clone(),
                        version: 1,
                        artifact_path: String::new(),
                        backtest_json: "{}".into(),
                        stack_weight: w,
                    },
                )?;
            }

            let (current_mean, current_sd) = eval.final_state.predicted_capacity(&final_params);
            summaries.push(RefitSummary {
                capacity: cap.key.clone(),
                n_observations: fit.n_observations,
                log_likelihood: fit.log_likelihood,
                readiness_weight: rw.weight,
                epochs_detected: epochs_added,
                current_mean,
                current_sd,
            });
        }

        Ok(summaries)
    }

    /// Runs walk-forward backtest over `[from, to]`, persists model scores & predictions,
    /// and returns the full [`BacktestReport`].
    pub fn backtest_run(
        &self,
        capacity: &str,
        from: Option<NaiveDate>,
        to: Option<NaiveDate>,
    ) -> Result<BacktestReport> {
        let end = to.unwrap_or_else(|| Utc::now().date_naive());
        let start = from.unwrap_or_else(|| end - Duration::days(365));
        let (history, base_params, prior_mean, prior_sd) =
            self.build_capacity_history(capacity, start, end)?;

        let report = run_backtest(capacity, &history, &base_params, prior_mean, prior_sd, 3);

        // Save model scores and prediction-vs-actual points for charts.
        let conn = self.conn();
        let best_weights = if report.use_rules_only_fallback {
            StackedWeights::uniform(vec![report.selected_model.clone()])
        } else {
            StackedWeights::uniform(
                report
                    .scores
                    .iter()
                    .filter(|s| !s.model_name.starts_with("baseline_"))
                    .map(|s| s.model_name.clone())
                    .collect(),
            )
        };
        for sc in &report.scores {
            let weight = best_weights
                .model_ids
                .iter()
                .position(|id| id == &sc.model_name)
                .and_then(|i| best_weights.weights.get(i).copied())
                .unwrap_or(0.0);
            store::upsert_forecast_model(
                &conn,
                self.athlete(),
                &ForecastModelRow {
                    id: format!("{}_{}", capacity, sc.model_name),
                    kind: if sc.model_name.starts_with("baseline_") {
                        "baseline".into()
                    } else {
                        "candidate".into()
                    },
                    target: capacity.to_string(),
                    version: 1,
                    artifact_path: String::new(),
                    backtest_json: serde_json::to_string(&serde_json::json!({
                        "mean_log_loss": sc.mean_log_loss,
                        "mae": sc.mae,
                        "mape_pct": sc.mape_pct,
                        "bias": sc.bias,
                        "coverage_80": sc.coverage_80,
                        "bound_agreement": sc.bound_agreement,
                        "n_exact": sc.n_exact,
                        "n_bounded": sc.n_bounded,
                        "use_rules_only_fallback": report.use_rules_only_fallback,
                    }))
                    .unwrap_or_else(|_| "{}".into()),
                    stack_weight: weight,
                },
            )?;
        }

        if let Some(sel) = report
            .scores
            .iter()
            .find(|s| s.model_name == report.selected_model)
        {
            for pt in &sel.points {
                let _ = store::save_prediction(
                    &conn,
                    self.athlete(),
                    &PredictionRow {
                        id: 0,
                        capacity: capacity.to_string(),
                        made_on: pt.date - Duration::days(1),
                        for_date: pt.date,
                        mean: pt.predicted_mean,
                        sd: pt.predicted_sd,
                        actual: Some(pt.actual),
                        kind: pt.kind,
                        rpe: pt.rpe,
                        model_id: sel.model_name.clone(),
                    },
                );
            }
        }

        Ok(report)
    }

    /// Returns historical filtered/estimated capacity + optional future forecast under
    /// the current plan, along with test observations, epochs, goals, and predictions.
    pub fn capacities_get(
        &self,
        capacity: &str,
        from: Option<NaiveDate>,
        to: Option<NaiveDate>,
        include_planned: bool,
    ) -> Result<CapacitySeries> {
        let planned: Vec<(NaiveDate, LoadVector)> = if include_planned {
            store::latest_plan_run(&self.conn(), self.athlete())?
                .map(|plan| plan.days.iter().map(|d| (d.date, d.total_vector)).collect())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        self.capacity_series(capacity, from, to, &planned)
    }

    /// Like [`Self::capacities_get`], but forecast under the planned
    /// workouts on the calendar with plan `spec` laid out from `start` in
    /// place of plan `replacing`'s workouts still to do: what the forecast
    /// would be with the plan saved. Without a plan, under the calendar.
    pub fn capacities_with_plan(
        &self,
        capacity: &str,
        spec: Option<&PlanSpec>,
        start: Option<NaiveDate>,
        replacing: Option<i64>,
    ) -> Result<CapacitySeries> {
        let first = Local::now().date_naive() + Duration::days(1);
        let draft = match (spec, start) {
            (Some(spec), Some(start)) => self.preview_plan(spec, start)?,
            _ => Vec::new(),
        };
        let end = draft
            .iter()
            .map(|v| v.planned.date)
            .max()
            .unwrap_or(first)
            .max(first + Duration::days(PLAN_FORECAST_MIN_DAYS - 1));
        let on_calendar = self.planned(first, end)?.into_iter().filter(|v| {
            v.planned.status == PlannedStatus::Planned
                && v.planned.activity_id.is_none()
                && (replacing.is_none() || v.planned.plan_id != replacing)
        });
        let thresholds = self.threshold_snapshot_on(first)?;
        let tag_levels = self.planner_settings()?.tag_levels;
        let mut daily: BTreeMap<NaiveDate, LoadVector> = BTreeMap::new();
        let mut day = first;
        while day <= end {
            daily.insert(day, LoadVector::zero());
            day += Duration::days(1);
        }
        for v in on_calendar.chain(draft) {
            if let Some(total) = daily.get_mut(&v.planned.date) {
                let load = template_to_load(&template_for_day(&[&v]), &thresholds, &tag_levels);
                *total = total.add(load.vector);
            }
        }
        let planned: Vec<(NaiveDate, LoadVector)> = daily.into_iter().collect();
        self.capacity_series(capacity, None, None, &planned)
    }

    /// Capacity history from `from` to `to`, forecast on through the
    /// consecutive `planned` days' loads.
    fn capacity_series(
        &self,
        capacity: &str,
        from: Option<NaiveDate>,
        to: Option<NaiveDate>,
        planned: &[(NaiveDate, LoadVector)],
    ) -> Result<CapacitySeries> {
        let conn = self.conn();
        let caps = store::list_capacities(&conn, self.athlete())?;
        let unit = caps
            .iter()
            .find(|c| c.key == capacity)
            .map(|c| c.unit.clone())
            .unwrap_or_else(|| "W".into());

        let ests = store::list_capacity_estimates(&conn, self.athlete(), capacity, from, to)?;
        let obs_rows = store::list_observations(&conn, self.athlete(), capacity, from, to)?;
        let epochs = store::list_epochs(&conn, self.athlete(), capacity)?;
        let goals: Vec<GoalRow> = store::list_goals(&conn, self.athlete())?
            .into_iter()
            .filter(|g| g.capacity == capacity)
            .collect();
        let predictions = store::list_predictions(&conn, self.athlete(), capacity, from, to)?;
        let latest_params = store::latest_model_params(&conn, self.athlete(), capacity)?;
        drop(conn);

        let mut points: Vec<CapacityPoint> = ests
            .iter()
            .map(|e| CapacityPoint {
                date: e.date,
                mean: e.mean,
                sd: e.sd,
                is_forecast: false,
            })
            .collect();

        // If no stored estimates yet, synthesize a baseline estimate point from thresholds so the chart renders cleanly.
        let params = latest_params
            .map(|m| m.params)
            .unwrap_or_else(|| default_params_for(capacity));
        let last_state = ests
            .last()
            .and_then(|e| serde_json::from_str::<KalmanState>(&e.state_json).ok())
            .unwrap_or_else(|| {
                let th = self
                    .threshold_snapshot_on(Utc::now().date_naive())
                    .unwrap_or_default();
                let init_val = default_prior_mean(capacity, &th);
                KalmanState::initial(init_val, 15.0)
            });

        let daily_w: Vec<f64> = planned
            .iter()
            .map(|(_, v)| v.dot(&params.load_weights))
            .collect();
        let forecast = forecast_sequence(&last_state, &params, &daily_w);
        for (&(date, _), (mean, sd)) in planned.iter().zip(forecast) {
            if from.is_none_or(|f| date >= f) && to.is_none_or(|t| date <= t) {
                points.push(CapacityPoint {
                    date,
                    mean,
                    sd,
                    is_forecast: true,
                });
            }
        }

        let observations = obs_rows
            .into_iter()
            .map(|o| CapacityObsPoint {
                date: o.date,
                value: o.value,
                kind: o.kind,
                rpe: o.rpe,
            })
            .collect();

        Ok(CapacitySeries {
            capacity: capacity.to_string(),
            unit,
            points,
            observations,
            epochs,
            goals,
            predictions,
        })
    }

    /// Returns planned vs actual load per day for the `DataRequest::Plan` chart.
    pub fn plan_vs_actual(&self, from: NaiveDate, to: NaiveDate) -> Result<Vec<PlanVsActualDay>> {
        let actual_loads = self.daily_load_vectors(from, to)?;
        let latest_plan = store::latest_plan_run(&self.conn(), self.athlete())?;
        let plan_map: HashMap<NaiveDate, &PlannedDay> = latest_plan
            .as_ref()
            .map(|p| p.days.iter().map(|d| (d.date, d)).collect())
            .unwrap_or_default();

        let mut out = Vec::new();
        let mut cur = from;
        while cur <= to {
            let act = actual_loads
                .get(&cur)
                .map(|lv| lv.total_load())
                .unwrap_or(0.0);
            if let Some(pd) = plan_map.get(&cur) {
                out.push(PlanVsActualDay {
                    date: cur,
                    template_id: Some(pd.template_id.clone()),
                    template_name: Some(pd.template_name.clone()),
                    sport: pd.sport,
                    planned_load: pd.total_vector.total_load(),
                    actual_load: act,
                    is_test: pd.is_test,
                    pinned: pd.pinned,
                    committed: pd.committed,
                });
            } else {
                out.push(PlanVsActualDay {
                    date: cur,
                    template_id: None,
                    template_name: None,
                    sport: None,
                    planned_load: 0.0,
                    actual_load: act,
                    is_test: false,
                    pinned: false,
                    committed: false,
                });
            }
            cur += Duration::days(1);
        }
        Ok(out)
    }

    // --- Internal data assembly helpers ---

    pub fn compute_readiness_history(
        &self,
        up_to: Option<NaiveDate>,
    ) -> Result<Vec<ReadinessStatus>> {
        let metrics =
            harrier_store::profile::body_metrics(&self.conn(), self.athlete(), &[], None, up_to)?;
        let mut by_date: BTreeMap<NaiveDate, ReadinessReading> = BTreeMap::new();
        for m in metrics {
            let entry = by_date.entry(m.date).or_insert_with(|| ReadinessReading {
                date: m.date,
                hrv_rmssd: None,
                ln_rmssd: None,
                resting_hr: None,
                sleep_h: None,
            });
            match m.kind.as_str() {
                "hrv" | "rmssd" | "hrv_rmssd" => entry.hrv_rmssd = Some(m.value),
                "lnrmssd" | "ln_rmssd" | "hrv_ln_rmssd" => entry.ln_rmssd = Some(m.value),
                "resting_hr" | "rhr" => entry.resting_hr = Some(m.value),
                "sleep_h" | "sleep" => entry.sleep_h = Some(m.value),
                _ => {}
            }
        }
        let readings: Vec<ReadinessReading> = by_date.into_values().collect();
        Ok(compute_readiness_series(
            &readings,
            &BaselineConfig::default(),
        ))
    }

    fn collect_health_tags(&self, from: NaiveDate, to: NaiveDate) -> Result<Vec<HealthTag>> {
        let conn = self.conn();
        let notes =
            harrier_store::calendar::day_notes(&conn, self.athlete(), Some(from), Some(to))?;
        let events = harrier_store::calendar::events(&conn, self.athlete(), Some(from), Some(to))?;
        let mut tags = Vec::new();
        for n in notes {
            for raw in &n.tags {
                if let Some(kind) = parse_day_note_tag(raw) {
                    tags.push(HealthTag {
                        date: n.date,
                        tag: kind,
                        cleared: false,
                    });
                }
            }
        }
        for e in events {
            match e.kind {
                harrier_core::calendar::EventKind::Illness => tags.push(HealthTag {
                    date: e.date,
                    tag: HealthTagKind::Illness,
                    cleared: false,
                }),
                harrier_core::calendar::EventKind::Travel => tags.push(HealthTag {
                    date: e.date,
                    tag: HealthTagKind::Travel,
                    cleared: false,
                }),
                _ => {}
            }
        }
        Ok(tags)
    }

    fn threshold_snapshot_on(&self, date: NaiveDate) -> Result<ThresholdSnapshot> {
        let thresholds = harrier_store::profile::thresholds(&self.conn(), self.athlete())?;
        let mut snap = ThresholdSnapshot::default();
        for t in thresholds {
            if t.valid_from > date {
                continue;
            }
            match (t.sport, t.kind) {
                (Some(Sport::Bike) | None, ThresholdKind::Cp | ThresholdKind::Ftp) => {
                    snap.bike_cp_w = t.value
                }
                (Some(Sport::Bike) | None, ThresholdKind::WPrime) => snap.bike_w_prime_j = t.value,
                (Some(Sport::Run), ThresholdKind::Cp | ThresholdKind::Ftp) => {
                    snap.run_cp_w = t.value
                }
                _ => {}
            }
        }
        Ok(snap)
    }

    fn daily_load_vectors(
        &self,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<BTreeMap<NaiveDate, LoadVector>> {
        let filter = ActivityFilter {
            from: Some(from),
            to: Some(to),
            ..Default::default()
        };
        let acts = self.list_activities(&filter)?;
        let load_model = ThreeDimLoadModel;
        let profile = self.profile()?;
        let mut map: BTreeMap<NaiveDate, LoadVector> = BTreeMap::new();

        for act in acts {
            let streams = self
                .streams(act.id, &[Channel::Power, Channel::Hr, Channel::Speed])
                .unwrap_or_default();
            let sets = harrier_store::strength::sets(&self.conn(), act.id).unwrap_or_default();
            let strength_sets: Vec<StrengthSetInput> = sets
                .into_iter()
                .map(|s| {
                    let is_lower = is_lower_body_exercise(&s.exercise_name);
                    StrengthSetInput {
                        exercise: s.exercise_name,
                        is_lower_body: is_lower,
                        reps: s.reps.unwrap_or(0),
                        load_kg: s.load_kg.unwrap_or(0.0),
                        rpe: s.rpe,
                        rir: s.rir,
                        warmup: s.warmup,
                    }
                })
                .collect();

            let local_date = act.local_date();
            let input = SessionInput {
                date: local_date,
                sport: act.fields.sport,
                duration_s: act.fields.duration_s,
                power_w: streams.get(Channel::Power).map(|v| v.to_vec()),
                hr_bpm: streams.get(Channel::Hr).map(|v| v.to_vec()),
                speed_mps: streams.get(Channel::Speed).map(|v| v.to_vec()),
                rpe: act.fields.rpe,
                strength_sets,
                thresholds: load_thresholds(
                    &profile,
                    act.fields.sport,
                    act.fields.sub_sport.as_deref(),
                    local_date,
                ),
            };
            let lv = load_model.compute_load(&input);
            let entry = map.entry(local_date).or_insert_with(LoadVector::zero);
            *entry = entry.add(lv);
        }
        Ok(map)
    }

    pub(crate) fn build_capacity_history(
        &self,
        capacity: &str,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<(Vec<DailyHistory>, StateParams, f64, f64)> {
        let settings = self.planner_settings()?;
        let th = self.threshold_snapshot_on(to)?;
        let base_params = default_params_for(capacity);
        let prior_mean = default_prior_mean(capacity, &th);
        let prior_sd = 20.0;

        let loads_map = self.daily_load_vectors(from, to)?;
        let readiness_series = self.compute_readiness_history(Some(to))?;
        let ready_map: HashMap<NaiveDate, f64> = readiness_series
            .into_iter()
            .filter_map(|r| r.fatigue_z.map(|z| (r.date, z)))
            .collect();

        // Stored explicit observations.
        let mut obs_by_date: HashMap<NaiveDate, Vec<CapacityObservation>> = HashMap::new();
        for o in
            store::list_observations(&self.conn(), self.athlete(), capacity, Some(from), Some(to))?
        {
            obs_by_date
                .entry(o.date)
                .or_default()
                .push(CapacityObservation {
                    date: o.date,
                    value: o.value,
                    kind: o.kind,
                    rpe: o.rpe,
                    rir: o.rir,
                    noise_sd: o.noise_sd,
                    device_id: None,
                    duration_s: None,
                });
        }

        // Also derive observations from test_intervals, durability efforts, and strength sets!
        let filter = ActivityFilter {
            from: Some(from),
            to: Some(to),
            ..Default::default()
        };
        let acts = self.list_activities(&filter)?;
        let load_vec_series: Vec<LoadVector> = loads_map.values().copied().collect();

        for (act_idx, act) in acts.iter().enumerate() {
            let act_date = act.local_date();
            // How hard it went: its RPE, else its hardest set's (RIR as RPE).
            let effort = self.peak_effort(act)?;
            // Save rich session features for ML models.
            if let Ok(streams) =
                self.streams(act.id, &[Channel::Power, Channel::Hr, Channel::Speed])
            {
                let s_in = SessionInput {
                    date: act_date,
                    sport: act.fields.sport,
                    duration_s: act.fields.duration_s,
                    power_w: streams.get(Channel::Power).map(|v| v.to_vec()),
                    hr_bpm: streams.get(Channel::Hr).map(|v| v.to_vec()),
                    speed_mps: streams.get(Channel::Speed).map(|v| v.to_vec()),
                    rpe: act.fields.rpe,
                    strength_sets: vec![],
                    thresholds: LoadThresholds {
                        cp_w: th.bike_cp_w,
                        w_prime_j: th.bike_w_prime_j,
                        pmax_w: th.bike_pmax_w,
                        ..Default::default()
                    },
                };
                let feats = extract_session_features(
                    &s_in,
                    &load_vec_series,
                    act_idx.min(load_vec_series.len().saturating_sub(1)),
                    None,
                    None,
                    None,
                );
                if let Ok(fj) = serde_json::to_string(&feats) {
                    let _ = store::save_session_features(&self.conn(), act.id, &fj, feats.version);
                }

                if capacity == "bike_durability_20m" && act.fields.sport == Sport::Bike {
                    if let Some(p) = streams.get(Channel::Power) {
                        for (dur, pw) in durability_efforts(p, th.bike_cp_w, 2000.0, None) {
                            if dur == 1200 {
                                obs_by_date.entry(act_date).or_default().push(
                                    CapacityObservation {
                                        date: act_date,
                                        value: pw,
                                        kind: if act.fields.is_test
                                            || effort.is_some_and(|r| r >= 9.5)
                                        {
                                            ObservationKind::Exact
                                        } else {
                                            ObservationKind::LowerBound
                                        },
                                        rpe: effort,
                                        rir: None,
                                        noise_sd: None,
                                        device_id: act.fields.device.clone(),
                                        duration_s: Some(1200.0),
                                    },
                                );
                            }
                        }
                    }
                }
            }

            if (capacity == "bike_cp_curve" && act.fields.sport == Sport::Bike)
                || (capacity == "run_cp_curve" && act.fields.sport == Sport::Run)
            {
                let intervals =
                    harrier_store::cp::test_intervals(&self.conn(), act.id).unwrap_or_default();
                for iv in intervals {
                    if let Some(pw) = iv.avg_power {
                        if iv.duration_s >= 180.0 {
                            let implied_cp = (pw - th.bike_w_prime_j / iv.duration_s).max(50.0);
                            obs_by_date
                                .entry(act_date)
                                .or_default()
                                .push(CapacityObservation {
                                    date: act_date,
                                    value: implied_cp,
                                    kind: if act.fields.is_test || effort.is_none_or(|r| r >= 9.5) {
                                        ObservationKind::Exact
                                    } else {
                                        ObservationKind::LowerBound
                                    },
                                    rpe: effort,
                                    rir: None,
                                    noise_sd: None,
                                    device_id: act.fields.device.clone(),
                                    duration_s: Some(iv.duration_s),
                                });
                        }
                    }
                }
            } else if capacity.starts_with("e1rm_") && act.fields.sport == Sport::Strength {
                let target_slug = capacity.trim_start_matches("e1rm_").replace('_', "-");
                let sets = harrier_store::strength::sets(&self.conn(), act.id).unwrap_or_default();
                let observations = sets
                    .iter()
                    .filter(|s| !s.warmup && s.exercise_key == target_slug)
                    .filter_map(|s| {
                        let (e1rm, kind, sd) = strength_set_to_e1rm(
                            settings.rpe_table,
                            s.load_kg?,
                            s.reps?,
                            s.rpe,
                            s.rir,
                        )?;
                        Some(CapacityObservation {
                            date: act_date,
                            value: e1rm,
                            kind,
                            // RPE carries the set's effort, RIR as RPE
                            // when only RIR was logged.
                            rpe: harrier_core::strength::set_rpe(s.rpe, s.rir),
                            rir: s.rir,
                            noise_sd: Some(sd),
                            device_id: None,
                            duration_s: None,
                        })
                    })
                    .collect::<Vec<_>>();
                obs_by_date
                    .entry(act_date)
                    .or_default()
                    .extend(session_strength_observations(observations));
            }
        }

        // Build contiguous daily sequence `[from, to]`.
        let mut history = Vec::new();
        let mut cur = from;
        while cur <= to {
            history.push(DailyHistory {
                date: cur,
                load: loads_map
                    .get(&cur)
                    .copied()
                    .unwrap_or_else(LoadVector::zero),
                observations: obs_by_date.remove(&cur).unwrap_or_default(),
                readiness_fatigue_z: ready_map.get(&cur).copied(),
            });
            cur += Duration::days(1);
        }

        Ok((history, base_params, prior_mean, prior_sd))
    }

    fn load_capacity_contexts(
        &self,
        horizon_start: NaiveDate,
    ) -> Result<(Vec<CapacityContext>, bool)> {
        let caps = self.list_capacities()?;
        let from = horizon_start - Duration::days(180);
        let to = horizon_start - Duration::days(1);
        let mut contexts = Vec::new();
        let mut any_beat_baselines = false;

        for cap in caps {
            let latest_params = store::latest_model_params(&self.conn(), self.athlete(), &cap.key)?;
            let models = store::list_forecast_models(&self.conn(), self.athlete(), Some(&cap.key))?;
            let beats = models.iter().any(|m| {
                serde_json::from_str::<serde_json::Value>(&m.backtest_json)
                    .ok()
                    .and_then(|v| v.get("use_rules_only_fallback").and_then(|b| b.as_bool()))
                    == Some(false)
            });
            if beats {
                any_beat_baselines = true;
            }
            if let Some(mp) = latest_params {
                let (history, _, prior_mean, prior_sd) =
                    self.build_capacity_history(&cap.key, from, to)?;
                contexts.push(CapacityContext {
                    capacity: cap.key,
                    history,
                    params: mp.params,
                    prior_mean,
                    prior_sd,
                    fatigue_ceiling: None,
                    busso: None,
                });
            }
        }

        let use_rules_only = !any_beat_baselines || contexts.is_empty();
        Ok((contexts, use_rules_only))
    }

    fn compute_recent_adherence(&self, from: NaiveDate, to: NaiveDate) -> Result<AdherenceSummary> {
        let plan_days = self.plan_vs_actual(from, to)?;
        let planned: Vec<(NaiveDate, String, Option<Sport>, f64)> = plan_days
            .iter()
            .filter_map(|d| {
                d.template_id
                    .as_ref()
                    .map(|tid| (d.date, tid.clone(), d.sport, d.planned_load))
            })
            .collect();
        let filter = ActivityFilter {
            from: Some(from),
            to: Some(to),
            ..Default::default()
        };
        let acts = self.list_activities(&filter)?;
        let loads = self.daily_load_vectors(from, to)?;
        let mut act_sport: HashMap<NaiveDate, Sport> = HashMap::new();
        for a in acts {
            act_sport.entry(a.local_date()).or_insert(a.fields.sport);
        }
        let actuals: Vec<(NaiveDate, Option<Sport>, f64)> = loads
            .into_iter()
            .map(|(dt, lv)| (dt, act_sport.get(&dt).copied(), lv.total_load()))
            .collect();
        Ok(compute_adherence(&planned, &actuals))
    }
}

/// The athlete's thresholds in effect for a session, the model's defaults
/// standing in for missing ones.
fn load_thresholds(
    profile: &Profile,
    sport: Sport,
    sub_sport: Option<&str>,
    date: NaiveDate,
) -> LoadThresholds {
    let fallback = LoadThresholds::default();
    let t = |kind| profile.threshold_value(kind, sport, sub_sport, date);
    LoadThresholds {
        cp_w: t(ThresholdKind::Cp)
            .or_else(|| t(ThresholdKind::Ftp))
            .unwrap_or(fallback.cp_w),
        w_prime_j: t(ThresholdKind::WPrime).unwrap_or(fallback.w_prime_j),
        pmax_w: fallback.pmax_w,
        lthr_bpm: t(ThresholdKind::Lthr).unwrap_or(fallback.lthr_bpm),
        max_hr_bpm: t(ThresholdKind::MaxHr).unwrap_or(fallback.max_hr_bpm),
        rest_hr_bpm: t(ThresholdKind::RestHr).unwrap_or(fallback.rest_hr_bpm),
        threshold_speed_mps: t(ThresholdKind::ThresholdPace)
            .unwrap_or(fallback.threshold_speed_mps),
        female: profile.sex.as_deref() == Some("female"),
    }
}

/// A session's e1RM observations of one lift, from those of its sets: the
/// highest estimate from sets near or at failure, and the highest lower
/// bound from easier sets (such as 4+ in reserve) when it says more, so an
/// easy set neither stands in for a hard one nor is lost when it shows
/// more strength.
fn session_strength_observations(sets: Vec<CapacityObservation>) -> Vec<CapacityObservation> {
    let best = |bound: bool| {
        sets.iter()
            .filter(|o| (o.kind == ObservationKind::LowerBound) == bound)
            .max_by(|a, b| a.value.total_cmp(&b.value))
            .cloned()
    };
    let estimate = best(false);
    let floor = best(true).filter(|f| estimate.as_ref().is_none_or(|e| f.value > e.value));
    estimate.into_iter().chain(floor).collect()
}

fn default_params_for(capacity: &str) -> StateParams {
    if capacity.contains("squat") || capacity.contains("deadlift") {
        StateParams::default_strength_lower()
    } else if capacity.contains("bench") || capacity.contains("press") || capacity.contains("row") {
        StateParams::default_strength_upper()
    } else {
        StateParams::default_bike_cp()
    }
}

fn default_prior_mean(capacity: &str, th: &ThresholdSnapshot) -> f64 {
    if capacity == "run_cp_curve" {
        th.run_cp_w
    } else if capacity.contains("squat") || capacity.contains("deadlift") {
        th.lower_e1rm_kg
    } else if capacity.contains("bench") || capacity.contains("press") {
        th.upper_e1rm_kg
    } else if capacity.contains("durability") {
        th.bike_cp_w * 0.92
    } else {
        th.bike_cp_w
    }
}

fn is_lower_body_exercise(name: &str) -> bool {
    let l = name.to_ascii_lowercase();
    l.contains("squat")
        || l.contains("deadlift")
        || l.contains("lunge")
        || l.contains("thrust")
        || l.contains("leg")
        || l.contains("calf")
        || l.contains("rdl")
}

/// Compile-time check that the service layer can construct stacked ensembles cleanly.
pub fn _stack_helper(
    model_ids: Vec<String>,
    models: &[&dyn ForecastModel],
    history: &[DailyHistory],
    planned: &[LoadVector],
) -> (f64, f64) {
    let w = StackedWeights::uniform(model_ids);
    let (m, sd, _) = w.predict(models, history, planned, planned.len().saturating_sub(1));
    (m, sd)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obs(value: f64, kind: ObservationKind) -> CapacityObservation {
        CapacityObservation {
            date: NaiveDate::from_ymd_opt(2026, 12, 17).unwrap(),
            value,
            kind,
            rpe: None,
            rir: None,
            noise_sd: None,
            device_id: None,
            duration_s: None,
        }
    }

    #[test]
    fn easy_sets_add_a_floor_only_when_it_says_more() {
        let kinds = |v: Vec<CapacityObservation>| -> Vec<(f64, ObservationKind)> {
            v.into_iter().map(|o| (o.value, o.kind)).collect()
        };
        use ObservationKind::*;
        // The hard sets' best estimate, and the easy set's floor above it.
        let got = session_strength_observations(vec![
            obs(100.0, SubMaximal),
            obs(104.0, SubMaximal),
            obs(110.0, LowerBound),
            obs(90.0, LowerBound),
        ]);
        assert_eq!(kinds(got), [(104.0, SubMaximal), (110.0, LowerBound)]);
        // A floor below the estimate adds nothing.
        let got = session_strength_observations(vec![obs(100.0, Exact), obs(95.0, LowerBound)]);
        assert_eq!(kinds(got), [(100.0, Exact)]);
        // Only easy sets: their floor.
        let got = session_strength_observations(vec![obs(95.0, LowerBound)]);
        assert_eq!(kinds(got), [(95.0, LowerBound)]);
        assert!(session_strength_observations(vec![]).is_empty());
    }
}
