//! Deterministic MILP formulation and solver via `good_lp` (`microlp`).
//!
//! Supports both Phase 1 rules-only weekly load targets and Phase 5 linearised
//! capacity-forecast objectives, plus top-K candidate plan generation via
//! integer no-good cuts.

use chrono::Datelike;
use good_lp::{
    Expression, ProblemVariables, Solution, SolverModel, Variable, WithMipGap, constraint, microlp,
    variable, variables,
};
use harrier_core::Sport;

use crate::plan::explain::explain_plan;
use crate::plan::problem::PreparedProblem;
use crate::plan::{PlanObjective, PlanProblem, PlanResult, PlannedDay, SolverMode};
use crate::{ModelError, Result};

/// Solves the planning problem with `good_lp` (`microlp`).
pub fn solve_milp(problem: &PlanProblem) -> Result<PlanResult> {
    let mut plans = solve_top_k(problem, 1)?;
    plans
        .pop()
        .ok_or_else(|| ModelError::Infeasible("no feasible plan found".into()))
}

/// Generates up to `k` distinct top-scoring feasible plans using integer no-good cuts.
/// Used in Phase 5 so a nonlinear stacked ensemble can re-score the MILP's top candidates.
pub fn solve_top_k(problem: &PlanProblem, k: usize) -> Result<Vec<PlanResult>> {
    if k == 0 {
        return Ok(Vec::new());
    }
    let prep = PreparedProblem::prepare(problem)?;
    let mut excluded_plans: Vec<Vec<usize>> = Vec::new();
    let mut results = Vec::new();

    for _ in 0..k {
        match solve_once(problem, &prep, &excluded_plans) {
            Ok((chosen, obj)) => {
                let primary: Vec<usize> = chosen.iter().map(|&(s0, _)| s0).collect();
                excluded_plans.push(primary);
                results.push(build_result(problem, &prep, &chosen, obj, SolverMode::Milp));
            }
            Err(ModelError::Infeasible(_)) if !results.is_empty() => {
                break;
            }
            Err(e) => return Err(e),
        }
    }

    Ok(results)
}

/// Tiny deterministic symmetry-breaker favouring earlier days/templates on exact ties.
fn tie_break(d: usize, s: usize, n_days: usize, n_tpl: usize) -> f64 {
    1e-4 * ((n_days - d) as f64 / n_days as f64) + 1e-5 * ((n_tpl - s) as f64 / n_tpl as f64)
}

fn solve_once(
    problem: &PlanProblem,
    prep: &PreparedProblem,
    excluded_primary: &[Vec<usize>],
) -> Result<(Vec<(usize, usize)>, f64)> {
    let n_days = problem.horizon_days;
    let n_tpl = problem.templates.len();

    let mut vars: ProblemVariables = variables!();
    // Only allocate binary variables for actually allowed (day, template) pairs.
    let mut x: Vec<Vec<Option<Variable>>> = vec![vec![None; n_tpl]; n_days];
    let mut y: Vec<Vec<Option<Variable>>> = vec![vec![None; n_tpl]; n_days];

    for d in 0..n_days {
        let has_second = prep.day_avail[d].second_slot && prep.fixed_template_idx[d].is_none();
        for s in 0..n_tpl {
            if prep.allowed[d][s] {
                x[d][s] = Some(vars.add(variable().binary()));
            }
            if has_second && prep.allowed_second[d][s] {
                y[d][s] = Some(vars.add(variable().binary()));
            }
        }
    }

    // Build objective expression (maximise).
    let mut obj = Expression::from(0.0);

    match &problem.objective {
        PlanObjective::RulesOnly { .. } => {
            for d in 0..n_days {
                let avail = &prep.day_avail[d];
                for s in 0..n_tpl {
                    let tpl = &problem.templates[s];
                    let load = prep.template_loads[s].vector.total_load();
                    let mut score = load;
                    if avail.pinned_sport.is_some() && s != prep.rest_idx {
                        score += 25.0;
                    }
                    if avail.preferred_long_day && tpl.length_min >= 90 {
                        score += problem.long_day_bonus;
                    }
                    if tpl.is_key {
                        score += 6.0;
                    } else if !tpl.is_rest() {
                        score += 3.0;
                    }
                    if let Some(cap) = &tpl.test_of {
                        if let Some(due) = prep.due_tests.iter().find(|dt| &dt.capacity == cap) {
                            if due.preferred_weekday == Some(prep.dates[d].weekday()) {
                                score += 10.0;
                            }
                        }
                    }
                    score += tie_break(d, s, n_days, n_tpl);
                    if let Some(vx) = x[d][s] {
                        obj += score * vx;
                    }
                    if s != prep.rest_idx {
                        if let Some(vy) = y[d][s] {
                            obj += (score * 0.5) * vy;
                        }
                    }
                }
            }
        }
        PlanObjective::ForecastLinear {
            day_template_value, ..
        } => {
            for d in 0..n_days {
                let avail = &prep.day_avail[d];
                for s in 0..n_tpl {
                    let base_val = day_template_value
                        .get(d)
                        .and_then(|row| row.get(s))
                        .copied()
                        .unwrap_or(0.0);
                    let mut score = base_val;
                    if avail.pinned_sport.is_some() && s != prep.rest_idx {
                        score += 0.5;
                    }
                    if avail.preferred_long_day && problem.templates[s].length_min >= 90 {
                        score += problem.long_day_bonus * 0.1;
                    }
                    if let Some(cap) = &problem.templates[s].test_of {
                        if let Some(due) = prep.due_tests.iter().find(|dt| &dt.capacity == cap) {
                            if due.preferred_weekday == Some(prep.dates[d].weekday()) {
                                score += 0.5;
                            }
                        }
                    }
                    score += tie_break(d, s, n_days, n_tpl);
                    if let Some(vx) = x[d][s] {
                        obj += score * vx;
                    }
                    if s != prep.rest_idx {
                        if let Some(vy) = y[d][s] {
                            obj += (base_val * 0.8 + tie_break(d, s, n_days, n_tpl)) * vy;
                        }
                    }
                }
            }
        }
    }

    let mut model = vars
        .maximise(obj)
        .using(microlp)
        .with_mip_gap(0.01)
        .expect("valid mip_gap");

    // 1. Exactly one template per day in slot 0 (and slot 1 when second_slot enabled).
    for d in 0..n_days {
        let mut sum_x = Expression::from(0.0);
        for s in 0..n_tpl {
            if let Some(vx) = x[d][s] {
                sum_x += vx;
            }
        }
        model.add_constraint(constraint!(sum_x == 1.0));

        if prep.day_avail[d].second_slot && prep.fixed_template_idx[d].is_none() {
            let mut sum_y = Expression::from(0.0);
            let mut dur = Expression::from(0.0);
            for s in 0..n_tpl {
                let m = problem.templates[s].length_min as f64;
                if let Some(vx) = x[d][s] {
                    dur += m * vx;
                }
                if let Some(vy) = y[d][s] {
                    sum_y += vy;
                    dur += m * vy;
                }
                if s != prep.rest_idx {
                    if let (Some(vx), Some(vy)) = (x[d][s], y[d][s]) {
                        model.add_constraint(constraint!(vx + vy <= 1.0));
                    }
                }
            }
            model.add_constraint(constraint!(sum_y == 1.0));
            model.add_constraint(constraint!(dur <= prep.day_avail[d].max_minutes as f64));
            if let (Some(vx_r), Some(vy_r)) = (x[d][prep.rest_idx], y[d][prep.rest_idx]) {
                model.add_constraint(constraint!(vy_r >= vx_r));
            }
        }
    }

    // Helper closures summing active variables per day for a template predicate.
    let day_sum = |d: usize, pred: &dyn Fn(usize) -> bool| -> Expression {
        let mut e = Expression::from(0.0);
        for s in 0..n_tpl {
            if pred(s) {
                if let Some(vx) = x[d][s] {
                    e += vx;
                }
                if let Some(vy) = y[d][s] {
                    e += vy;
                }
            }
        }
        e
    };

    let is_high_leg = |s: usize| problem.templates[s].tags.legs.is_high();
    let is_high_upper = |s: usize| problem.templates[s].tags.upper_body.is_high();
    let is_hard = |s: usize| problem.templates[s].is_hard_or_test();
    let is_aerobic_kt = |s: usize| {
        let t = &problem.templates[s];
        matches!(t.sport, Some(Sport::Bike | Sport::Run)) && t.is_hard_or_test()
    };
    let is_upper_test = |s: usize| {
        let t = &problem.templates[s];
        t.is_test() && t.tags.upper_body.is_high()
    };

    // 2. Weekly session volume, ramp cap, and Phase 1 load-target deviation.
    for (w_idx, wk) in prep.weeks.iter().enumerate() {
        let mut non_rest = Expression::from(0.0);
        let mut wk_load = Expression::from(0.0);
        for &d in wk {
            for s in 0..n_tpl {
                let l = prep.template_loads[s].vector.total_load();
                if let Some(vx) = x[d][s] {
                    if s != prep.rest_idx {
                        non_rest += vx;
                    }
                    if l > 0.0 {
                        wk_load += l * vx;
                    }
                }
                if let Some(vy) = y[d][s] {
                    if s != prep.rest_idx {
                        non_rest += vy;
                    }
                    if l > 0.0 {
                        wk_load += l * vy;
                    }
                }
            }
        }
        model.add_constraint(constraint!(
            non_rest.clone() >= prep.week_min_sessions[w_idx] as f64
        ));
        model.add_constraint(constraint!(
            non_rest <= prep.week_max_sessions[w_idx] as f64
        ));

        let any_fixed = wk.iter().any(|&d| prep.fixed_template_idx[d].is_some());
        let mut effective_cap = prep.week_max_load[w_idx];
        if let PlanObjective::RulesOnly { target_weekly_load } = problem.objective {
            if target_weekly_load > 0.0 {
                let scaled_target = target_weekly_load * (wk.len() as f64 / 7.0);
                effective_cap = Some(match effective_cap {
                    Some(c) => c.min(scaled_target),
                    None => scaled_target,
                });
            }
        }
        if let Some(cap) = effective_cap {
            if !any_fixed {
                model.add_constraint(constraint!(wk_load <= cap));
            }
        }
    }

    // 3. Due tests: exactly one test inside the window for each due capacity.
    for due in &prep.due_tests {
        let mut test_sum = Expression::from(0.0);
        for &d in &due.window_days {
            for &s in &due.candidate_templates {
                if let Some(vx) = x[d][s] {
                    test_sum += vx;
                }
            }
        }
        model.add_constraint(constraint!(test_sum == 1.0));
    }

    // 4. Freshness, muscle recovery, and hard-days-in-a-row constraints.
    for d in 0..n_days {
        if prep.fixed_template_idx[d].is_some() {
            continue;
        }
        if prep.day_avail[d].second_slot {
            model.add_constraint(constraint!(day_sum(d, &is_high_leg) <= 1.0));
            model.add_constraint(constraint!(day_sum(d, &is_high_upper) <= 1.0));
            model.add_constraint(constraint!(day_sum(d, &is_hard) <= 1.0));
        }

        // Freshness before bike/run key or test: no high leg load on d-1 or d-2.
        let aero_kt = day_sum(d, &is_aerobic_kt);
        if d == 0 {
            if prep.prior_high_legs[0] || prep.prior_high_legs[1] {
                model.add_constraint(constraint!(aero_kt == 0.0));
            }
        } else if d == 1 {
            if prep.prior_high_legs[1] {
                model.add_constraint(constraint!(aero_kt.clone() == 0.0));
            }
            model.add_constraint(constraint!(aero_kt + day_sum(0, &is_high_leg) <= 1.0));
        } else {
            model.add_constraint(constraint!(
                aero_kt.clone() + day_sum(d - 1, &is_high_leg) <= 1.0
            ));
            model.add_constraint(constraint!(
                aero_kt + day_sum(d - 2, &is_high_leg) <= 1.0
            ));
        }

        // Freshness before upper-body test: no high upper-body load on d-1 or d-2.
        let up_t = day_sum(d, &is_upper_test);
        if d == 0 {
            if prep.prior_high_upper[0] || prep.prior_high_upper[1] {
                model.add_constraint(constraint!(up_t == 0.0));
            }
        } else if d == 1 {
            if prep.prior_high_upper[1] {
                model.add_constraint(constraint!(up_t.clone() == 0.0));
            }
            model.add_constraint(constraint!(up_t + day_sum(0, &is_high_upper) <= 1.0));
        } else {
            model.add_constraint(constraint!(
                up_t.clone() + day_sum(d - 1, &is_high_upper) <= 1.0
            ));
            model.add_constraint(constraint!(
                up_t + day_sum(d - 2, &is_high_upper) <= 1.0
            ));
        }

        // Muscle recovery: no two high leg-load or high upper-body sessions on consecutive days (<48h).
        if d == 0 {
            if prep.prior_high_legs[1] {
                model.add_constraint(constraint!(day_sum(0, &is_high_leg) == 0.0));
            }
            if prep.prior_high_upper[1] {
                model.add_constraint(constraint!(day_sum(0, &is_high_upper) == 0.0));
            }
        } else {
            model.add_constraint(constraint!(
                day_sum(d, &is_high_leg) + day_sum(d - 1, &is_high_leg) <= 1.0
            ));
            model.add_constraint(constraint!(
                day_sum(d, &is_high_upper) + day_sum(d - 1, &is_high_upper) <= 1.0
            ));
        }

        // Hard days: at most 2 key/test sessions in a row.
        if d == 0 {
            if prep.prior_hard[0] && prep.prior_hard[1] {
                model.add_constraint(constraint!(day_sum(0, &is_hard) == 0.0));
            }
        } else if d == 1 {
            if prep.prior_hard[1] {
                model.add_constraint(constraint!(
                    day_sum(0, &is_hard) + day_sum(1, &is_hard) <= 1.0
                ));
            }
        } else {
            model.add_constraint(constraint!(
                day_sum(d, &is_hard) + day_sum(d - 1, &is_hard) + day_sum(d - 2, &is_hard) <= 2.0
            ));
        }
    }

    // 5. No-good cuts for previously found candidate plans (top-K).
    for prev in excluded_primary {
        let mut same_count = Expression::from(0.0);
        for (d, &s) in prev.iter().enumerate() {
            if let Some(vx) = x[d][s] {
                same_count += vx;
            }
        }
        model.add_constraint(constraint!(same_count <= (n_days as f64) - 1.0));
    }

    let solution = model
        .solve()
        .map_err(|e| ModelError::Infeasible(format!("MILP solve failed: {e:?}")))?;

    let mut chosen = Vec::with_capacity(n_days);
    for d in 0..n_days {
        let s0 = (0..n_tpl)
            .filter_map(|s| x[d][s].map(|v| (s, solution.value(v))))
            .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(s, _)| s)
            .unwrap_or(prep.rest_idx);
        let s1 = (0..n_tpl)
            .filter_map(|s| y[d][s].map(|v| (s, solution.value(v))))
            .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(s, _)| s)
            .unwrap_or(prep.rest_idx);
        chosen.push((s0, s1));
    }

    let obj_val = eval_plan_objective(problem, prep, &chosen);
    Ok((chosen, obj_val))
}

pub(crate) fn eval_plan_objective(
    problem: &PlanProblem,
    prep: &PreparedProblem,
    chosen: &[(usize, usize)],
) -> f64 {
    let n_days = problem.horizon_days;
    let n_tpl = problem.templates.len();
    let mut score = 0.0;

    match &problem.objective {
        PlanObjective::RulesOnly { .. } => {
            for (d, &(s0, s1)) in chosen.iter().enumerate() {
                let avail = &prep.day_avail[d];
                for (slot, s) in [s0, s1].into_iter().enumerate() {
                    if slot == 1 && s == prep.rest_idx {
                        continue;
                    }
                    let tpl = &problem.templates[s];
                    let mut ds = prep.template_loads[s].vector.total_load();
                    if avail.pinned_sport.is_some() && s != prep.rest_idx {
                        ds += 25.0;
                    }
                    if avail.preferred_long_day && tpl.length_min >= 90 {
                        ds += problem.long_day_bonus;
                    }
                    if tpl.is_key {
                        ds += 6.0;
                    } else if !tpl.is_rest() {
                        ds += 3.0;
                    }
                    if let Some(cap) = &tpl.test_of {
                        if let Some(due) = prep.due_tests.iter().find(|dt| &dt.capacity == cap) {
                            if due.preferred_weekday == Some(prep.dates[d].weekday()) {
                                ds += 10.0;
                            }
                        }
                    }
                    ds += tie_break(d, s, n_days, n_tpl);
                    score += if slot == 0 { ds } else { ds * 0.5 };
                }
            }
        }
        PlanObjective::ForecastLinear {
            day_template_value, ..
        } => {
            for (d, &(s0, s1)) in chosen.iter().enumerate() {
                let avail = &prep.day_avail[d];
                let v0 = day_template_value
                    .get(d)
                    .and_then(|r| r.get(s0))
                    .copied()
                    .unwrap_or(0.0);
                score += v0 + tie_break(d, s0, n_days, n_tpl);
                if avail.pinned_sport.is_some() && s0 != prep.rest_idx {
                    score += 0.5;
                }
                if avail.preferred_long_day && problem.templates[s0].length_min >= 90 {
                    score += problem.long_day_bonus * 0.1;
                }
                if s1 != prep.rest_idx {
                    let v1 = day_template_value
                        .get(d)
                        .and_then(|r| r.get(s1))
                        .copied()
                        .unwrap_or(0.0);
                    score += v1 * 0.8 + tie_break(d, s1, n_days, n_tpl);
                }
            }
        }
    }

    score
}

pub(crate) fn build_result(
    problem: &PlanProblem,
    prep: &PreparedProblem,
    chosen: &[(usize, usize)],
    objective_value: f64,
    solver_used: SolverMode,
) -> PlanResult {
    let explanations = explain_plan(&problem.templates, prep, chosen);
    let mut days = Vec::with_capacity(chosen.len());

    for (d, &(s0, s1)) in chosen.iter().enumerate() {
        let t0 = &problem.templates[s0];
        let t1 = &problem.templates[s1];
        let load0 = prep.template_loads[s0].clone();
        let total_vector = if s1 != prep.rest_idx {
            load0.vector.add(prep.template_loads[s1].vector)
        } else {
            load0.vector
        };

        days.push(PlannedDay {
            date: prep.dates[d],
            template_id: t0.id.clone(),
            template_name: t0.name.clone(),
            sport: t0.sport,
            secondary_template_id: (s1 != prep.rest_idx).then(|| t1.id.clone()),
            secondary_template_name: (s1 != prep.rest_idx).then(|| t1.name.clone()),
            pinned: prep.day_avail[d].pinned_sport.is_some()
                || prep.fixed_template_idx[d].is_some(),
            is_test: t0.is_test(),
            is_key: t0.is_key || (s1 != prep.rest_idx && t1.is_key),
            predicted_load: load0,
            total_vector,
            committed: d == 0,
            explanation: explanations[d].clone(),
        });
    }

    PlanResult {
        horizon_start: problem.horizon_start,
        objective_value,
        solver_used,
        days,
        notes: Vec::new(),
    }
}
