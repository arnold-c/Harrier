//! Mixed-integer linear programming (MILP) planner, pure-Rust beam-search fallback,
//! constraint verifier, and explanation builder.

pub mod beam;
pub mod explain;
pub mod forecast;
pub mod problem;
pub mod solve;

use chrono::{Datelike, NaiveDate, Weekday};
use harrier_core::Sport;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::library::{
    LoadLevel, LoadVector, SessionTemplate, TagLevels, TemplateLoad, ThresholdSnapshot,
};

pub use beam::solve_beam;
pub use explain::{DayExplanation, explain_plan};
pub use forecast::{
    AdherenceDay, AdherenceSummary, CapacityContext, GoalSpec, build_forecast_objective,
    compute_adherence, plan_morning_adaptive, solve_with_relinearisation,
};
pub use problem::{PreparedProblem, verify_plan};
pub use solve::{solve_milp, solve_top_k};

/// Solver backend selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum SolverMode {
    #[default]
    Milp,
    BeamSearch,
}

/// Weekly recurring availability rule for a single weekday.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct AvailabilityDay {
    pub weekday: Weekday,
    pub available: bool,
    pub max_minutes: u32,
    pub pinned_sport: Option<Sport>,
    #[serde(default)]
    pub second_slot: bool,
    #[serde(default)]
    pub preferred_long_day: bool,
}

impl AvailabilityDay {
    pub fn default_week() -> Vec<Self> {
        use Weekday::*;
        vec![
            Self {
                weekday: Mon,
                available: true,
                max_minutes: 75,
                pinned_sport: None,
                second_slot: false,
                preferred_long_day: false,
            },
            Self {
                weekday: Tue,
                available: true,
                max_minutes: 75,
                pinned_sport: None,
                second_slot: false,
                preferred_long_day: false,
            },
            Self {
                weekday: Wed,
                available: true,
                max_minutes: 90,
                pinned_sport: None,
                second_slot: false,
                preferred_long_day: false,
            },
            Self {
                weekday: Thu,
                available: true,
                max_minutes: 75,
                pinned_sport: None,
                second_slot: false,
                preferred_long_day: false,
            },
            Self {
                weekday: Fri,
                available: true,
                max_minutes: 60,
                pinned_sport: None,
                second_slot: false,
                preferred_long_day: false,
            },
            Self {
                weekday: Sat,
                available: true,
                max_minutes: 180,
                pinned_sport: None,
                second_slot: false,
                preferred_long_day: true,
            },
            Self {
                weekday: Sun,
                available: true,
                max_minutes: 150,
                pinned_sport: None,
                second_slot: false,
                preferred_long_day: true,
            },
        ]
    }
}

/// Date-specific availability override (holidays, travel, busy day).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct AvailabilityOverride {
    pub date: NaiveDate,
    pub available: bool,
    pub max_minutes: u32,
}

/// Per-capacity test scheduling rule.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct TestScheduleRule {
    pub capacity: String,
    pub spacing_days_min: u32,
    pub spacing_days_max: u32,
    pub preferred_weekday: Option<Weekday>,
    /// If current uncertainty SD exceeds this limit, trigger a test early.
    pub max_sd: Option<f64>,
    pub last_test_date: Option<NaiveDate>,
    pub current_sd: Option<f64>,
}

/// Readiness / health override restricting what can be planned on a given date.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct DayReadinessOverride {
    pub date: NaiveDate,
    /// Illness active: must rest.
    pub force_rest: bool,
    /// Low HRV + elevated RHR: easy aerobic or rest only, no tests.
    pub easy_aerobic_or_rest_only: bool,
    /// Recovery ramp after illness: no key or test sessions.
    pub no_hard_sessions: bool,
    /// Tests are disallowed unless readiness is normal.
    pub block_tests: bool,
    /// Injured body areas: templates loading these areas are blocked.
    #[serde(default)]
    pub blocked_body_areas: Vec<String>,
    /// Human-readable reasons for any active overrides.
    #[serde(default)]
    pub reasons: Vec<String>,
}

/// Summary of an already-completed day immediately before `horizon_start`,
/// so 48h freshness, muscle recovery, and 2-hard-days-in-a-row constraints hold across the boundary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct PriorDaySummary {
    pub date: NaiveDate,
    pub legs_load: LoadLevel,
    pub upper_load: LoadLevel,
    pub is_hard_or_test: bool,
}

/// Objective specification consumed by the MILP / beam solver.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum PlanObjective {
    /// Phase 1 rules-only objective: track weekly load target with balanced sport mix
    /// and preference for preferred long-ride days.
    RulesOnly { target_weekly_load: f64 },
    /// Phase 5 forecast-based linearised objective:
    /// `day_template_value[d][s]` is the linearised marginal contribution of placing
    /// template `s` on day `d` to weighted goal performance + end-of-horizon fitness
    /// minus fatigue/readiness penalties.
    ForecastLinear {
        day_template_value: Vec<Vec<f64>>,
        /// Optional description of the forecast objective.
        label: String,
    },
}

/// Complete configuration for one planning solve.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanProblem {
    pub horizon_start: NaiveDate,
    pub horizon_days: usize,
    pub templates: Vec<SessionTemplate>,
    pub availability: Vec<AvailabilityDay>,
    pub overrides: Vec<AvailabilityOverride>,
    pub test_schedules: Vec<TestScheduleRule>,
    pub readiness_overrides: Vec<DayReadinessOverride>,
    pub prior_days: Vec<PriorDaySummary>,
    pub thresholds: ThresholdSnapshot,
    pub tag_levels: TagLevels,
    pub min_sessions_per_week: u32,
    pub max_sessions_per_week: u32,
    /// Maximum allowed weekly load as a ratio of `prior_4wk_avg_load` (e.g. 1.15 = +15%).
    pub max_ramp_pct: f64,
    /// Average weekly load over the previous 4 weeks. 0.0 disables the ramp ceiling.
    pub prior_4wk_avg_load: f64,
    /// Days pinned to an exact template (e.g. from `plan_swap_day`).
    pub fixed_days: Vec<(NaiveDate, String)>,
    /// Bonus for placing long endurance rides on preferred long days.
    pub long_day_bonus: f64,
    /// Objective function (Phase 1 rules-only or Phase 5 forecast-linear).
    pub objective: PlanObjective,
    pub solver_mode: SolverMode,
}

impl PlanProblem {
    pub fn default_for(horizon_start: NaiveDate) -> Self {
        Self {
            horizon_start,
            horizon_days: 14,
            templates: crate::library::default_templates(),
            availability: AvailabilityDay::default_week(),
            overrides: Vec::new(),
            test_schedules: Vec::new(),
            readiness_overrides: Vec::new(),
            prior_days: Vec::new(),
            thresholds: ThresholdSnapshot::default(),
            tag_levels: TagLevels::default(),
            min_sessions_per_week: 4,
            max_sessions_per_week: 6,
            max_ramp_pct: 1.15,
            prior_4wk_avg_load: 400.0,
            fixed_days: Vec::new(),
            long_day_bonus: 5.0,
            objective: PlanObjective::RulesOnly {
                target_weekly_load: 360.0,
            },
            solver_mode: SolverMode::Milp,
        }
    }

    pub fn date_of(&self, day_idx: usize) -> NaiveDate {
        self.horizon_start + chrono::Duration::days(day_idx as i64)
    }

    pub fn availability_for(&self, date: NaiveDate) -> AvailabilityDay {
        let wd = date.weekday();
        let mut base = self
            .availability
            .iter()
            .find(|a| a.weekday == wd)
            .cloned()
            .unwrap_or(AvailabilityDay {
                weekday: wd,
                available: true,
                max_minutes: 90,
                pinned_sport: None,
                second_slot: false,
                preferred_long_day: false,
            });
        if let Some(ov) = self.overrides.iter().find(|o| o.date == date) {
            base.available = ov.available;
            base.max_minutes = ov.max_minutes;
        }
        base
    }
}

/// One planned day in the output schedule.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PlannedDay {
    pub date: NaiveDate,
    pub template_id: String,
    pub template_name: String,
    pub sport: Option<Sport>,
    pub secondary_template_id: Option<String>,
    pub secondary_template_name: Option<String>,
    pub pinned: bool,
    pub is_test: bool,
    pub is_key: bool,
    pub predicted_load: TemplateLoad,
    pub total_vector: LoadVector,
    pub committed: bool,
    pub explanation: DayExplanation,
}

/// Complete output of a planning solve.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PlanResult {
    pub horizon_start: NaiveDate,
    pub objective_value: f64,
    pub solver_used: SolverMode,
    pub days: Vec<PlannedDay>,
    pub notes: Vec<String>,
}

/// Entry point that solves according to `problem.solver_mode` and falls back to
/// beam search if requested.
pub fn solve_plan(problem: &PlanProblem) -> crate::Result<PlanResult> {
    match problem.solver_mode {
        SolverMode::Milp => solve_milp(problem),
        SolverMode::BeamSearch => solve_beam(problem, 64),
    }
}
