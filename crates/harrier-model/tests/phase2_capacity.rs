use chrono::{Duration, NaiveDate};
use harrier_core::Sport;
use harrier_model::backtest::run_backtest;
use harrier_model::capacity::{
    CpCurveState, SharedStrengthPair, StateParams, cp_curve_predict, rts_smoother,
};
use harrier_model::fit::{
    FieldEffort, HierarchicalPrior, evaluate_likelihood, fit_history, fit_parameters,
};
use harrier_model::library::LoadVector;
use harrier_model::load::{
    ClassicTssLoadModel, LoadModel, LoadThresholds, SessionInput, StrengthSetInput,
    ThreeDimLoadModel, durability_efforts,
};
use harrier_model::response::{
    BussoVariableFatigueModel, CapacityObservation, DailyHistory, ElasticNetResponseModel,
    LinearResponseModel, ObservationKind, ResponseModel,
};

fn start_date() -> NaiveDate {
    NaiveDate::from_ymd_opt(2025, 1, 1).unwrap()
}

/// Deterministic pseudo-normal noise via Box-Muller on an LCG so synthetic tests are 100% reproducible.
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

/// Generates a realistic 240-day synthetic athlete with structured build/taper blocks,
/// true fitness-fatigue dynamics, and periodic exact tests.
fn synthetic_athlete(
    true_params: &StateParams,
    base_capacity: f64,
    n_days: usize,
    test_every: usize,
    is_strength: bool,
    seed: u64,
) -> (Vec<DailyHistory>, Vec<f64>) {
    let mut rng = Rng::new(seed);
    let mut f = 0.0;
    let mut a = 0.0;
    let df = true_params.decay_f();
    let da = true_params.decay_a();

    let mut history = Vec::with_capacity(n_days);
    let mut true_perf = Vec::with_capacity(n_days);

    for d in 0..n_days {
        let date = start_date() + Duration::days(d as i64);
        // 4-week undulating build + taper cycle with strong load swings so fitness & fatigue separate.
        let cycle = d % 28;
        let load_mag = if cycle < 18 {
            // Build block: 3 hard days, 2 medium, 2 rest
            match d % 7 {
                0 | 2 | 4 => 110.0,
                1 | 5 => 65.0,
                _ => 0.0,
            }
        } else if cycle < 23 {
            // Heavy overload
            match d % 7 {
                6 => 0.0,
                _ => 130.0,
            }
        } else {
            // Taper / recovery
            match d % 7 {
                1 | 4 => 35.0,
                _ => 0.0,
            }
        };

        let load = if is_strength {
            LoadVector {
                leg_strength: if d % 2 == 0 { load_mag * 0.7 } else { 0.0 },
                internal: load_mag * 0.5,
                ..LoadVector::zero()
            }
        } else {
            LoadVector {
                aerobic: load_mag,
                glycolytic: if load_mag > 100.0 { 18.0 } else { 2.0 },
                neuromuscular: if load_mag > 120.0 { 6.0 } else { 0.0 },
                internal: load_mag,
                ..LoadVector::zero()
            }
        };

        let w = load.dot(&true_params.load_weights);
        f = df * f + w;
        a = da * a + w;
        let perf = base_capacity + true_params.k1 * f - true_params.k2 * a;
        true_perf.push(perf);

        let mut observations = Vec::new();
        if d >= 14 && (d % test_every == 0 || cycle == 22 || cycle == 27) {
            let y = perf + rng.normal(true_params.obs_noise_sd);
            observations.push(CapacityObservation {
                date,
                value: y,
                kind: ObservationKind::Exact,
                rpe: Some(10.0),
                rir: None,
                noise_sd: None,
                device_id: None,
                duration_s: Some(1200.0),
            });
        }

        history.push(DailyHistory {
            date,
            load,
            observations,
            readiness_fatigue_z: None,
        });
    }

    (history, true_perf)
}

#[test]
fn three_dim_load_model_scales_1h_at_cp_to_100_and_splits_above_cp() {
    let model = ThreeDimLoadModel;
    let th = LoadThresholds {
        cp_w: 280.0,
        pmax_w: 1000.0,
        ..Default::default()
    };

    // 1 hour steady at CP => exactly 100 aerobic, 0 glycolytic, 0 neuromuscular.
    let steady = SessionInput {
        date: start_date(),
        sport: Sport::Bike,
        duration_s: 3600.0,
        power_w: Some(vec![280.0; 3600]),
        hr_bpm: None,
        speed_mps: None,
        rpe: Some(8.0),
        strength_sets: vec![],
        thresholds: th,
    };
    let lv = model.compute_load(&steady);
    assert!((lv.aerobic - 100.0).abs() < 1e-6);
    assert!(lv.glycolytic.abs() < 1e-6);
    assert!(lv.neuromuscular.abs() < 1e-6);

    // Sprint / VO2 intervals above CP split into aerobic + glycolytic + neuromuscular.
    let mut hard_power = vec![200.0f32; 1800];
    hard_power.extend(vec![460.0f32; 300]);
    hard_power.extend(vec![820.0f32; 30]);
    let hard = SessionInput {
        date: start_date(),
        sport: Sport::Bike,
        duration_s: hard_power.len() as f64,
        power_w: Some(hard_power),
        hr_bpm: None,
        speed_mps: None,
        rpe: Some(9.0),
        strength_sets: vec![],
        thresholds: th,
    };
    let lv_hard = model.compute_load(&hard);
    assert!(lv_hard.aerobic > 30.0);
    assert!(lv_hard.glycolytic > 10.0);
    assert!(lv_hard.neuromuscular > 5.0);

    // Classic TSS model produces positive aerobic TSS on the same ride.
    let tss = ClassicTssLoadModel.compute_load(&hard);
    assert!(tss.aerobic > 40.0);
    assert_eq!(tss.glycolytic, 0.0);

    // Strength sets split into leg vs upper-body weighted by RPE/RIR.
    let lift = SessionInput {
        date: start_date(),
        sport: Sport::Strength,
        duration_s: 3600.0,
        power_w: None,
        hr_bpm: None,
        speed_mps: None,
        rpe: Some(8.0),
        strength_sets: vec![
            StrengthSetInput {
                exercise: "Back Squat".into(),
                is_lower_body: true,
                reps: 5,
                load_kg: 120.0,
                rpe: Some(8.5),
                rir: None,
                warmup: false,
            },
            StrengthSetInput {
                exercise: "Bench Press".into(),
                is_lower_body: false,
                reps: 6,
                load_kg: 80.0,
                rpe: None,
                rir: Some(2.0),
                warmup: false,
            },
        ],
        thresholds: th,
    };
    let lv_lift = model.compute_load(&lift);
    assert!(lv_lift.leg_strength > 0.0);
    assert!(lv_lift.upper_strength > 0.0);
}

#[test]
fn durability_efforts_extract_post_2000kj_bests() {
    // 2.5 hours at 230 W (= 2070 kJ) followed by a 20-min effort at 275 W.
    let mut power = vec![230.0f32; 9000];
    power.extend(vec![275.0f32; 1200]);
    let effs = durability_efforts(&power, 280.0, 2000.0, None);
    assert_eq!(effs.len(), 3);
    assert_eq!(effs[0].0, 300);
    assert_eq!(effs[2].0, 1200);
    assert!((effs[2].1 - 275.0).abs() < 1.0);
}

#[test]
fn coupled_cp_curve_ekf_updates_cp_and_w_prime_from_3min_and_20min_tests() {
    let params = [
        StateParams::default_bike_cp(),
        StateParams::default_bike_w_prime(),
        StateParams::default_bike_pmax(),
    ];
    // Start slightly off true values (true CP=300, W'=24000, Pmax=1100).
    let mut state = CpCurveState::initial(265.0, 30.0, 18_000.0, 5000.0, 950.0, 150.0);

    let p3 = cp_curve_predict(300.0, 24_000.0, Some(1100.0), 180.0);
    let p20 = cp_curve_predict(300.0, 24_000.0, Some(1100.0), 1200.0);
    let p15s = cp_curve_predict(300.0, 24_000.0, Some(1100.0), 15.0);

    for _ in 0..3 {
        state = state.update_effort(&params, 1200.0, p20, 4.0).0;
        state = state.update_effort(&params, 180.0, p3, 6.0).0;
        state = state.update_effort(&params, 15.0, p15s, 15.0).0;
    }

    let est = state.estimate(&params);
    assert!((est.cp - 300.0).abs() < 8.0, "cp = {}", est.cp);
    assert!(
        (est.w_prime - 24_000.0).abs() < 2500.0,
        "w' = {}",
        est.w_prime
    );
    assert!((est.pmax - 1100.0).abs() < 80.0, "pmax = {}", est.pmax);
}

#[test]
fn shared_strength_state_transfers_squat_gain_to_deadlift() {
    let params = StateParams::default_strength_lower();
    let pair = SharedStrengthPair::new("Back Squat", 140.0, "Deadlift", 180.0, 0.45, 10.0);
    let (dl_before, _) = pair.predict_lift(1, &params);

    // Athlete tests Back Squat 15 kg above prediction.
    let updated = pair.update_lift(0, &params, 155.0, 2.0);
    let (sq_after, _) = updated.predict_lift(0, &params);
    let (dl_after, _) = updated.predict_lift(1, &params);

    assert!(sq_after > 148.0);
    assert!(
        dl_after > dl_before + 1.5 && dl_after < dl_before + 10.0,
        "deadlift should move modestly ({dl_before} -> {dl_after})"
    );
}

#[test]
fn fit_parameters_and_backtest_beat_baselines_for_bike_and_strength() {
    // 1. Bike CP synthetic athlete with strong fitness-fatigue signal.
    let true_bike = StateParams {
        tau1: 38.0,
        tau2: 9.0,
        k1: 0.12,
        k2: 0.24,
        process_noise_b: 0.15,
        obs_noise_sd: 2.5,
        load_weights: [1.0, 0.25, 0.0, 0.0, 0.0, 0.0],
        ..StateParams::default_bike_cp()
    };
    let (bike_hist, true_perf) = synthetic_athlete(&true_bike, 250.0, 240, 14, false, 42);

    let init_params = StateParams::default_bike_cp();
    let prior = HierarchicalPrior::from_defaults(&init_params);
    let fit = fit_parameters(&bike_hist, &init_params, 250.0, 25.0, &prior);

    // Fitted model should improve posterior over initial guess and recover reasonable gains.
    let init_eval = evaluate_likelihood(&bike_hist, &init_params, 250.0, 25.0, &prior);
    assert!(fit.neg_log_posterior <= init_eval.neg_log_posterior + 1e-6);
    assert!(fit.params.tau1 > fit.params.tau2);
    assert!(fit.params.k1 > 0.03 && fit.params.k2 > 0.05);

    // RTS smoother tracks true historical performance closely.
    let eval = evaluate_likelihood(&bike_hist, &fit.params, 250.0, 25.0, &prior);
    let smoothed = rts_smoother(&eval.steps, &fit.params, &[]);
    let smooth_mae: f64 = smoothed
        .iter()
        .zip(&true_perf)
        .skip(30)
        .map(|(st, &tp)| (st.predicted_capacity(&fit.params).0 - tp).abs())
        .sum::<f64>()
        / (true_perf.len() - 30) as f64;
    assert!(smooth_mae < 6.0, "RTS smoother MAE too high: {smooth_mae}");

    // Walk-forward backtest beats both baselines!
    let report = run_backtest("bike_cp_curve", &bike_hist, &init_params, 250.0, 25.0, 4);
    let lin = report
        .scores
        .iter()
        .find(|s| s.model_name == "linear_ff")
        .unwrap();
    let no_chg = report
        .scores
        .iter()
        .find(|s| s.model_name == "baseline_no_change")
        .unwrap();
    let ctl = report
        .scores
        .iter()
        .find(|s| s.model_name == "baseline_ctl_trend")
        .unwrap();
    assert!(
        lin.mean_log_loss < no_chg.mean_log_loss,
        "linear ({:.3}) should beat no_change ({:.3})",
        lin.mean_log_loss,
        no_chg.mean_log_loss
    );
    assert!(
        lin.mae < no_chg.mae,
        "linear MAE ({:.2}) should beat no_change MAE ({:.2})",
        lin.mae,
        no_chg.mae
    );
    assert!(
        !report.use_rules_only_fallback,
        "expected model to beat baselines (no_change {:.3}, ctl {:.3}): {}",
        no_chg.mean_log_loss, ctl.mean_log_loss, report.summary
    );

    // 2. Strength e1RM (Back Squat) synthetic athlete.
    let true_squat = StateParams {
        tau1: 32.0,
        tau2: 6.5,
        k1: 0.09,
        k2: 0.20,
        process_noise_b: 0.1,
        obs_noise_sd: 1.5,
        load_weights: [0.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        ..StateParams::default_strength_lower()
    };
    let (squat_hist, _) = synthetic_athlete(&true_squat, 120.0, 200, 14, true, 99);
    let squat_report = run_backtest(
        "e1rm_back_squat",
        &squat_hist,
        &StateParams::default_strength_lower(),
        120.0,
        15.0,
        4,
    );
    let sq_lin = squat_report
        .scores
        .iter()
        .find(|s| s.model_name == "linear_ff")
        .unwrap();
    let sq_nc = squat_report
        .scores
        .iter()
        .find(|s| s.model_name == "baseline_no_change")
        .unwrap();
    assert!(
        sq_lin.mean_log_loss < sq_nc.mean_log_loss,
        "squat linear ({:.3}) should beat no_change ({:.3})",
        sq_lin.mean_log_loss,
        sq_nc.mean_log_loss
    );
}

#[test]
fn fit_history_em_loop_converges_on_field_efforts() {
    let n_days = 90usize;
    let dates: Vec<NaiveDate> = (0..n_days)
        .map(|d| start_date() + Duration::days(d as i64))
        .collect();
    let mut sessions = Vec::new();
    let mut efforts = Vec::new();

    for (d, &dt) in dates.iter().enumerate() {
        // True CP rises from 270 to 295 over 90 days of steady training.
        let true_cp = 270.0 + 25.0 * (d as f64 / n_days as f64);
        if d % 2 == 0 {
            sessions.push(SessionInput {
                date: dt,
                sport: Sport::Bike,
                duration_s: 3600.0,
                power_w: Some(vec![(true_cp * 0.80) as f32; 3600]),
                hr_bpm: None,
                speed_mps: None,
                rpe: Some(6.5),
                strength_sets: vec![],
                thresholds: LoadThresholds::default(),
            });
        }
        if d % 15 == 10 {
            efforts.push(FieldEffort {
                date: dt,
                duration_s: 1200.0,
                power_w: cp_curve_predict(true_cp, 20_000.0, Some(1000.0), 1200.0),
                is_maximal: true,
                rpe: Some(10.0),
            });
            efforts.push(FieldEffort {
                date: dt,
                duration_s: 180.0,
                power_w: cp_curve_predict(true_cp, 20_000.0, Some(1000.0), 180.0),
                is_maximal: true,
                rpe: Some(10.0),
            });
        }
    }

    let res = fit_history(&dates, &sessions, &efforts, 255.0, 18_000.0, 950.0, 5);
    assert_eq!(res.smoothed_history.len(), n_days);
    assert!(res.rounds_run >= 2);
    // Final smoothed CP should track the rising CP trend near ~295 W.
    let first_cp = res.smoothed_history.first().unwrap().cp;
    let last_cp = res.smoothed_history.last().unwrap().cp;
    assert!(
        last_cp > first_cp + 10.0,
        "expected rising CP: {first_cp} -> {last_cp}"
    );
    assert!((last_cp - 295.0).abs() < 12.0, "last_cp = {last_cp}");
}

#[test]
fn busso_variable_fatigue_and_elastic_net_response_models_work() {
    let params = StateParams::default_bike_cp();
    let (hist, _) = synthetic_athlete(&params, 260.0, 120, 10, false, 7);

    let busso = BussoVariableFatigueModel::new(params.clone(), 260.0, 20.0, 0.002, 10.0);
    let lin = LinearResponseModel::new(params, 260.0, 20.0);

    // Under a heavy 5-day overload block, Busso predicts more fatigue drop than pure linear.
    let heavy = vec![
        LoadVector {
            aerobic: 140.0,
            ..LoadVector::zero()
        };
        5
    ];
    let (p_busso, _) = busso.predict(&hist, &heavy, 4);
    let (p_lin, _) = lin.predict(&hist, &heavy, 4);
    assert!(
        p_busso < p_lin,
        "Busso ({p_busso:.2}) should penalise heavy overload more than linear ({p_lin:.2})"
    );
    let view = busso.linearised_view(&hist, &heavy, 4);
    assert_eq!(view.day_channel_weights.len(), 5);

    // Elastic net fits and predicts finite values + linearised view.
    let enet = ElasticNetResponseModel::fit(&hist, 0.5, 0.5);
    let (p_enet, sd_enet) = enet.predict(&hist, &heavy, 4);
    assert!(p_enet.is_finite() && sd_enet > 0.0);
    let enet_view = enet.linearised_view(&hist, &heavy, 4);
    assert_eq!(enet_view.day_channel_weights.len(), 5);
}
