use chrono::{Duration, NaiveDate};
use harrier_model::capacity::StateParams;
use harrier_model::library::LoadVector;
use harrier_model::plan::{PlanProblem, TestScheduleRule, solve_milp, verify_plan};
use harrier_model::readiness::{
    BaselineConfig, HealthTag, HealthTagKind, ReadinessBand, ReadinessReading,
    build_readiness_overrides, compute_readiness_series, learn_readiness_weight,
    parse_day_note_tag,
};
use harrier_model::response::{CapacityObservation, DailyHistory, ObservationKind};

fn day0() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 1, 1).unwrap()
}

#[test]
fn readiness_requires_4_weeks_baseline_then_fires_strained_rule_on_right_days() {
    let cfg = BaselineConfig::default();
    let mut readings = Vec::new();
    // 32 days of normal baseline: RMSSD oscillates 68..76 ms, RHR 49..51 bpm.
    for d in 0..32 {
        let rmssd = 72.0 + if d % 2 == 0 { 3.5 } else { -3.5 };
        let rhr = 50.0 + if d % 2 == 0 { 0.8 } else { -0.8 };
        readings.push(ReadinessReading {
            date: day0() + Duration::days(d),
            hrv_rmssd: Some(rmssd),
            ln_rmssd: None,
            resting_hr: Some(rhr),
            sleep_h: Some(7.5),
        });
    }
    // Days 32..36: athlete becomes strained — HRV drops to 50 ms, RHR jumps to 57 bpm.
    for d in 32..37 {
        readings.push(ReadinessReading {
            date: day0() + Duration::days(d),
            hrv_rmssd: Some(50.0),
            ln_rmssd: None,
            resting_hr: Some(57.0),
            sleep_h: Some(5.5),
        });
    }

    let series = compute_readiness_series(&readings, &cfg);
    // First 20 days: insufficient data -> rules inactive.
    assert!(!series[15].active);
    assert_eq!(series[15].band, ReadinessBand::InsufficientData);

    // Day 30: active and Normal.
    assert!(series[30].active);
    assert_eq!(series[30].band, ReadinessBand::Normal);

    // By day 35-36 (after >= 2 days of 7-day HRV below SWC and RHR above SWC): Strained!
    let last = series.last().unwrap();
    assert_eq!(last.band, ReadinessBand::Strained);
    assert!(last.hrv_below_streak >= 2);
    assert!(last.rhr_above_swc);

    // Feed into planner on tomorrow: must restrict tomorrow to easy aerobic or rest and defer test.
    let tomorrow = last.date + Duration::days(1);
    let overrides = build_readiness_overrides(tomorrow, 7, Some(last), &[]);
    assert_eq!(overrides.len(), 1);
    assert!(overrides[0].easy_aerobic_or_rest_only);
    assert!(overrides[0].block_tests);

    let mut prob = PlanProblem::default_for(tomorrow);
    prob.horizon_days = 7;
    prob.readiness_overrides = overrides;
    prob.test_schedules.push(TestScheduleRule {
        capacity: "bike_cp_curve".into(),
        spacing_days_min: 28,
        spacing_days_max: 42,
        preferred_weekday: None,
        max_sd: None,
        last_test_date: Some(tomorrow - Duration::days(30)),
        current_sd: None,
    });
    let plan = solve_milp(&prob).unwrap();
    verify_plan(&prob, &plan).unwrap();

    // Tomorrow is easy aerobic or rest, NOT a test; test moved to a later day in window!
    let d0_tpl = prob
        .templates
        .iter()
        .find(|t| t.id == plan.days[0].template_id)
        .unwrap();
    assert!(d0_tpl.is_easy_aerobic_or_rest());
    assert!(!plan.days[0].is_test);
    assert!(plan.days[1..].iter().any(|d| d.is_test));
}

#[test]
fn illness_rest_and_two_day_easy_ramp_and_injury_block_work() {
    assert_eq!(parse_day_note_tag("illness"), Some(HealthTagKind::Illness));
    assert_eq!(
        parse_day_note_tag("injury:knee"),
        Some(HealthTagKind::Injury {
            body_area: "knee".into()
        })
    );

    let today = day0() + Duration::days(10);
    let tomorrow = today + Duration::days(1);

    // Case A: Illness active today (not cleared) -> tomorrow forced rest.
    let tags_active = vec![HealthTag {
        date: today,
        tag: HealthTagKind::Illness,
        cleared: false,
    }];
    let ov_active = build_readiness_overrides(tomorrow, 5, None, &tags_active);
    assert!(ov_active[0].force_rest);

    // Case B: Illness cleared today -> tomorrow (day 1) and day+1 (day 2) get 2 easy days, day 3 normal!
    let tags_cleared = vec![
        HealthTag {
            date: today - Duration::days(1),
            tag: HealthTagKind::Illness,
            cleared: false,
        },
        HealthTag {
            date: today,
            tag: HealthTagKind::Illness,
            cleared: true,
        },
    ];
    let ov_cleared = build_readiness_overrides(tomorrow, 5, None, &tags_cleared);
    assert!(!ov_cleared[0].force_rest);
    assert!(ov_cleared[0].no_hard_sessions);
    assert!(ov_cleared[0].block_tests);

    // Case C: Knee injury -> planner avoids knee-loading templates on tomorrow.
    let tags_injury = vec![HealthTag {
        date: today,
        tag: HealthTagKind::Injury {
            body_area: "knee".into(),
        },
        cleared: false,
    }];
    let ov_inj = build_readiness_overrides(tomorrow, 7, None, &tags_injury);
    let mut prob = PlanProblem::default_for(tomorrow);
    prob.horizon_days = 7;
    prob.readiness_overrides = ov_inj;
    let plan = solve_milp(&prob).unwrap();
    verify_plan(&prob, &plan).unwrap();
    for day in &plan.days {
        let tpl = prob
            .templates
            .iter()
            .find(|t| t.id == day.template_id)
            .unwrap();
        assert!(
            !tpl.loads_body_area("knee"),
            "template {} loads knee during active knee injury",
            tpl.name
        );
    }
}

#[test]
fn learned_readiness_weight_shrinks_when_uninformative_and_is_positive_when_predictive() {
    let mut params = StateParams::default_bike_cp();
    params.process_noise_a = 40.0; // allow unobserved fatigue fluctuations that HRV can track
    params.k1 = 0.08;
    params.k2 = 0.25;
    params.obs_noise_sd = 3.0;

    // 1. Uninformative HRV (sign-flipped / uncorrelated noise) -> weight shrinks to 0.
    let mut hist_noise = Vec::new();
    let mut f = 0.0;
    let mut a = 0.0;
    for d in 0..120 {
        let dt = day0() + Duration::days(d);
        let w = if d % 7 == 6 { 0.0 } else { 80.0 };
        f = params.decay_f() * f + w;
        a = params.decay_a() * a + w;
        let true_cap = 270.0 + params.k1 * f - params.k2 * a;
        let obs = if d >= 10 && d % 10 == 5 {
            vec![CapacityObservation {
                date: dt,
                value: true_cap,
                kind: ObservationKind::Exact,
                rpe: Some(10.0),
                rir: None,
                noise_sd: Some(3.0),
                device_id: None,
                duration_s: None,
            }]
        } else {
            vec![]
        };
        // Zero-mean uninformative HRV noise uncorrelated with test performance.
        let fake_z = if d % 2 == 0 { 2.5 } else { -2.5 };
        hist_noise.push(DailyHistory {
            date: dt,
            load: LoadVector {
                aerobic: w,
                ..LoadVector::zero()
            },
            observations: obs,
            readiness_fatigue_z: Some(fake_z),
        });
    }
    let fit_noise = learn_readiness_weight(&hist_noise, &params, 270.0, 15.0);
    assert!(
        fit_noise.weight <= 0.002,
        "uninformative HRV should shrink weight near 0, got {}",
        fit_noise.weight
    );

    // 2. Informative HRV tracking hidden life-stress fatigue shocks -> positive learned weight!
    let mut hist_signal = Vec::new();
    let mut f = 0.0;
    let mut a = 0.0;
    for d in 0..120 {
        let dt = day0() + Duration::days(d);
        let w = if d % 7 == 6 { 0.0 } else { 80.0 };
        // Hidden extra fatigue shock every 20-day block (e.g. poor sleep / work stress).
        let hidden_fatigue = if (d / 10) % 2 == 1 { 120.0 } else { -60.0 };
        f = params.decay_f() * f + w;
        a = params.decay_a() * a + w;
        let true_a = a + hidden_fatigue;
        let true_cap = 270.0 + params.k1 * f - params.k2 * true_a;
        let obs = if d >= 10 && d % 10 == 5 {
            vec![CapacityObservation {
                date: dt,
                value: true_cap,
                kind: ObservationKind::Exact,
                rpe: Some(10.0),
                rir: None,
                noise_sd: Some(3.0),
                device_id: None,
                duration_s: None,
            }]
        } else {
            vec![]
        };
        // HRV z-score directly reflects true_a deviation!
        let signal_z = 0.015 * hidden_fatigue;
        hist_signal.push(DailyHistory {
            date: dt,
            load: LoadVector {
                aerobic: w,
                ..LoadVector::zero()
            },
            observations: obs,
            readiness_fatigue_z: Some(signal_z),
        });
    }
    let fit_signal = learn_readiness_weight(&hist_signal, &params, 270.0, 15.0);
    assert!(
        fit_signal.weight > 0.0 && fit_signal.improved,
        "predictive HRV should learn positive weight and improve NLL: {:?}",
        fit_signal
    );
}
