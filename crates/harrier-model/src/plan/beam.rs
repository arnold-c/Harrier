//! Pure-Rust deterministic beam search fallback over days.
//!
//! Enforces the same hard constraints as the MILP solver and is used both as a
//! zero-dependency fallback and for property-testing against the MILP.

use harrier_core::Sport;

use crate::plan::problem::PreparedProblem;
use crate::plan::solve::{build_result, eval_plan_objective};
use crate::plan::{PlanObjective, PlanProblem, PlanResult, SolverMode};
use crate::{ModelError, Result};

#[derive(Clone)]
struct BeamState {
    chosen: Vec<(usize, usize)>,
    week_sessions: u32,
    week_load: f64,
    tests_done: Vec<bool>,
    score_est: f64,
}

/// Solves the planning problem with deterministic beam search of width `beam_width`.
pub fn solve_beam(problem: &PlanProblem, beam_width: usize) -> Result<PlanResult> {
    let prep = PreparedProblem::prepare(problem)?;
    let n_days = problem.horizon_days;
    let n_tpl = problem.templates.len();
    let n_tests = prep.due_tests.len();

    let mut beam = vec![BeamState {
        chosen: Vec::with_capacity(n_days),
        week_sessions: 0,
        week_load: 0.0,
        tests_done: vec![false; n_tests],
        score_est: 0.0,
    }];

    for d in 0..n_days {
        let week_idx = d / 7;
        let is_week_start = d % 7 == 0;
        let week_end = prep.weeks[week_idx].last().copied().unwrap_or(d);
        let remaining_in_week = (week_end - d) as u32;
        let is_fixed = prep.fixed_template_idx[d].is_some();

        let mut next_beam: Vec<BeamState> = Vec::new();

        for state in &beam {
            let cur_wk_sessions = if is_week_start {
                0
            } else {
                state.week_sessions
            };
            let cur_wk_load = if is_week_start { 0.0 } else { state.week_load };

            // Recent history for local constraints.
            let prev1_high_legs = if d == 0 {
                prep.prior_high_legs[1]
            } else {
                problem.templates[state.chosen[d - 1].0].tags.legs.is_high()
            };
            let prev2_high_legs = if d == 0 {
                prep.prior_high_legs[0]
            } else if d == 1 {
                prep.prior_high_legs[1]
            } else {
                problem.templates[state.chosen[d - 2].0].tags.legs.is_high()
            };
            let prev1_high_upper = if d == 0 {
                prep.prior_high_upper[1]
            } else {
                problem.templates[state.chosen[d - 1].0]
                    .tags
                    .upper_body
                    .is_high()
            };
            let prev2_high_upper = if d == 0 {
                prep.prior_high_upper[0]
            } else if d == 1 {
                prep.prior_high_upper[1]
            } else {
                problem.templates[state.chosen[d - 2].0]
                    .tags
                    .upper_body
                    .is_high()
            };
            let prev1_hard = if d == 0 {
                prep.prior_hard[1]
            } else {
                problem.templates[state.chosen[d - 1].0].is_hard_or_test()
            };
            let prev2_hard = if d == 0 {
                prep.prior_hard[0]
            } else if d == 1 {
                prep.prior_hard[1]
            } else {
                problem.templates[state.chosen[d - 2].0].is_hard_or_test()
            };

            for s0 in 0..n_tpl {
                if !prep.allowed[d][s0] {
                    continue;
                }
                let t0 = &problem.templates[s0];

                if !is_fixed {
                    // Freshness before bike/run key or test.
                    if matches!(t0.sport, Some(Sport::Bike | Sport::Run))
                        && t0.is_hard_or_test()
                        && (prev1_high_legs || prev2_high_legs)
                    {
                        continue;
                    }
                    // Freshness before upper-body test.
                    if t0.is_test()
                        && t0.tags.upper_body.is_high()
                        && (prev1_high_upper || prev2_high_upper)
                    {
                        continue;
                    }
                    // Muscle recovery (<48h).
                    if t0.tags.legs.is_high() && prev1_high_legs {
                        continue;
                    }
                    if t0.tags.upper_body.is_high() && prev1_high_upper {
                        continue;
                    }
                    // At most 2 hard/test days in a row.
                    if t0.is_hard_or_test() && prev1_hard && prev2_hard {
                        continue;
                    }
                }

                // Check test constraints: cannot repeat a test already scheduled, and must
                // schedule if this is the last day of its window.
                let mut next_tests = state.tests_done.clone();
                let mut test_ok = true;
                for (ti, due) in prep.due_tests.iter().enumerate() {
                    let is_this_test = due.candidate_templates.contains(&s0);
                    if is_this_test {
                        if next_tests[ti] || !due.window_days.contains(&d) {
                            test_ok = false;
                            break;
                        }
                        next_tests[ti] = true;
                    }
                    let last_win_day = due.window_days.iter().copied().max().unwrap_or(0);
                    if d >= last_win_day && !next_tests[ti] {
                        test_ok = false;
                        break;
                    }
                }
                if !test_ok {
                    continue;
                }

                // Weekly volume and ramp checks.
                let new_sessions = cur_wk_sessions + u32::from(s0 != prep.rest_idx);
                if new_sessions > prep.week_max_sessions[week_idx] {
                    continue;
                }
                if new_sessions + remaining_in_week < prep.week_min_sessions[week_idx] {
                    continue;
                }

                let new_load = cur_wk_load + prep.template_loads[s0].vector.total_load();
                let any_fixed_in_week = prep.weeks[week_idx]
                    .iter()
                    .any(|&wd| prep.fixed_template_idx[wd].is_some());
                let mut effective_cap = prep.week_max_load[week_idx];
                if let PlanObjective::RulesOnly { target_weekly_load } = problem.objective {
                    if target_weekly_load > 0.0 {
                        let scaled_target =
                            target_weekly_load * (prep.weeks[week_idx].len() as f64 / 7.0);
                        effective_cap = Some(match effective_cap {
                            Some(c) => c.min(scaled_target),
                            None => scaled_target,
                        });
                    }
                }
                if let Some(cap) = effective_cap {
                    if !any_fixed_in_week && new_load > cap + 1e-4 {
                        continue;
                    }
                }

                let mut next_chosen = state.chosen.clone();
                next_chosen.push((s0, prep.rest_idx));

                // Heuristic running score for pruning.
                let mut step_score = match &problem.objective {
                    PlanObjective::RulesOnly { .. } => {
                        let mut s = prep.template_loads[s0].vector.total_load();
                        if prep.day_avail[d].pinned_sport.is_some() && s0 != prep.rest_idx {
                            s += 25.0;
                        }
                        if prep.day_avail[d].preferred_long_day && t0.length_min >= 90 {
                            s += problem.long_day_bonus;
                        }
                        if t0.is_key {
                            s += 6.0;
                        } else if !t0.is_rest() {
                            s += 3.0;
                        }
                        s
                    }
                    PlanObjective::ForecastLinear {
                        day_template_value, ..
                    } => day_template_value
                        .get(d)
                        .and_then(|r| r.get(s0))
                        .copied()
                        .unwrap_or(0.0),
                };
                step_score += 1e-6 * (n_tpl - s0) as f64;

                next_beam.push(BeamState {
                    chosen: next_chosen,
                    week_sessions: new_sessions,
                    week_load: new_load,
                    tests_done: next_tests,
                    score_est: state.score_est + step_score,
                });
            }
        }

        if next_beam.is_empty() {
            return Err(ModelError::Infeasible(format!(
                "beam search found no feasible continuation on day {d}"
            )));
        }

        // Deterministic descending sort by score_est, breaking ties lexicographically by chosen indices.
        next_beam.sort_by(|a, b| {
            b.score_est
                .partial_cmp(&a.score_est)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.chosen.cmp(&b.chosen))
        });
        next_beam.truncate(beam_width.max(1));
        beam = next_beam;
    }

    // Re-score all surviving complete plans with the exact objective and pick the best.
    let best = beam
        .into_iter()
        .filter(|st| st.tests_done.iter().all(|&done| done))
        .map(|st| {
            let obj = eval_plan_objective(problem, &prep, &st.chosen);
            (st.chosen, obj)
        })
        .max_by(|(ca, oa), (cb, ob)| {
            oa.partial_cmp(ob)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| cb.cmp(ca))
        })
        .ok_or_else(|| {
            ModelError::Infeasible("beam search produced no complete feasible plan".into())
        })?;

    Ok(build_result(
        problem,
        &prep,
        &best.0,
        best.1,
        SolverMode::BeamSearch,
    ))
}
