use chrono::{NaiveDate, Weekday};
use harrier_core::Sport;
use harrier_model::library::{
    LoadLevel, TagLevels, ThresholdSnapshot, default_templates, template_to_load,
};
use harrier_model::plan::{
    AvailabilityOverride, DayReadinessOverride, PlanObjective, PlanProblem, PriorDaySummary,
    SolverMode, TestScheduleRule, solve_beam, solve_milp, solve_top_k, verify_plan,
};
use proptest::prelude::*;

fn monday() -> NaiveDate {
    // 2026-12-07 is a Monday.
    NaiveDate::from_ymd_opt(2026, 12, 7).unwrap()
}

#[test]
fn default_14_day_plan_is_valid_and_deterministic() {
    let problem = PlanProblem::default_for(monday());
    let plan_a = solve_milp(&problem).unwrap();
    let plan_b = solve_milp(&problem).unwrap();
    assert_eq!(plan_a, plan_b, "MILP solver must be deterministic");
    assert_eq!(plan_a.days.len(), 14);
    assert!(plan_a.days[0].committed);
    assert!(plan_a.days[1..].iter().all(|d| !d.committed));
    verify_plan(&problem, &plan_a).expect("plan must satisfy all constraints");
}

#[test]
fn availability_and_overrides_are_enforced() {
    let mut problem = PlanProblem::default_for(monday());
    // Make Friday unavailable, and add a Tuesday override with max 45 minutes.
    for a in &mut problem.availability {
        if a.weekday == Weekday::Fri {
            a.available = false;
            a.max_minutes = 0;
        }
    }
    let tue = monday() + chrono::Duration::days(1);
    problem.overrides.push(AvailabilityOverride {
        date: tue,
        available: true,
        max_minutes: 45,
    });
    let sat_wk2 = monday() + chrono::Duration::days(12);
    problem.overrides.push(AvailabilityOverride {
        date: sat_wk2,
        available: false,
        max_minutes: 0,
    });

    let plan = solve_milp(&problem).unwrap();
    verify_plan(&problem, &plan).unwrap();

    // Both Fridays must be Rest.
    assert_eq!(plan.days[4].template_id, "rest");
    assert_eq!(plan.days[11].template_id, "rest");
    // Override Saturday week 2 must be Rest.
    assert_eq!(plan.days[12].template_id, "rest");
    // Tuesday override: chosen template must be <= 45 min.
    let tue_tpl = problem
        .templates
        .iter()
        .find(|t| t.id == plan.days[1].template_id)
        .unwrap();
    assert!(tue_tpl.length_min <= 45);
}

#[test]
fn pinned_days_only_pick_pinned_sport() {
    let mut problem = PlanProblem::default_for(monday());
    for a in &mut problem.availability {
        if a.weekday == Weekday::Mon {
            a.pinned_sport = Some(Sport::Run);
        }
        if a.weekday == Weekday::Tue {
            a.pinned_sport = Some(Sport::Strength);
        }
    }
    let plan = solve_milp(&problem).unwrap();
    verify_plan(&problem, &plan).unwrap();

    // Mondays (0, 7) are Run; Tuesdays (1, 8) are Strength.
    assert_eq!(plan.days[0].sport, Some(Sport::Run));
    assert_eq!(plan.days[7].sport, Some(Sport::Run));
    assert_eq!(plan.days[1].sport, Some(Sport::Strength));
    assert_eq!(plan.days[8].sport, Some(Sport::Strength));
    assert!(plan.days[0].pinned);
    assert!(plan.days[1].pinned);
}

#[test]
fn example_week_with_bike_test_due_respects_freshness_and_explains() {
    // From adaptive-training.html:
    // Pinned: Monday run, Tuesday strength; Friday unavailable; 20-min bike test due on Wednesday.
    let mut problem = PlanProblem::default_for(monday());
    problem.horizon_days = 7;
    problem.min_sessions_per_week = 5;
    problem.max_sessions_per_week = 6;
    for a in &mut problem.availability {
        match a.weekday {
            Weekday::Mon => a.pinned_sport = Some(Sport::Run),
            Weekday::Tue => a.pinned_sport = Some(Sport::Strength),
            Weekday::Fri => {
                a.available = false;
                a.max_minutes = 0;
            }
            _ => {}
        }
    }
    // Bike test window narrowed to Wednesday (day 2) to match the example scenario.
    let wed = monday() + chrono::Duration::days(2);
    problem.test_schedules.push(TestScheduleRule {
        capacity: "bike_cp_curve".into(),
        spacing_days_min: 28,
        spacing_days_max: 28,
        preferred_weekday: Some(Weekday::Wed),
        max_sd: None,
        last_test_date: Some(wed - chrono::Duration::days(28)),
        current_sd: None,
    });

    let plan = solve_milp(&problem).unwrap();
    verify_plan(&problem, &plan).unwrap();

    // Wed (index 2) gets a bike test.
    assert!(plan.days[2].is_test);
    assert_eq!(plan.days[2].sport, Some(Sport::Bike));

    // Mon (index 0) is pinned run, must NOT be high leg load (so Easy run, not Run intervals).
    assert_eq!(plan.days[0].template_id, "easy_run");
    // Tue (index 1) is pinned strength, must NOT be lower-body strength (high legs blocked 48h before test).
    assert_ne!(plan.days[1].template_id, "lower_strength");
    assert_eq!(plan.days[1].sport, Some(Sport::Strength));
    assert!(
        plan.days[1]
            .explanation
            .applied_rules
            .iter()
            .any(|r| r.contains("freshness")),
        "Tuesday explanation should mention freshness rule: {:?}",
        plan.days[1].explanation
    );
    // Fri (index 4) is unavailable -> Rest.
    assert_eq!(plan.days[4].template_id, "rest");
}

#[test]
fn test_not_due_schedules_none_and_high_sd_triggers_early() {
    let mut problem = PlanProblem::default_for(monday());
    // Last test was 7 days ago, spacing 28–42 days -> NOT due in next 14 days.
    problem.test_schedules.push(TestScheduleRule {
        capacity: "bike_cp_curve".into(),
        spacing_days_min: 28,
        spacing_days_max: 42,
        preferred_weekday: None,
        max_sd: Some(12.0),
        last_test_date: Some(monday() - chrono::Duration::days(7)),
        current_sd: Some(5.0),
    });

    let plan_no_test = solve_milp(&problem).unwrap();
    verify_plan(&problem, &plan_no_test).unwrap();
    assert!(plan_no_test.days.iter().all(|d| !d.is_test));

    // Now widen uncertainty beyond max_sd -> triggers test early!
    problem.test_schedules[0].current_sd = Some(15.0);
    let plan_early_test = solve_milp(&problem).unwrap();
    verify_plan(&problem, &plan_early_test).unwrap();
    let test_days: Vec<_> = plan_early_test.days.iter().filter(|d| d.is_test).collect();
    assert_eq!(test_days.len(), 1);
    assert!(
        test_days[0]
            .explanation
            .applied_rules
            .iter()
            .any(|r| r.contains("uncertainty"))
    );
}

#[test]
fn prior_days_enforce_boundary_freshness_recovery_and_hard_limit() {
    let mut problem = PlanProblem::default_for(monday());
    problem.horizon_days = 7;
    // Both day -2 and day -1 were hard sessions, and day -1 was high leg load.
    problem.prior_days = vec![
        PriorDaySummary {
            date: monday() - chrono::Duration::days(2),
            legs_load: LoadLevel::Medium,
            upper_load: LoadLevel::None,
            is_hard_or_test: true,
        },
        PriorDaySummary {
            date: monday() - chrono::Duration::days(1),
            legs_load: LoadLevel::High,
            upper_load: LoadLevel::None,
            is_hard_or_test: true,
        },
    ];

    let plan = solve_milp(&problem).unwrap();
    verify_plan(&problem, &plan).unwrap();

    // Day 0 cannot be hard/test (would be 3rd consecutive hard day) and cannot be high legs.
    let d0_tpl = problem
        .templates
        .iter()
        .find(|t| t.id == plan.days[0].template_id)
        .unwrap();
    assert!(!d0_tpl.is_hard_or_test());
    assert!(!d0_tpl.tags.legs.is_high());

    // Day 1 also cannot be a bike/run key or test because day -1 had high legs (2 days before day 1).
    let d1_tpl = problem
        .templates
        .iter()
        .find(|t| t.id == plan.days[1].template_id)
        .unwrap();
    if matches!(d1_tpl.sport, Some(Sport::Bike | Sport::Run)) {
        assert!(!d1_tpl.is_hard_or_test());
    }
}

#[test]
fn ramp_limit_caps_weekly_load() {
    let mut problem = PlanProblem::default_for(monday());
    problem.prior_4wk_avg_load = 200.0;
    problem.max_ramp_pct = 1.10; // cap = 220
    problem.objective = PlanObjective::RulesOnly {
        target_weekly_load: 450.0, // wants more, but ramp caps it
    };

    let plan = solve_milp(&problem).unwrap();
    verify_plan(&problem, &plan).unwrap();

    for w in 0..2 {
        let wk_load: f64 = plan.days[w * 7..(w + 1) * 7]
            .iter()
            .map(|d| d.total_vector.total_load())
            .sum();
        assert!(
            wk_load <= 220.0 + 1e-3,
            "week {w} load {wk_load} exceeded 220"
        );
    }
}

#[test]
fn readiness_overrides_block_hard_sessions_injuries_and_tests() {
    let mut problem = PlanProblem::default_for(monday());
    problem.horizon_days = 7;
    // Day 0: illness -> force rest.
    // Day 1: low HRV + high RHR -> easy aerobic or rest only.
    // Day 2: knee injury -> blocks leg-heavy/medium templates.
    problem.readiness_overrides = vec![
        DayReadinessOverride {
            date: monday(),
            force_rest: true,
            reasons: vec!["Illness tag active".into()],
            ..Default::default()
        },
        DayReadinessOverride {
            date: monday() + chrono::Duration::days(1),
            easy_aerobic_or_rest_only: true,
            block_tests: true,
            reasons: vec!["7-day HRV below normal for 2 days with elevated RHR".into()],
            ..Default::default()
        },
        DayReadinessOverride {
            date: monday() + chrono::Duration::days(2),
            blocked_body_areas: vec!["knee".into()],
            reasons: vec!["Injury tag: knee".into()],
            ..Default::default()
        },
    ];

    let plan = solve_milp(&problem).unwrap();
    verify_plan(&problem, &plan).unwrap();

    assert_eq!(plan.days[0].template_id, "rest");
    let d1_tpl = problem
        .templates
        .iter()
        .find(|t| t.id == plan.days[1].template_id)
        .unwrap();
    assert!(d1_tpl.is_easy_aerobic_or_rest());

    let d2_tpl = problem
        .templates
        .iter()
        .find(|t| t.id == plan.days[2].template_id)
        .unwrap();
    assert!(!d2_tpl.loads_body_area("knee"));
}

#[test]
fn fixed_day_swap_and_top_k_distinct_plans() {
    let mut problem = PlanProblem::default_for(monday());
    problem.horizon_days = 7;
    let thu = monday() + chrono::Duration::days(3);
    problem.fixed_days.push((thu, "z2_ride".into()));

    let top = solve_top_k(&problem, 3).unwrap();
    assert_eq!(top.len(), 3);
    for p in &top {
        assert_eq!(p.days[3].template_id, "z2_ride");
        verify_plan(&problem, p).unwrap();
    }
    let ids: Vec<Vec<&str>> = top
        .iter()
        .map(|p| p.days.iter().map(|d| d.template_id.as_str()).collect())
        .collect();
    assert_ne!(ids[0], ids[1]);
    assert_ne!(ids[1], ids[2]);
    assert_ne!(ids[0], ids[2]);
    assert!(top[0].objective_value >= top[1].objective_value - 1e-5);
    assert!(top[1].objective_value >= top[2].objective_value - 1e-5);
}

#[test]
fn double_session_slot_works_when_enabled() {
    let mut problem = PlanProblem::default_for(monday());
    problem.horizon_days = 7;
    problem.min_sessions_per_week = 6;
    problem.max_sessions_per_week = 8;
    for a in &mut problem.availability {
        if a.weekday == Weekday::Sat {
            a.second_slot = true;
            a.max_minutes = 180;
        }
    }
    let plan = solve_milp(&problem).unwrap();
    verify_plan(&problem, &plan).unwrap();
}

#[test]
fn template_to_load_scales_with_cp_and_produces_targets() {
    let templates = default_templates();
    let thresh_tpl = templates
        .iter()
        .find(|t| t.id == "threshold_intervals")
        .unwrap();
    let low_cp = ThresholdSnapshot {
        bike_cp_w: 220.0,
        ..Default::default()
    };
    let high_cp = ThresholdSnapshot {
        bike_cp_w: 320.0,
        ..Default::default()
    };
    let l1 = template_to_load(thresh_tpl, &low_cp, &TagLevels::default());
    let l2 = template_to_load(thresh_tpl, &high_cp, &TagLevels::default());
    // Normalised aerobic units are relative to CP (1h @ CP = 100), so load stays comparable,
    // while target watts scale with CP!
    assert!((l1.vector.aerobic - l2.vector.aerobic).abs() < 1e-6);
    assert!(l1.target_summary.contains("209–220 W"));
    assert!(l2.target_summary.contains("304–320 W"));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(16))]
    #[test]
    fn milp_matches_or_beats_beam_search_and_both_satisfy_constraints(
        unavail_day in 0usize..7,
        target_load in 180.0f64..420.0,
        min_sess in 3u32..5,
        test_due in any::<bool>(),
    ) {
        let mut problem = PlanProblem::default_for(monday());
        problem.horizon_days = 7;
        problem.min_sessions_per_week = min_sess;
        problem.max_sessions_per_week = 6;
        problem.prior_4wk_avg_load = 420.0;
        problem.max_ramp_pct = 1.25;
        problem.objective = PlanObjective::RulesOnly { target_weekly_load: target_load };
        problem.availability[unavail_day].available = false;
        problem.availability[unavail_day].max_minutes = 0;

        if test_due {
            problem.test_schedules.push(TestScheduleRule {
                capacity: "bike_cp_curve".into(),
                spacing_days_min: 28,
                spacing_days_max: 42,
                preferred_weekday: None,
                max_sd: None,
                last_test_date: Some(monday() - chrono::Duration::days(30)),
                current_sd: None,
            });
        }

        let milp = solve_milp(&problem).expect("MILP should be feasible");
        verify_plan(&problem, &milp).expect("MILP plan must satisfy all constraints");

        if let Ok(beam) = solve_beam(&problem, 48) {
            verify_plan(&problem, &beam).expect("beam plan must satisfy all constraints");
            prop_assert!(
                milp.objective_value >= beam.objective_value - 1e-3,
                "MILP ({}) should be >= beam ({})",
                milp.objective_value,
                beam.objective_value
            );
            prop_assert_eq!(beam.solver_used, SolverMode::BeamSearch);
        }
    }
}
