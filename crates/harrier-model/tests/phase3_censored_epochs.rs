use chrono::{Duration, NaiveDate};
use harrier_model::backtest::{score_observation, summarise_score};
use harrier_model::capacity::{
    KalmanState, RpeMarginCurve, RpeTableKind, StateParams, rpe_to_pct_1rm, rts_smoother,
    strength_set_to_e1rm, update_exact, update_exact_student_t, update_lower_bound,
    update_upper_bound,
};
use harrier_model::epochs::{
    DeviceOffset, HazardMarker, HazardPrior, InnovationPoint, detect_change_points,
};
use harrier_model::fit::{FilterOptions, HierarchicalPrior, evaluate_likelihood_with_options};
use harrier_model::library::LoadVector;
use harrier_model::response::{CapacityObservation, DailyHistory, ObservationKind};

fn day0() -> NaiveDate {
    NaiveDate::from_ymd_opt(2025, 3, 1).unwrap()
}

struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed)
    }
    fn next_f64(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 11) as f64) / ((1u64 << 53) as f64)
    }
    fn normal(&mut self, sd: f64) -> f64 {
        let u1 = self.next_f64().clamp(1e-12, 1.0 - 1e-12);
        let u2 = self.next_f64();
        let z = (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos();
        z * sd
    }
}

#[test]
fn truncated_normal_bounds_update_mean_and_uncertainty_correctly() {
    let params = StateParams::default_bike_cp();
    let state = KalmanState::initial(270.0, 15.0);
    let (mu0, sd0) = state.predicted_capacity(&params);

    // Lower bound at 285 W (15 W above current mean): raises mean above 285? Actually
    // E[Y | Y >= 285] > 285, projected onto latent state raises mean significantly,
    // and reduces SD, yet keeps SD wider than an exact observation at 285.
    let (lb_state, _, _) = update_lower_bound(&state, &params, 285.0, 5.0);
    let (exact_state, _, _) = update_exact(&state, &params, 285.0, 5.0);
    let (mu_lb, sd_lb) = lb_state.predicted_capacity(&params);
    let (_, sd_ex) = exact_state.predicted_capacity(&params);

    assert!(
        mu_lb > mu0 + 10.0,
        "lower bound should raise mean: {mu0} -> {mu_lb}"
    );
    assert!(
        sd_lb < sd0,
        "lower bound should reduce uncertainty: {sd0} -> {sd_lb}"
    );
    assert!(
        sd_lb > sd_ex,
        "lower bound should remain more uncertain than exact: lb={sd_lb}, ex={sd_ex}"
    );

    // Upper bound at 255 W (failed target): lowers mean and reduces uncertainty.
    let (ub_state, _, _) = update_upper_bound(&state, &params, 255.0, 5.0);
    let (mu_ub, sd_ub) = ub_state.predicted_capacity(&params);
    assert!(
        mu_ub < mu0 - 10.0,
        "upper bound should lower mean: {mu0} -> {mu_ub}"
    );
    assert!(sd_ub < sd0);

    // Extreme tail stability (10 SD away): finite, no NaN.
    let (ext_state, _, _) = update_lower_bound(&state, &params, 450.0, 5.0);
    let (mu_ext, sd_ext) = ext_state.predicted_capacity(&params);
    assert!(mu_ext.is_finite() && sd_ext.is_finite() && sd_ext > 0.0);
}

#[test]
fn student_t_robust_update_resists_power_meter_spike() {
    let params = StateParams::default_bike_cp();
    let state = KalmanState::initial(280.0, 8.0);

    // A +120 W bogus power-meter spike!
    let (gauss_state, _, _) = update_exact(&state, &params, 400.0, 5.0);
    let (t_state, _, _, weight) = update_exact_student_t(&state, &params, 400.0, 5.0, 4.0);

    let (mu_g, _) = gauss_state.predicted_capacity(&params);
    let (mu_t, _) = t_state.predicted_capacity(&params);
    assert!(
        weight < 0.1,
        "outlier weight should shrink sharply, got {weight}"
    );
    assert!(
        (mu_t - 280.0).abs() < (mu_g - 280.0).abs() * 0.35,
        "Student-t ({mu_t:.1}) should resist spike far more than Gaussian ({mu_g:.1})"
    );
}

#[test]
fn rpe_tables_and_margin_curve_work_and_learn_from_pairs() {
    assert!(
        RpeTableKind::TuchschererRts
            .citation()
            .contains("Tuchscherer")
    );
    assert!(RpeTableKind::HelmsZourdos.citation().contains("Helms"));

    // 1 rep @ RPE 10 == 100% 1RM in both tables.
    assert!((rpe_to_pct_1rm(RpeTableKind::TuchschererRts, 1, 10.0) - 1.0).abs() < 1e-9);
    assert!((rpe_to_pct_1rm(RpeTableKind::HelmsZourdos, 1, 10.0) - 1.0).abs() < 1e-9);

    // 5 reps @ RPE 8 (2 RIR) ≈ 81.1% in RTS -> 100 kg implies ~123.3 kg e1RM.
    let (e1rm, kind, sd) =
        strength_set_to_e1rm(RpeTableKind::TuchschererRts, 100.0, 5, Some(8.0), None).unwrap();
    assert!((e1rm - 123.3).abs() < 1.0, "e1rm = {e1rm}");
    assert_eq!(kind, ObservationKind::SubMaximal);
    assert!(sd > 3.0);

    // Failure set (RIR 0) -> Exact observation with tighter noise.
    let (_, kind_fail, sd_fail) =
        strength_set_to_e1rm(RpeTableKind::TuchschererRts, 100.0, 3, None, Some(0.0)).unwrap();
    assert_eq!(kind_fail, ObservationKind::Exact);
    assert!(sd_fail < sd);

    // openGym's "4+" RIR: a lower bound counting the reps in reserve, above
    // what the same set to failure gives and above Epley at the reps done.
    let (floor, kind_easy, _) =
        strength_set_to_e1rm(RpeTableKind::TuchschererRts, 100.0, 8, None, Some(4.0)).unwrap();
    assert_eq!(kind_easy, ObservationKind::LowerBound);
    assert!(
        (floor - 100.0 * (1.0 + 12.0 / 30.0)).abs() < 1e-9,
        "floor = {floor}"
    );
    let (to_failure, _, _) =
        strength_set_to_e1rm(RpeTableKind::TuchschererRts, 100.0, 8, None, Some(0.0)).unwrap();
    assert!(floor > to_failure && floor > 100.0 * (1.0 + 8.0 / 30.0));

    // Athlete-specific bike/run RPE-to-margin curve learns from tests with logged RPE.
    // Suppose this athlete has ~4.5% headroom per RPE point below 10.
    let pairs = vec![
        (275.0, 300.0, 8.0), // 2 RPE below -> ~9.1% margin
        (287.0, 300.0, 9.0), // 1 RPE below -> ~4.5% margin
        (264.0, 300.0, 7.0), // 3 RPE below -> ~13.6% margin
        (298.0, 300.0, 10.0),
        (274.0, 300.0, 8.0),
        (286.0, 300.0, 9.0),
    ];
    let learned = RpeMarginCurve::fit_from_pairs(&pairs);
    let default = RpeMarginCurve::default();
    assert!(
        learned.slope_per_rpe > default.slope_per_rpe,
        "learned slope ({}) should rise above default ({})",
        learned.slope_per_rpe,
        default.slope_per_rpe
    );
    let (est, est_sd) = learned.estimate_capacity(275.0, 8.0);
    assert!((est - 300.0).abs() < 6.0, "est = {est}");
    assert!(est_sd > 3.0);
}

#[test]
fn bocpd_detects_step_jump_respects_markers_and_smoother_epoch_boundaries() {
    let mut prior = HazardPrior::default();

    // 10 steady observations (z ~ 0) followed by a +4 SD fitness jump.
    let mut innovs = Vec::new();
    for i in 0..20 {
        let z = if i < 10 {
            if i % 2 == 0 { 0.25 } else { -0.25 }
        } else {
            3.8 + if i % 2 == 0 { 0.2 } else { -0.2 }
        };
        innovs.push(InnovationPoint {
            day_index: i * 7,
            date: day0() + Duration::days((i * 7) as i64),
            z_score: z,
        });
    }

    let det = detect_change_points("bike_cp_curve", &innovs, &prior, &[], &[], 0.50);
    assert!(
        !det.epochs.is_empty(),
        "BOCPD should detect the +4 SD step shift"
    );
    let detected_date = det.epochs[0].start_date;
    let true_shift_date = day0() + Duration::days(70);
    assert!(
        (detected_date - true_shift_date).num_days().abs() <= 14,
        "detected {detected_date}, expected near {true_shift_date}"
    );

    // Flat noise + manual marker must NOT force a reset when data does not agree!
    let flat: Vec<InnovationPoint> = (0..15)
        .map(|i| InnovationPoint {
            day_index: i * 5,
            date: day0() + Duration::days((i * 5) as i64),
            z_score: if i % 2 == 0 { 0.1 } else { -0.1 },
        })
        .collect();
    let marker = HazardMarker {
        date: day0() + Duration::days(35),
        label: "Bike fit change".into(),
        hazard_multiplier: 6.0,
        window_days: 7,
    };
    let det_flat = detect_change_points("bike_cp_curve", &flat, &prior, &[marker], &[], 0.55);
    assert!(
        det_flat.epochs.is_empty(),
        "manual marker alone should not force a reset when data agrees with prior regime"
    );

    // Dismissing an epoch lowers the hazard prior.
    let h_before = prior.base_hazard();
    prior.record_decision(false);
    assert!(prior.base_hazard() < h_before);

    // Verify RTS smoother does NOT smooth across an epoch break!
    let params = StateParams::default_bike_cp();
    let hprior = HierarchicalPrior::from_defaults(&params);
    let mut hist = Vec::new();
    for d in 0..40 {
        let dt = day0() + Duration::days(d as i64);
        let mut obs = Vec::new();
        if d == 5 || d == 15 {
            obs.push(CapacityObservation {
                date: dt,
                value: 250.0,
                kind: ObservationKind::Exact,
                rpe: Some(10.0),
                rir: None,
                noise_sd: Some(3.0),
                device_id: None,
                duration_s: None,
            });
        } else if d == 25 || d == 35 {
            obs.push(CapacityObservation {
                date: dt,
                value: 310.0,
                kind: ObservationKind::Exact,
                rpe: Some(10.0),
                rir: None,
                noise_sd: Some(3.0),
                device_id: None,
                duration_s: None,
            });
        }
        hist.push(DailyHistory {
            date: dt,
            load: LoadVector::zero(),
            observations: obs,
            readiness_fatigue_z: None,
        });
    }
    let opts = FilterOptions {
        epoch_breaks: vec![20],
        ..Default::default()
    };
    let eval = evaluate_likelihood_with_options(&hist, &params, 250.0, 25.0, &hprior, &opts);
    let smoothed_no_break = rts_smoother(&eval.steps, &params, &[]);
    let smoothed_with_break = rts_smoother(&eval.steps, &params, &[20]);
    let before_break_no = smoothed_no_break[18].predicted_capacity(&params).0;
    let before_break_yes = smoothed_with_break[18].predicted_capacity(&params).0;
    assert!(
        (before_break_yes - 250.0).abs() < 0.2 && before_break_no > 253.0,
        "with epoch break at day 20, day 18 ({before_break_yes:.1}) must stay at 250.0 and not be pulled up like without break ({before_break_no:.1})"
    );
}

#[test]
fn power_meter_device_offset_recovers_calibration_shift() {
    // Dual recordings: new meter reads +14 W high relative to reference.
    let dual = vec![
        (294.0, 280.0),
        (263.5, 250.0),
        (315.0, 300.0),
        (244.0, 230.0),
    ];
    let off_dual =
        DeviceOffset::estimate_from_dual_recordings("pm_new", "bike_cp_curve", &dual, 20.0, 3.0);
    assert!(
        (off_dual.offset_mean - 14.0).abs() < 1.5,
        "dual offset = {}",
        off_dual.offset_mean
    );
    assert!(off_dual.offset_sd < 3.0);
    assert!((off_dual.adjust_reading(294.0) - 280.0).abs() < 1.5);

    // HR-to-power switch: before meter P = 2.0 * HR - 80; after meter reads +18 W higher.
    let before: Vec<(f64, f64)> = (0..10)
        .map(|i| {
            let hr = 135.0 + i as f64 * 3.0;
            (hr, 2.0 * hr - 80.0)
        })
        .collect();
    let after: Vec<(f64, f64)> = (0..10)
        .map(|i| {
            let hr = 138.0 + i as f64 * 3.0;
            (hr, 2.0 * hr - 80.0 + 18.0)
        })
        .collect();
    let off_hr = DeviceOffset::estimate_from_hr_power_switch(
        "pm_switch",
        "bike_cp_curve",
        &before,
        &after,
        25.0,
    );
    assert!(
        (off_hr.offset_mean - 18.0).abs() < 3.0,
        "HR-power offset = {}",
        off_hr.offset_mean
    );
}

#[test]
fn censored_backtest_80_percent_intervals_are_well_calibrated() {
    // Phase 3 "Done when": backtest's 80% ranges contain roughly 80% of exact results,
    // and bounded observations agree with their bounds.
    let params = StateParams {
        tau1: 40.0,
        tau2: 9.0,
        k1: 0.08,
        k2: 0.16,
        process_noise_b: 0.4,
        obs_noise_sd: 4.5,
        load_weights: [1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        ..StateParams::default_bike_cp()
    };

    let mut rng = Rng::new(20261209);
    let mut b = 270.0;
    let mut f = 0.0;
    let mut a = 0.0;
    let df = params.decay_f();
    let da = params.decay_a();

    let mut state = KalmanState::initial(270.0, 15.0);
    let mut points = Vec::new();
    let mut gap = 0.0;

    for d in 0..450 {
        let dt = day0() + Duration::days(d as i64);
        let load_w = if d % 7 == 6 {
            0.0
        } else {
            70.0 + 25.0 * ((d % 5) as f64)
        };
        gap = if load_w <= 1e-9 { gap + 1.0 } else { 0.0 };

        // True generative dynamics.
        b += rng.normal(params.process_noise_b);
        f = df * f + load_w;
        a = da * a + load_w;
        let true_cap = b + params.k1 * f - params.k2 * a;

        // Forward filter prediction BEFORE observing day d.
        state = harrier_model::capacity::predict_step(&state, &params, load_w, gap);
        let (pred_mean, state_sd) = state.predicted_capacity(&params);
        let pred_sd = (state_sd * state_sd + params.obs_noise_sd * params.obs_noise_sd).sqrt();

        if d >= 20 && d % 6 == 0 {
            let y_obs = true_cap + rng.normal(params.obs_noise_sd);
            if d % 18 == 0 {
                // Lower-bounded effort (stopped ~10 W below true max).
                let lb = y_obs - 10.0;
                points.push(score_observation(
                    dt,
                    pred_mean,
                    pred_sd,
                    lb,
                    ObservationKind::LowerBound,
                    Some(8.0),
                ));
                state = update_lower_bound(&state, &params, lb, params.obs_noise_sd).0;
            } else {
                // Exact maximal test.
                points.push(score_observation(
                    dt,
                    pred_mean,
                    pred_sd,
                    y_obs,
                    ObservationKind::Exact,
                    Some(10.0),
                ));
                state = update_exact(&state, &params, y_obs, params.obs_noise_sd).0;
            }
        }
    }

    let summary = summarise_score("censored_kalman", points);
    assert!(summary.n_exact >= 40);
    assert!(summary.n_bounded >= 20);
    assert!(
        (0.68..=0.92).contains(&summary.coverage_80),
        "80% coverage should be near 0.80, got {:.3}",
        summary.coverage_80
    );
    assert!(
        summary.bound_agreement >= 0.85,
        "bound agreement should be high, got {:.3}",
        summary.bound_agreement
    );
}
