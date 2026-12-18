//! Problem preprocessing, feasibility masks, test windows, and independent
//! constraint verification.

use chrono::{Duration, NaiveDate, Weekday};
use std::collections::HashMap;

use crate::library::{SessionTemplate, TemplateLoad, template_to_load};
use crate::plan::{
    AvailabilityDay, DayReadinessOverride, PlanProblem, PlanResult, TestScheduleRule,
};
use crate::{ModelError, Result};

/// A due test window projected onto the planning horizon `[0, horizon_days)`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueTest {
    pub capacity: String,
    pub window_days: Vec<usize>,
    pub candidate_templates: Vec<usize>,
    pub preferred_weekday: Option<Weekday>,
    pub triggered_by_sd: bool,
}

/// Preprocessed representation shared by the MILP solver, beam search, and explainer.
#[derive(Debug, Clone)]
pub struct PreparedProblem {
    pub rest_idx: usize,
    pub dates: Vec<NaiveDate>,
    pub day_avail: Vec<AvailabilityDay>,
    pub day_readiness: Vec<DayReadinessOverride>,
    pub fixed_template_idx: Vec<Option<usize>>,
    /// `allowed[d][s]` is true if template `s` is permitted in slot 0 on day `d`.
    pub allowed: Vec<Vec<bool>>,
    /// `allowed_second[d][s]` is true if template `s` is permitted in slot 1 on day `d`.
    pub allowed_second: Vec<Vec<bool>>,
    /// Precomputed load for each template.
    pub template_loads: Vec<TemplateLoad>,
    /// Due tests that must be scheduled inside the horizon.
    pub due_tests: Vec<DueTest>,
    /// Weeks as ranges of day indices (chunks of 7).
    pub weeks: Vec<Vec<usize>>,
    /// Weekly session min/max adjusted for available days and fixed days.
    pub week_min_sessions: Vec<u32>,
    pub week_max_sessions: Vec<u32>,
    /// Weekly load cap (from ramp rate), or `None` if unconstrained.
    pub week_max_load: Vec<Option<f64>>,
    /// Boundary flags from `prior_days`: `[day -2, day -1]`.
    pub prior_high_legs: [bool; 2],
    pub prior_high_upper: [bool; 2],
    pub prior_hard: [bool; 2],
}

impl PreparedProblem {
    pub fn prepare(problem: &PlanProblem) -> Result<Self> {
        if problem.horizon_days == 0 {
            return Err(ModelError::InvalidConfig("horizon_days must be > 0".into()));
        }
        let rest_idx = problem
            .templates
            .iter()
            .position(|t| t.is_rest())
            .ok_or_else(|| {
                ModelError::InvalidConfig("session library must include a Rest template".into())
            })?;

        let n_days = problem.horizon_days;
        let n_tpl = problem.templates.len();

        let dates: Vec<NaiveDate> = (0..n_days)
            .map(|d| problem.horizon_start + Duration::days(d as i64))
            .collect();
        let day_avail: Vec<AvailabilityDay> = dates
            .iter()
            .map(|&dt| problem.availability_for(dt))
            .collect();

        let readiness_map: HashMap<NaiveDate, &DayReadinessOverride> = problem
            .readiness_overrides
            .iter()
            .map(|r| (r.date, r))
            .collect();
        let day_readiness: Vec<DayReadinessOverride> = dates
            .iter()
            .map(|&dt| {
                readiness_map
                    .get(&dt)
                    .map(|r| (*r).clone())
                    .unwrap_or_else(|| DayReadinessOverride {
                        date: dt,
                        ..Default::default()
                    })
            })
            .collect();

        let fixed_map: HashMap<NaiveDate, &str> = problem
            .fixed_days
            .iter()
            .map(|(dt, id)| (*dt, id.as_str()))
            .collect();
        let mut fixed_template_idx = vec![None; n_days];
        for (d, &dt) in dates.iter().enumerate() {
            if let Some(tid) = fixed_map.get(&dt) {
                let idx = problem
                    .templates
                    .iter()
                    .position(|t| t.id == *tid)
                    .ok_or_else(|| {
                        ModelError::InvalidConfig(format!("fixed template '{tid}' not found"))
                    })?;
                fixed_template_idx[d] = Some(idx);
            }
        }

        let template_loads: Vec<TemplateLoad> = problem
            .templates
            .iter()
            .map(|t| template_to_load(t, &problem.thresholds, &problem.tag_levels))
            .collect();

        // Determine which tests are due and their allowed windows.
        let due_tests = compute_due_tests(problem, &dates, &day_avail, &day_readiness);
        let due_capacities: HashMap<&str, &DueTest> = due_tests
            .iter()
            .map(|dt| (dt.capacity.as_str(), dt))
            .collect();

        // Build per-day allowed template masks.
        let mut allowed = vec![vec![false; n_tpl]; n_days];
        let mut allowed_second = vec![vec![false; n_tpl]; n_days];

        for d in 0..n_days {
            if let Some(fix) = fixed_template_idx[d] {
                allowed[d][fix] = true;
                allowed_second[d][rest_idx] = true;
                continue;
            }

            let avail = &day_avail[d];
            let ready = &day_readiness[d];

            // Rest is always allowed unless we enforce a strict pin below?
            // Actually Rest is allowed whenever unavailable, forced rest, or flexible.
            allowed[d][rest_idx] = true;
            allowed_second[d][rest_idx] = true;

            if !avail.available || ready.force_rest {
                continue;
            }

            let mut any_non_rest = false;
            for (s, tpl) in problem.templates.iter().enumerate() {
                if s == rest_idx || !tpl.enabled {
                    continue;
                }
                if !template_allowed_on_day(tpl, d, avail, ready, &due_capacities) {
                    continue;
                }
                allowed[d][s] = true;
                any_non_rest = true;

                // Second slot: non-test templates only, fits inside max_minutes alongside slot 0
                // (enforced jointly in solver as length_0 + length_1 <= max_minutes).
                if avail.second_slot && !tpl.is_test() {
                    allowed_second[d][s] = true;
                }
            }

            // On a pinned day with at least one eligible non-rest template and no readiness force_rest,
            // we keep Rest allowed only if needed for volume/freshness; the solver can still choose
            // a pinned-sport template and we prefer pinned-sport non-rest templates via constraints/objective.
            let _ = any_non_rest;
        }

        // Partition horizon into weeks (chunks of 7 days).
        let mut weeks = Vec::new();
        let mut start = 0;
        while start < n_days {
            let end = (start + 7).min(n_days);
            weeks.push((start..end).collect::<Vec<_>>());
            start = end;
        }

        let mut week_min_sessions = Vec::with_capacity(weeks.len());
        let mut week_max_sessions = Vec::with_capacity(weeks.len());
        let mut week_max_load = Vec::with_capacity(weeks.len());

        for wk in &weeks {
            let frac = wk.len() as f64 / 7.0;
            let raw_min = (problem.min_sessions_per_week as f64 * frac).floor() as u32;
            let raw_max = (problem.max_sessions_per_week as f64 * frac).ceil() as u32;

            // Count how many days in this week can actually hold a non-rest session.
            let trainable_days = wk
                .iter()
                .filter(|&&d| (0..n_tpl).any(|s| s != rest_idx && allowed[d][s]))
                .count() as u32;
            let fixed_non_rest = wk
                .iter()
                .filter(|&&d| fixed_template_idx[d].is_some_and(|s| s != rest_idx))
                .count() as u32;

            let min_s = raw_min.min(trainable_days).max(fixed_non_rest);
            let max_s = raw_max.max(min_s).max(fixed_non_rest);
            week_min_sessions.push(min_s);
            week_max_sessions.push(max_s);

            if problem.prior_4wk_avg_load > 0.0 && problem.max_ramp_pct > 0.0 {
                // Scale ramp limit proportionally if partial week.
                let cap = problem.prior_4wk_avg_load * problem.max_ramp_pct * frac;
                week_max_load.push(Some(cap));
            } else {
                week_max_load.push(None);
            }
        }

        // Extract prior 2 days (horizon_start - 2 and horizon_start - 1) for boundary constraints.
        let mut prior_high_legs = [false; 2];
        let mut prior_high_upper = [false; 2];
        let mut prior_hard = [false; 2];
        let d_minus_2 = problem.horizon_start - Duration::days(2);
        let d_minus_1 = problem.horizon_start - Duration::days(1);
        for p in &problem.prior_days {
            if p.date == d_minus_2 {
                prior_high_legs[0] = p.legs_load.is_high();
                prior_high_upper[0] = p.upper_load.is_high();
                prior_hard[0] = p.is_hard_or_test;
            } else if p.date == d_minus_1 {
                prior_high_legs[1] = p.legs_load.is_high();
                prior_high_upper[1] = p.upper_load.is_high();
                prior_hard[1] = p.is_hard_or_test;
            }
        }

        Ok(Self {
            rest_idx,
            dates,
            day_avail,
            day_readiness,
            fixed_template_idx,
            allowed,
            allowed_second,
            template_loads,
            due_tests,
            weeks,
            week_min_sessions,
            week_max_sessions,
            week_max_load,
            prior_high_legs,
            prior_high_upper,
            prior_hard,
        })
    }
}

fn template_allowed_on_day(
    tpl: &SessionTemplate,
    day_idx: usize,
    avail: &AvailabilityDay,
    ready: &DayReadinessOverride,
    due_capacities: &HashMap<&str, &DueTest>,
) -> bool {
    // Fits time available.
    if tpl.length_min > avail.max_minutes {
        return false;
    }

    // Pinned sport restriction.
    if let Some(pinned) = avail.pinned_sport {
        if tpl.sport != Some(pinned) {
            return false;
        }
    }

    // Readiness overrides.
    if ready.force_rest {
        return false;
    }
    if ready.easy_aerobic_or_rest_only && !tpl.is_easy_aerobic_or_rest() {
        return false;
    }
    if ready.no_hard_sessions && tpl.is_hard_or_test() {
        return false;
    }
    if ready.block_tests && tpl.is_test() {
        return false;
    }
    if ready
        .blocked_body_areas
        .iter()
        .any(|area| tpl.loads_body_area(area))
    {
        return false;
    }

    // Test template is only allowed if its capacity's test is due and `day_idx` is inside its window.
    if let Some(cap) = &tpl.test_of {
        match due_capacities.get(cap.as_str()) {
            Some(due) if due.window_days.contains(&day_idx) => {}
            _ => return false,
        }
    }

    true
}

fn compute_due_tests(
    problem: &PlanProblem,
    dates: &[NaiveDate],
    day_avail: &[AvailabilityDay],
    day_readiness: &[DayReadinessOverride],
) -> Vec<DueTest> {
    let mut out = Vec::new();
    let Some(&h_start) = dates.first() else {
        return out;
    };
    let Some(&h_end) = dates.last() else {
        return out;
    };

    for rule in &problem.test_schedules {
        let candidate_templates: Vec<usize> = problem
            .templates
            .iter()
            .enumerate()
            .filter(|(_, t)| t.enabled && t.test_of.as_deref() == Some(rule.capacity.as_str()))
            .map(|(i, _)| i)
            .collect();
        if candidate_templates.is_empty() {
            continue;
        }

        let triggered_by_sd = rule
            .max_sd
            .zip(rule.current_sd)
            .is_some_and(|(max_sd, cur_sd)| cur_sd > max_sd);

        let window: Option<(NaiveDate, NaiveDate)> = if triggered_by_sd {
            Some((h_start, h_end))
        } else {
            test_window_for_rule(rule, h_start, h_end)
        };

        let Some((win_start, win_end)) = window else {
            continue;
        };

        // Find days in [win_start, win_end] that have at least one eligible test template.
        let mut window_days: Vec<usize> = dates
            .iter()
            .enumerate()
            .filter(|&(d, &dt)| {
                dt >= win_start
                    && dt <= win_end
                    && day_avail[d].available
                    && !day_readiness[d].force_rest
                    && !day_readiness[d].easy_aerobic_or_rest_only
                    && !day_readiness[d].no_hard_sessions
                    && !day_readiness[d].block_tests
                    && candidate_templates.iter().any(|&s| {
                        let tpl = &problem.templates[s];
                        tpl.length_min <= day_avail[d].max_minutes
                            && day_avail[d]
                                .pinned_sport
                                .is_none_or(|ps| tpl.sport == Some(ps))
                            && !day_readiness[d]
                                .blocked_body_areas
                                .iter()
                                .any(|a| tpl.loads_body_area(a))
                    })
            })
            .map(|(d, _)| d)
            .collect();

        // If readiness blocked day 0 (or tight window), expand within the horizon if overdue.
        if window_days.is_empty() && win_start <= h_end {
            window_days = dates
                .iter()
                .enumerate()
                .filter(|&(d, _)| {
                    day_avail[d].available
                        && !day_readiness[d].force_rest
                        && !day_readiness[d].easy_aerobic_or_rest_only
                        && !day_readiness[d].no_hard_sessions
                        && !day_readiness[d].block_tests
                        && candidate_templates.iter().any(|&s| {
                            let tpl = &problem.templates[s];
                            tpl.length_min <= day_avail[d].max_minutes
                                && day_avail[d]
                                    .pinned_sport
                                    .is_none_or(|ps| tpl.sport == Some(ps))
                                && !day_readiness[d]
                                    .blocked_body_areas
                                    .iter()
                                    .any(|a| tpl.loads_body_area(a))
                        })
                })
                .map(|(d, _)| d)
                .collect();
        }

        if !window_days.is_empty() {
            out.push(DueTest {
                capacity: rule.capacity.clone(),
                window_days,
                candidate_templates,
                preferred_weekday: rule.preferred_weekday,
                triggered_by_sd,
            });
        }
    }

    out
}

fn test_window_for_rule(
    rule: &TestScheduleRule,
    h_start: NaiveDate,
    h_end: NaiveDate,
) -> Option<(NaiveDate, NaiveDate)> {
    match rule.last_test_date {
        None => {
            // Never tested -> due inside the horizon.
            Some((h_start, h_end))
        }
        Some(last) => {
            let earliest = last + Duration::days(rule.spacing_days_min as i64);
            let latest =
                last + Duration::days(rule.spacing_days_max.max(rule.spacing_days_min) as i64);
            if earliest > h_end {
                // Not due yet.
                None
            } else if latest < h_start {
                // Overdue -> schedule anywhere in horizon.
                Some((h_start, h_end))
            } else {
                Some((earliest.max(h_start), latest.min(h_end)))
            }
        }
    }
}

/// Independently verifies that a `PlanResult` satisfies every hard constraint
/// of `PlanProblem`. Returns `Ok(())` or a list of violated constraints.
pub fn verify_plan(
    problem: &PlanProblem,
    result: &PlanResult,
) -> std::result::Result<(), Vec<String>> {
    let prep = match PreparedProblem::prepare(problem) {
        Ok(p) => p,
        Err(e) => return Err(vec![e.to_string()]),
    };

    let mut errors = Vec::new();
    if result.days.len() != problem.horizon_days {
        errors.push(format!(
            "expected {} days, got {}",
            problem.horizon_days,
            result.days.len()
        ));
        return Err(errors);
    }

    let tpl_index: HashMap<&str, usize> = problem
        .templates
        .iter()
        .enumerate()
        .map(|(i, t)| (t.id.as_str(), i))
        .collect();

    let mut chosen: Vec<(usize, usize)> = Vec::with_capacity(problem.horizon_days);
    for (d, day) in result.days.iter().enumerate() {
        let Some(&s0) = tpl_index.get(day.template_id.as_str()) else {
            errors.push(format!("day {d}: unknown template {}", day.template_id));
            return Err(errors);
        };
        let s1 = match &day.secondary_template_id {
            Some(id) => match tpl_index.get(id.as_str()) {
                Some(&idx) => idx,
                None => {
                    errors.push(format!("day {d}: unknown secondary template {id}"));
                    return Err(errors);
                }
            },
            None => prep.rest_idx,
        };
        chosen.push((s0, s1));

        if !prep.allowed[d][s0] {
            errors.push(format!(
                "day {d} ({}): template '{}' is not allowed",
                day.date, day.template_id
            ));
        }
        if !prep.allowed_second[d][s1] {
            errors.push(format!(
                "day {d} ({}): secondary template '{}' is not allowed",
                day.date, problem.templates[s1].id
            ));
        }
        let total_min = problem.templates[s0].length_min + problem.templates[s1].length_min;
        if prep.fixed_template_idx[d].is_none() && total_min > prep.day_avail[d].max_minutes {
            errors.push(format!(
                "day {d}: total minutes {total_min} > max_minutes {}",
                prep.day_avail[d].max_minutes
            ));
        }
    }

    // Helper closures for day properties (combining slot 0 and slot 1).
    let day_high_legs = |d: isize| -> bool {
        if d == -2 {
            return prep.prior_high_legs[0];
        }
        if d == -1 {
            return prep.prior_high_legs[1];
        }
        if d < 0 || d as usize >= chosen.len() {
            return false;
        }
        let (s0, s1) = chosen[d as usize];
        problem.templates[s0].tags.legs.is_high() || problem.templates[s1].tags.legs.is_high()
    };

    let day_high_upper = |d: isize| -> bool {
        if d == -2 {
            return prep.prior_high_upper[0];
        }
        if d == -1 {
            return prep.prior_high_upper[1];
        }
        if d < 0 || d as usize >= chosen.len() {
            return false;
        }
        let (s0, s1) = chosen[d as usize];
        problem.templates[s0].tags.upper_body.is_high()
            || problem.templates[s1].tags.upper_body.is_high()
    };

    let day_hard = |d: isize| -> bool {
        if d == -2 {
            return prep.prior_hard[0];
        }
        if d == -1 {
            return prep.prior_hard[1];
        }
        if d < 0 || d as usize >= chosen.len() {
            return false;
        }
        let (s0, s1) = chosen[d as usize];
        problem.templates[s0].is_hard_or_test() || problem.templates[s1].is_hard_or_test()
    };

    // Weekly volume & ramp constraints.
    for (w_idx, wk) in prep.weeks.iter().enumerate() {
        let mut sessions = 0u32;
        let mut load = 0.0f64;
        for &d in wk {
            let (s0, s1) = chosen[d];
            if s0 != prep.rest_idx {
                sessions += 1;
            }
            if s1 != prep.rest_idx {
                sessions += 1;
            }
            load += prep.template_loads[s0].vector.total_load()
                + prep.template_loads[s1].vector.total_load();
        }
        if sessions < prep.week_min_sessions[w_idx] {
            errors.push(format!(
                "week {w_idx}: {sessions} sessions < min {}",
                prep.week_min_sessions[w_idx]
            ));
        }
        if sessions > prep.week_max_sessions[w_idx] {
            errors.push(format!(
                "week {w_idx}: {sessions} sessions > max {}",
                prep.week_max_sessions[w_idx]
            ));
        }
        if let Some(cap) = prep.week_max_load[w_idx] {
            // Allow small floating point slack, and ignore if week is dominated by fixed days.
            let any_fixed = wk.iter().any(|&d| prep.fixed_template_idx[d].is_some());
            if !any_fixed && load > cap + 1e-4 {
                errors.push(format!("week {w_idx}: load {load:.1} > ramp cap {cap:.1}"));
            }
        }
    }

    // Due tests: exactly one inside its window (unless blocked by user-fixed days).
    for due in &prep.due_tests {
        let count: usize = due
            .window_days
            .iter()
            .filter(|&&d| due.candidate_templates.contains(&chosen[d].0))
            .count();
        if count != 1 {
            errors.push(format!(
                "test for '{}': expected 1 in window {:?}, got {count}",
                due.capacity, due.window_days
            ));
        }
    }

    // Freshness, muscle recovery, and hard-days-in-a-row (skip checks involving user-fixed days).
    for d in 0..problem.horizon_days {
        let (s0, s1) = chosen[d];
        let t0 = &problem.templates[s0];
        let t1 = &problem.templates[s1];
        let is_fixed_here = prep.fixed_template_idx[d].is_some();

        // Bike/run key or test freshness: no high leg load on d-1 or d-2.
        let is_aerobic_key_or_test = [t0, t1].iter().any(|t| {
            matches!(
                t.sport,
                Some(harrier_core::Sport::Bike | harrier_core::Sport::Run)
            ) && t.is_hard_or_test()
        });
        if is_aerobic_key_or_test && !is_fixed_here {
            if day_high_legs(d as isize - 1) || day_high_legs(d as isize - 2) {
                errors.push(format!(
                    "day {d}: freshness violated before bike/run key/test '{}'",
                    t0.name
                ));
            }
        }

        // Upper-body test freshness: no high upper load on d-1 or d-2.
        let is_upper_test = [t0, t1]
            .iter()
            .any(|t| t.is_test() && t.tags.upper_body.is_high());
        if is_upper_test && !is_fixed_here {
            if day_high_upper(d as isize - 1) || day_high_upper(d as isize - 2) {
                errors.push(format!(
                    "day {d}: upper-body freshness violated before '{}'",
                    t0.name
                ));
            }
        }

        // Muscle recovery: no two high-load sessions on same muscle group within 48h (d-1 and d).
        if !is_fixed_here {
            if day_high_legs(d as isize) && day_high_legs(d as isize - 1) {
                errors.push(format!(
                    "day {d}: consecutive high leg-load sessions (<48h)"
                ));
            }
            if day_high_upper(d as isize) && day_high_upper(d as isize - 1) {
                errors.push(format!(
                    "day {d}: consecutive high upper-body sessions (<48h)"
                ));
            }
        }

        // At most 2 key/test sessions in a row.
        if !is_fixed_here
            && day_hard(d as isize)
            && day_hard(d as isize - 1)
            && day_hard(d as isize - 2)
        {
            errors.push(format!("day {d}: 3 hard/test sessions in a row"));
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}
