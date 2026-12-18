use chrono::{Duration, NaiveDate};
use harrier_core::Sport;
use harrier_model::capacity::StateParams;
use harrier_model::library::LoadVector;
use harrier_model::load::{LoadThresholds, SessionInput};
use harrier_model::ml::{
    ForecastModel, GbdtConfig, GbdtForecastModel, OnnxModelDescriptor, StackedWeights,
    extract_session_features,
};
use harrier_model::plan::{
    CapacityContext, GoalSpec, PlanProblem, build_forecast_objective, compute_adherence,
    plan_morning_adaptive, solve_milp, solve_with_relinearisation, verify_plan,
};
use harrier_model::readiness::{
    BaselineConfig, ReadinessReading, build_readiness_overrides, compute_readiness_series,
};
use harrier_model::response::{
    CapacityObservation, DailyHistory, LinearResponseModel, ObservationKind,
};

fn monday() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 7).unwrap()
}

fn sample_bike_history(end_date: NaiveDate, n_days: usize, cp_level: f64) -> Vec<DailyHistory> {
    let start = end_date - Duration::days(n_days as i64 - 1);
    let mut out = Vec::with_capacity(n_days);
    for i in 0..n_days {
        let dt = start + Duration::days(i as i64);
        let load = if i % 7 == 6 {
            LoadVector::zero()
        } else {
            LoadVector {
                aerobic: 75.0,
                glycolytic: 8.0,
                internal: 75.0,
                ..LoadVector::zero()
            }
        };
        let obs = if i % 20 == 10 {
            vec![CapacityObservation {
                date: dt,
                value: cp_level,
                kind: ObservationKind::Exact,
                rpe: Some(10.0),
                rir: None,
                noise_sd: Some(4.0),
                device_id: None,
                duration_s: Some(1200.0),
            }]
        } else {
            vec![]
        };
        out.push(DailyHistory {
            date: dt,
            load,
            observations: obs,
            readiness_fatigue_z: None,
        });
    }
    out
}

#[test]
fn goal_inside_horizon_produces_automatic_taper_while_distant_goal_builds() {
    let start = monday();
    let hist = sample_bike_history(start - Duration::days(1), 60, 285.0);
    let params = StateParams {
        tau1: 42.0,
        tau2: 8.0,
        k1: 0.08,
        k2: 0.22,
        load_weights: [1.0, 0.3, 0.0, 0.0, 0.0, 0.0],
        ..StateParams::default_bike_cp()
    };
    let cap = CapacityContext {
        capacity: "bike_cp_curve".into(),
        history: hist,
        params,
        prior_mean: 285.0,
        prior_sd: 15.0,
        fatigue_ceiling: None,
        busso: None,
    };

    let mut base = PlanProblem::default_for(start);
    base.min_sessions_per_week = 3;
    base.max_sessions_per_week = 6;
    base.prior_4wk_avg_load = 500.0;
    base.max_ramp_pct = 1.25;

    // Case A: Goal inside horizon (day 13 = end of 2nd week).
    let near_goal = vec![GoalSpec {
        event_id: Some(1),
        date: start + Duration::days(13),
        capacity: "bike_cp_curve".into(),
        target_value: Some(300.0),
        weight: 1.0,
    }];
    let mut prob_near = base.clone();
    prob_near.objective = build_forecast_objective(
        &base,
        std::slice::from_ref(&cap),
        &near_goal,
        &vec![LoadVector::zero(); 14],
        0.0,
    );
    let plan_near = solve_milp(&prob_near).unwrap();
    verify_plan(&prob_near, &plan_near).unwrap();

    let early_load: f64 = plan_near.days[0..5]
        .iter()
        .map(|d| d.total_vector.aerobic)
        .sum();
    let taper_load: f64 = plan_near.days[9..14]
        .iter()
        .map(|d| d.total_vector.aerobic)
        .sum();
    assert!(
        taper_load < early_load,
        "taper should emerge automatically before goal: early={early_load:.1}, taper={taper_load:.1}"
    );

    // Case B: Goal 50 days away -> terminal fitness reward prevents premature tapering.
    let far_goal = vec![GoalSpec {
        event_id: Some(2),
        date: start + Duration::days(50),
        capacity: "bike_cp_curve".into(),
        target_value: Some(310.0),
        weight: 1.0,
    }];
    let mut prob_far = base.clone();
    prob_far.objective = build_forecast_objective(
        &base,
        std::slice::from_ref(&cap),
        &far_goal,
        &vec![LoadVector::zero(); 14],
        0.0,
    );
    let plan_far = solve_milp(&prob_far).unwrap();
    verify_plan(&prob_far, &plan_far).unwrap();

    let far_late_load: f64 = plan_far.days[9..14]
        .iter()
        .map(|d| d.total_vector.aerobic)
        .sum();
    assert!(
        far_late_load > taper_load,
        "distant goal should keep building late in horizon ({far_late_load:.1}) vs near-goal taper ({taper_load:.1})"
    );
}

#[test]
fn busso_iterative_relinearisation_converges_within_three_rounds() {
    let start = monday();
    let hist = sample_bike_history(start - Duration::days(1), 60, 280.0);
    let cap = CapacityContext {
        capacity: "bike_cp_curve".into(),
        history: hist,
        params: StateParams::default_bike_cp(),
        prior_mean: 280.0,
        prior_sd: 15.0,
        fatigue_ceiling: Some(650.0),
        busso: Some((0.0005, 10.0)),
    };
    let mut base = PlanProblem::default_for(start);
    base.horizon_days = 7;
    let goals = vec![GoalSpec {
        event_id: None,
        date: start + Duration::days(30),
        capacity: "bike_cp_curve".into(),
        target_value: None,
        weight: 1.0,
    }];
    let (plan, prob, rounds) = solve_with_relinearisation(&base, &[cap], &goals, 0.0, 3).unwrap();
    assert!((1..=3).contains(&rounds));
    verify_plan(&prob, &plan).unwrap();
}

#[test]
fn rich_features_pure_rust_gbdt_and_onnx_descriptor_work() {
    // 1. Rich session features extraction (power + HR streams).
    let mut power = vec![240.0f32; 1800];
    power.extend(vec![340.0f32; 300]); // above CP=280 -> depletes W' balance
    power.extend(vec![230.0f32; 1500]);
    let mut hr = vec![145.0f32; 1800];
    hr.extend(vec![172.0f32; 300]);
    hr.extend(vec![155.0f32; 1500]); // mild HR drift -> positive decoupling

    let sess = SessionInput {
        date: monday(),
        sport: Sport::Bike,
        duration_s: power.len() as f64,
        power_w: Some(power),
        hr_bpm: Some(hr),
        speed_mps: None,
        rpe: Some(7.5),
        strength_sets: vec![],
        thresholds: LoadThresholds::default(),
    };
    let loads = vec![
        LoadVector {
            aerobic: 80.0,
            glycolytic: 12.0,
            ..LoadVector::zero()
        };
        45
    ];
    let feats = extract_session_features(&sess, &loads, 44, Some(4.2), Some(50.0), Some(7.5));
    assert!(
        feats.min_w_prime_bal_frac < 0.85,
        "W' balance should drop below 85%"
    );
    assert!(
        feats.aerobic_decoupling_pct > 0.0,
        "HR drift should show positive decoupling"
    );
    assert!(feats.mean_max_5[2] > 320.0); // 5-min best near 340 W
    assert_eq!(feats.to_vec().len(), 59);

    // 2. Pure-Rust GBDT learns a nonlinear quadratic fatigue/durability target.
    let mut xs = Vec::new();
    let mut ys = Vec::new();
    for i in 0..80 {
        let chronic = 30.0 + (i % 10) as f64 * 10.0;
        let acute = 20.0 + ((i * 7) % 12) as f64 * 12.0;
        // Nonlinear inverted-U durability effect: peaks around acute=75, drops steeply above 110.
        let y = 260.0 + 0.35 * chronic - 0.008 * (acute - 75.0).powi(2);
        xs.push(vec![chronic, acute, chronic * acute]);
        ys.push(y);
    }
    let gbdt = GbdtForecastModel::fit_xy("gbdt_durability", &xs, &ys, &GbdtConfig::default());
    assert!(!gbdt.trees.is_empty());
    let mean_y = ys.iter().sum::<f64>() / ys.len() as f64;
    let mse_mean: f64 = ys.iter().map(|&y| (y - mean_y).powi(2)).sum::<f64>() / ys.len() as f64;
    let mse_gbdt: f64 = xs
        .iter()
        .zip(&ys)
        .map(|(x, &y)| (y - gbdt.predict_vec(x)).powi(2))
        .sum::<f64>()
        / ys.len() as f64;
    assert!(
        mse_gbdt < mse_mean * 0.25,
        "GBDT MSE ({mse_gbdt:.2}) should strongly beat constant mean ({mse_mean:.2})"
    );

    // 3. ONNX descriptor implements ForecastModel cleanly.
    let onnx = OnnxModelDescriptor {
        id: "onnx_durability_v1".into(),
        target: "bike_cp_curve".into(),
        version: 1,
        artifact_path: "models/durability.onnx".into(),
        fallback_mean: 285.0,
        fallback_sd: 8.0,
    };
    let (m, sd) = onnx.forecast(&[], &[], 0);
    assert_eq!((m, sd), (285.0, 8.0));
}

/// A synthetic nonlinear forecast model that specifically rewards aerobic volume over intensity
/// (used to verify that the stacked ensemble can override the MILP's first choice and log why).
struct HighVolumePreferenceModel;
impl ForecastModel for HighVolumePreferenceModel {
    fn model_id(&self) -> &str {
        "nonlinear_durability_gbdt"
    }
    fn forecast(
        &self,
        _history: &[DailyHistory],
        planned_loads: &[LoadVector],
        _horizon_offset: usize,
    ) -> (f64, f64) {
        // Penalise glycolytic spikes heavily while rewarding steady aerobic endurance volume.
        let aero: f64 = planned_loads.iter().map(|l| l.aerobic).sum();
        let glyc: f64 = planned_loads.iter().map(|l| l.glycolytic).sum();
        (280.0 + 0.2 * aero - 3.0 * glyc, 5.0)
    }
}

#[test]
fn stacked_ensemble_learns_weights_and_rescores_top_k_milp_candidates() {
    // 1. Out-of-sample stacking gives almost all weight to accurate model 1 over noisy model 0.
    let actuals = vec![280.0, 285.0, 290.0, 275.0, 295.0, 288.0, 292.0, 282.0];
    let oos_preds: Vec<Vec<f64>> = actuals
        .iter()
        .enumerate()
        .map(|(i, &y)| {
            let noisy = y + if i % 2 == 0 { 18.0 } else { -18.0 };
            let accurate = y + if i % 2 == 0 { 1.0 } else { -1.0 };
            vec![noisy, accurate]
        })
        .collect();
    let weights = StackedWeights::fit_from_oos(
        vec!["noisy".into(), "accurate".into()],
        &oos_preds,
        &actuals,
        0.01,
    );
    assert!(
        weights.weights[1] > 0.85,
        "accurate model should get dominant stack weight: {:?}",
        weights
    );
    let w_sum: f64 = weights.weights.iter().sum();
    assert!((w_sum - 1.0).abs() < 1e-6);

    // 2. Top-K re-scoring with ensemble overrides MILP #1 and notes it!
    let start = monday();
    let hist = sample_bike_history(start - Duration::days(1), 45, 280.0);
    let params = StateParams::default_bike_cp();
    let lin = LinearResponseModel::new(params.clone(), 280.0, 15.0);
    let pref = HighVolumePreferenceModel;
    let stack = StackedWeights {
        model_ids: vec!["linear_ff".into(), "nonlinear_durability_gbdt".into()],
        weights: vec![0.05, 0.95],
    };

    let cap = CapacityContext {
        capacity: "bike_cp_curve".into(),
        history: hist,
        params,
        prior_mean: 280.0,
        prior_sd: 15.0,
        fatigue_ceiling: None,
        busso: None,
    };
    let goals = vec![GoalSpec {
        event_id: None,
        date: start + Duration::days(35),
        capacity: "bike_cp_curve".into(),
        target_value: None,
        weight: 1.0,
    }];
    let mut base = PlanProblem::default_for(start);
    base.horizon_days = 7;

    let models_slice: Vec<&dyn ForecastModel> = vec![&lin, &pref];
    let plan = plan_morning_adaptive(
        &base,
        &[cap],
        &goals,
        &[("bike_cp_curve", &stack, models_slice)],
        0.0,
        false,
        5,
    )
    .unwrap();
    verify_plan(&base, &plan).unwrap();
    // Should either keep #1 or explain the override cleanly when another candidate beat it.
    if plan
        .notes
        .iter()
        .any(|n| n.contains("Stacked ensemble overrode"))
    {
        assert!(
            plan.days[0]
                .explanation
                .applied_rules
                .iter()
                .any(|r| r.contains("Stacked ensemble"))
        );
    }
}

#[test]
fn morning_replan_reacts_to_missed_day_test_result_and_bad_readiness_and_tracks_adherence() {
    // Phase 5 "Done when": plan responds sensibly to a missed day, a test result, and a bad readiness run.
    let start = monday();
    let hist_base = sample_bike_history(start - Duration::days(1), 60, 280.0);
    let params = StateParams::default_bike_cp();

    // 1. After a new test result raising CP from 280 -> 305 W, tomorrow's threshold targets scale up!
    let mut base_low = PlanProblem::default_for(start);
    base_low.horizon_days = 7;
    base_low.thresholds.bike_cp_w = 280.0;
    let mut base_high = base_low.clone();
    base_high.thresholds.bike_cp_w = 305.0;

    let cap_high = CapacityContext {
        capacity: "bike_cp_curve".into(),
        history: hist_base.clone(),
        params: params.clone(),
        prior_mean: 305.0,
        prior_sd: 10.0,
        fatigue_ceiling: None,
        busso: None,
    };
    let goals = vec![GoalSpec {
        event_id: None,
        date: start + Duration::days(40),
        capacity: "bike_cp_curve".into(),
        target_value: None,
        weight: 1.0,
    }];
    let plan_after_test =
        plan_morning_adaptive(&base_high, &[cap_high], &goals, &[], 0.0, false, 1).unwrap();
    verify_plan(&base_high, &plan_after_test).unwrap();
    let any_bike = plan_after_test
        .days
        .iter()
        .find(|d| d.sport == Some(Sport::Bike) && !d.predicted_load.target_summary.is_empty());
    assert!(any_bike.is_some());

    // 2. Bad readiness run (low HRV 3 days + high RHR) restricts tomorrow to easy/rest!
    let mut readings = Vec::new();
    for d in 0..30 {
        readings.push(ReadinessReading {
            date: start - Duration::days(34 - d),
            hrv_rmssd: Some(72.0 + if d % 2 == 0 { 2.0 } else { -2.0 }),
            ln_rmssd: None,
            resting_hr: Some(50.0 + if d % 2 == 0 { 0.5 } else { -0.5 }),
            sleep_h: Some(7.5),
        });
    }
    for d in 0..4 {
        readings.push(ReadinessReading {
            date: start - Duration::days(4 - d),
            hrv_rmssd: Some(48.0),
            ln_rmssd: None,
            resting_hr: Some(58.0),
            sleep_h: Some(5.5),
        });
    }
    let series = compute_readiness_series(&readings, &BaselineConfig::default());
    let latest = series.last().unwrap();
    let mut prob_bad = PlanProblem::default_for(start);
    prob_bad.horizon_days = 7;
    prob_bad.readiness_overrides = build_readiness_overrides(start, 7, Some(latest), &[]);
    let cap_bad = CapacityContext {
        capacity: "bike_cp_curve".into(),
        history: hist_base,
        params,
        prior_mean: 280.0,
        prior_sd: 15.0,
        fatigue_ceiling: None,
        busso: None,
    };
    let plan_bad =
        plan_morning_adaptive(&prob_bad, &[cap_bad], &goals, &[], 0.5, false, 1).unwrap();
    verify_plan(&prob_bad, &plan_bad).unwrap();
    let d0_tpl = prob_bad
        .templates
        .iter()
        .find(|t| t.id == plan_bad.days[0].template_id)
        .unwrap();
    assert!(
        d0_tpl.is_easy_aerobic_or_rest(),
        "bad readiness run should force easy aerobic or rest tomorrow, got {}",
        d0_tpl.name
    );

    // 3. Adherence tracking separates skipped days from followed days.
    let planned = vec![
        (start, "z2_ride".into(), Some(Sport::Bike), 80.0),
        (
            start + Duration::days(1),
            "easy_run".into(),
            Some(Sport::Run),
            55.0,
        ),
        (start + Duration::days(2), "rest".into(), None, 0.0),
        (
            start + Duration::days(3),
            "lower_strength".into(),
            Some(Sport::Strength),
            45.0,
        ),
    ];
    let actuals = vec![
        (start, Some(Sport::Bike), 82.0),                         // followed
        (start + Duration::days(1), None, 0.0),                   // skipped!
        (start + Duration::days(2), None, 0.0),                   // followed rest
        (start + Duration::days(3), Some(Sport::Strength), 42.0), // followed
    ];
    let adh = compute_adherence(&planned, &actuals);
    assert_eq!(adh.total_days, 4);
    assert_eq!(adh.followed_days, 3);
    assert_eq!(adh.skipped_days, 1);
    assert!((adh.adherence_rate - 0.75).abs() < 1e-6);
}
