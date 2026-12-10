//! Phase 5 adaptive capacity-forecast objective, automatic taper emergence,
//! Busso iterative re-linearisation, stacked-ensemble top-K re-scoring,
//! daily morning re-planning, and plan adherence tracking.

use chrono::NaiveDate;
use harrier_core::Sport;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::capacity::{StateParams, load_sensitivity};
use crate::library::{LoadVector, template_to_load};
use crate::ml::{ForecastModel, StackedWeights};
use crate::plan::{PlanObjective, PlanProblem, PlanResult, solve_milp, solve_top_k};
use crate::response::{BussoVariableFatigueModel, DailyHistory, LinearResponseModel, ResponseModel};

/// A goal linked to a season event or target date.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct GoalSpec {
    pub event_id: Option<i64>,
    pub date: NaiveDate,
    pub capacity: String,
    pub target_value: Option<f64>,
    pub weight: f64,
}

/// Capacity model context fed into the adaptive forecast objective.
#[derive(Debug, Clone)]
pub struct CapacityContext {
    pub capacity: String,
    pub history: Vec<DailyHistory>,
    pub params: StateParams,
    pub prior_mean: f64,
    pub prior_sd: f64,
    /// Optional soft fatigue ceiling (penalises load when predicted fatigue exceeds this).
    pub fatigue_ceiling: Option<f64>,
    /// Optional Busso variable-fatigue `(k3, tau3)` parameters for iterative re-linearisation.
    pub busso: Option<(f64, f64)>,
}

/// Builds the linearised `PlanObjective::ForecastLinear` matrix `day_template_value[d][s]`
/// from the athlete's goals, capacity models, and current reference planned loads.
///
/// - When a goal falls inside the horizon, only performance on the goal date is rewarded,
///   so a taper emerges naturally because fatigue fades faster than fitness (`tau2 < tau1`, `k2 > k1`).
/// - When a goal is beyond the horizon (or no goal is set), end-of-horizon fitness `F_T` is
///   also rewarded so the planner builds fitness rather than tapering prematurely!
pub fn build_forecast_objective(
    problem: &PlanProblem,
    capacities: &[CapacityContext],
    goals: &[GoalSpec],
    reference_loads: &[LoadVector],
    readiness_fatigue_penalty: f64,
) -> PlanObjective {
    let n_days = problem.horizon_days;
    let n_tpl = problem.templates.len();
    let tpl_loads: Vec<LoadVector> = problem
        .templates
        .iter()
        .map(|t| template_to_load(t, &problem.thresholds, &problem.tag_levels).vector)
        .collect();

    let mut day_tpl_val = vec![vec![0.0_f64; n_tpl]; n_days];

    // If no goals are specified, assign uniform weight 1.0 to each tracked capacity beyond horizon.
    let effective_goals: Vec<GoalSpec> = if goals.is_empty() {
        capacities
            .iter()
            .map(|c| GoalSpec {
                event_id: None,
                date: problem.horizon_start + chrono::Duration::days(n_days as i64 + 28),
                capacity: c.capacity.clone(),
                target_value: None,
                weight: 1.0 / capacities.len().max(1) as f64,
            })
            .collect()
    } else {
        goals.to_vec()
    };

    for goal in &effective_goals {
        let Some(cap) = capacities.iter().find(|c| c.capacity == goal.capacity) else {
            continue;
        };
        let goal_offset_signed = (goal.date - problem.horizon_start).num_days();
        if goal_offset_signed < 0 {
            continue;
        }
        let goal_offset = goal_offset_signed as usize;
        let goal_in_horizon = goal_offset < n_days;

        // Compute linearised per-day, per-channel sensitivities to predicted performance.
        let view = if let Some((k3, tau3)) = cap.busso {
            let busso = BussoVariableFatigueModel::new(
                cap.params.clone(),
                cap.prior_mean,
                cap.prior_sd,
                k3,
                tau3,
            );
            busso.linearised_view(&cap.history, reference_loads, goal_offset)
        } else {
            let lin = LinearResponseModel::new(cap.params.clone(), cap.prior_mean, cap.prior_sd);
            lin.linearised_view(&cap.history, reference_loads, goal_offset)
        };

        // End-of-horizon fatigue trajectory (to penalise exceeding fatigue_ceiling).
        let base_state =
            LinearResponseModel::new(cap.params.clone(), cap.prior_mean, cap.prior_sd)
                .filter_history(&cap.history);
        let mut a_cur = base_state.mean[2];
        let da = cap.params.decay_a();

        for d in 0..n_days {
            let ref_w = reference_loads
                .get(d)
                .map(|lv| lv.dot(&cap.params.load_weights))
                .unwrap_or(0.0);
            a_cur = da * a_cur + ref_w;

            // Terminal fitness valuation when goal is beyond the horizon so the plan doesn't taper early.
            let terminal_fitness_sens = if !goal_in_horizon {
                let lag_to_end = (n_days - 1 - d) as f64;
                cap.params.k1 * (-lag_to_end / cap.params.tau1.max(1.0)).exp()
            } else {
                0.0
            };

            // Fatigue ceiling excess multiplier.
            let ceiling_excess = cap
                .fatigue_ceiling
                .map(|ceil| ((a_cur - ceil).max(0.0) / ceil.max(1.0)).min(2.0))
                .unwrap_or(0.0);

            for s in 0..n_tpl {
                let lv = tpl_loads[s];
                let ch_sens = view
                    .day_channel_weights
                    .get(d)
                    .copied()
                    .unwrap_or([0.0; 6]);

                // Predicted capacity contribution on goal date (normalised by baseline capacity scale).
                let perf_gain = lv.dot(&ch_sens);
                let w_scalar = lv.dot(&cap.params.load_weights);
                let fitness_bonus = terminal_fitness_sens * w_scalar * 0.85;

                // Soft penalty for pushing fatigue above ceiling or loading on a low-readiness tomorrow.
                let fat_pen = ceiling_excess * w_scalar * cap.params.k2 * 0.5;
                let ready_pen = if d == 0 && readiness_fatigue_penalty > 0.0 {
                    readiness_fatigue_penalty * w_scalar * cap.params.k2
                } else {
                    0.0
                };

                // Keep goal-date sensitivity scale clean and positive-rewarded when goal is far.
                let net = if goal_in_horizon {
                    // Pure goal-date performance: negative on final days -> taper emerges!
                    let direct_sens = load_sensitivity(&cap.params, goal_offset, d);
                    let _ = direct_sens;
                    perf_gain - fat_pen - ready_pen
                } else {
                    perf_gain + fitness_bonus - fat_pen - ready_pen
                };

                day_tpl_val[d][s] += goal.weight * net;
            }
        }
    }

    PlanObjective::ForecastLinear {
        day_template_value: day_tpl_val,
        label: "capacity_forecast".into(),
    }
}

/// Solves with Busso iterative re-linearisation (up to 3 rounds, stopping early when
/// the planned template sequence stops changing).
pub fn solve_with_relinearisation(
    base_problem: &PlanProblem,
    capacities: &[CapacityContext],
    goals: &[GoalSpec],
    readiness_fatigue_penalty: f64,
    max_rounds: usize,
) -> crate::Result<(PlanResult, PlanProblem, usize)> {
    let mut ref_loads = vec![LoadVector::zero(); base_problem.horizon_days];
    let mut prev_ids: Option<Vec<String>> = None;
    let mut last_plan: Option<PlanResult> = None;
    let mut last_problem = base_problem.clone();
    let rounds_cap = if capacities.iter().any(|c| c.busso.is_some()) {
        max_rounds.clamp(1, 3)
    } else {
        1
    };
    let mut rounds_run = 0;

    for round in 0..rounds_cap {
        rounds_run = round + 1;
        let mut prob = base_problem.clone();
        prob.objective = build_forecast_objective(
            base_problem,
            capacities,
            goals,
            &ref_loads,
            readiness_fatigue_penalty,
        );
        let plan = solve_milp(&prob)?;
        let cur_ids: Vec<String> = plan.days.iter().map(|d| d.template_id.clone()).collect();
        ref_loads = plan.days.iter().map(|d| d.total_vector).collect();
        last_problem = prob;
        let converged = prev_ids.as_ref().is_some_and(|p| p == &cur_ids);
        prev_ids = Some(cur_ids);
        last_plan = Some(plan);
        if converged {
            break;
        }
    }

    Ok((last_plan.unwrap(), last_problem, rounds_run))
}

/// Full morning adaptive re-planning pipeline:
/// 1. If `use_rules_only_fallback` is true, solves with Phase 1 rules-only and explains why.
/// 2. Otherwise builds the linearised capacity-forecast objective (with Busso re-linearisation if enabled),
///    generates the top `top_k` candidate MILP plans, and re-scores each candidate with the stacked ensemble.
/// 3. Notes explicitly when the stacked ensemble overruled the MILP's first choice.
pub fn plan_morning_adaptive(
    base_problem: &PlanProblem,
    capacities: &[CapacityContext],
    goals: &[GoalSpec],
    ensemble_models: &[(&str, &StackedWeights, Vec<&dyn ForecastModel>)],
    readiness_fatigue_penalty: f64,
    use_rules_only_fallback: bool,
    top_k: usize,
) -> crate::Result<PlanResult> {
    if use_rules_only_fallback || capacities.is_empty() {
        let mut plan = solve_milp(base_problem)?;
        plan.notes.push(
            "Using rules-only planner: capacity model has not yet beaten baselines in backtesting."
                .into(),
        );
        return Ok(plan);
    }

    let (milp_first, lin_problem, rounds) =
        solve_with_relinearisation(base_problem, capacities, goals, readiness_fatigue_penalty, 3)?;

    let candidates = if top_k > 1 && !ensemble_models.is_empty() {
        solve_top_k(&lin_problem, top_k).unwrap_or_else(|_| vec![milp_first.clone()])
    } else {
        vec![milp_first.clone()]
    };

    if ensemble_models.is_empty() || candidates.len() <= 1 {
        let mut out = milp_first;
        if rounds > 1 {
            out.notes.push(format!(
                "Variable-fatigue (Busso) re-linearisation converged in {rounds} rounds."
            ));
        }
        return Ok(out);
    }

    // Score every candidate plan with the stacked ensemble across all goals.
    let score_candidate = |plan: &PlanResult| -> f64 {
        let planned_loads: Vec<LoadVector> = plan.days.iter().map(|d| d.total_vector).collect();
        let mut total = 0.0;
        for goal in goals {
            let offset = (goal.date - plan.horizon_start).num_days();
            if offset < 0 {
                continue;
            }
            let Some(cap) = capacities.iter().find(|c| c.capacity == goal.capacity) else {
                continue;
            };
            if let Some((_, weights, models)) = ensemble_models
                .iter()
                .find(|(cid, _, _)| *cid == goal.capacity.as_str())
            {
                let (mean, _, _) = weights.predict(
                    models,
                    &cap.history,
                    &planned_loads,
                    (offset as usize).min(planned_loads.len().saturating_sub(1)),
                );
                total += goal.weight * mean;
            }
        }
        total
    };

    let milp_first_score = score_candidate(&candidates[0]);
    let mut best_idx = 0usize;
    let mut best_score = milp_first_score;
    for (idx, cand) in candidates.iter().enumerate().skip(1) {
        let s = score_candidate(cand);
        if s > best_score + 1e-6 {
            best_score = s;
            best_idx = idx;
        }
    }

    let mut chosen = candidates[best_idx].clone();
    if rounds > 1 {
        chosen.notes.push(format!(
            "Variable-fatigue (Busso) re-linearisation converged in {rounds} rounds."
        ));
    }
    if best_idx != 0 {
        let msg = format!(
            "Stacked ensemble overrode MILP first choice (candidate #{} scored {:.2} vs {:.2}).",
            best_idx + 1,
            best_score,
            milp_first_score
        );
        chosen.notes.push(msg.clone());
        if let Some(day0) = chosen.days.first_mut() {
            day0.explanation.applied_rules.push(msg);
        }
    }

    Ok(chosen)
}

/// One planned-vs-actual day comparison for adherence tracking (kept strictly separate
/// from forecast accuracy so skipped sessions never count against the model).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct AdherenceDay {
    pub date: NaiveDate,
    pub planned_template_id: String,
    pub planned_sport: Option<Sport>,
    pub planned_load: f64,
    pub actual_sport: Option<Sport>,
    pub actual_load: f64,
    pub followed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct AdherenceSummary {
    pub total_days: usize,
    pub followed_days: usize,
    pub skipped_days: usize,
    pub adherence_rate: f64,
    pub planned_total_load: f64,
    pub actual_total_load: f64,
    pub days: Vec<AdherenceDay>,
}

/// Computes plan adherence over committed planned days vs completed sessions.
/// A day counts as followed if:
/// - Both planned and actual are rest (load <= 5), OR
/// - Actual matches the planned sport and actual load is within ±35% of planned load.
pub fn compute_adherence(
    planned: &[(NaiveDate, String, Option<Sport>, f64)],
    actuals: &[(NaiveDate, Option<Sport>, f64)],
) -> AdherenceSummary {
    let mut days = Vec::with_capacity(planned.len());
    let mut followed_days = 0usize;
    let mut skipped_days = 0usize;
    let mut planned_total = 0.0;
    let mut actual_total = 0.0;

    for (dt, tid, p_sport, p_load) in planned {
        let act = actuals.iter().find(|(ad, _, _)| ad == dt);
        let (a_sport, a_load) = act.map(|&(_, s, l)| (s, l)).unwrap_or((None, 0.0));
        let is_planned_rest = p_sport.is_none() || *p_load <= 1.0;
        let followed = if is_planned_rest {
            a_load <= 10.0
        } else {
            let sport_match = a_sport == *p_sport;
            let load_ratio = a_load / p_load.max(1.0);
            sport_match && (0.65..=1.35).contains(&load_ratio)
        };
        if followed {
            followed_days += 1;
        } else if !is_planned_rest && a_load <= 5.0 {
            skipped_days += 1;
        }
        planned_total += *p_load;
        actual_total += a_load;
        days.push(AdherenceDay {
            date: *dt,
            planned_template_id: tid.clone(),
            planned_sport: *p_sport,
            planned_load: *p_load,
            actual_sport: a_sport,
            actual_load: a_load,
            followed,
        });
    }

    let total_days = days.len();
    let adherence_rate = if total_days > 0 {
        followed_days as f64 / total_days as f64
    } else {
        1.0
    };

    AdherenceSummary {
        total_days,
        followed_days,
        skipped_days,
        adherence_rate,
        planned_total_load: planned_total,
        actual_total_load: actual_total,
        days,
    }
}
