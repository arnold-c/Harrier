use std::sync::Arc;

use chrono::{Duration, NaiveDate, Weekday};
use harrier_core::{BodyMetric, Sport};
use harrier_model::epochs::EpochStatus;
use harrier_model::plan::{AvailabilityDay, AvailabilityOverride, TestScheduleRule};
use harrier_model::response::ObservationKind;
use harrier_query::{DataRequest, DataResult, RequestEnvelope, resolve_all};
use harrier_service::jobs::{Job, JobProgress, Jobs, ProgressSink};
use harrier_service::{DuplicatePolicy, Library};
use harrier_store::planner::{GoalRow, save_observation};
use std::sync::Mutex;

#[derive(Default)]
struct Collect(Mutex<Vec<JobProgress>>);
impl ProgressSink for Collect {
    fn progress(&self, p: JobProgress) {
        self.0.lock().unwrap().push(p);
    }
}

#[test]
fn end_to_end_planner_with_real_fit_fixtures_and_data_requests() {
    harrier_fixtures::require!("activities");
    let dir = tempfile::tempdir().unwrap();
    let lib = Arc::new(Library::open(dir.path()).unwrap());

    // 1. Import the 3 real FIT fixtures in `activities/`.
    let fixtures = harrier_fixtures::path("activities");
    for entry in std::fs::read_dir(&fixtures).unwrap() {
        let p = entry.unwrap().path();
        if p.extension().and_then(|e| e.to_str()) == Some("fit") {
            let reports = lib.import_file(&p, DuplicatePolicy::Skip);
            assert!(!reports.is_empty());
        }
    }
    lib.recompute_stale(&mut |_, _| {}).unwrap();
    assert_eq!(lib.list_activities(&Default::default()).unwrap().len(), 3);

    // 2. Seed 30 days of morning HRV & RHR body metrics so readiness activates.
    let today = NaiveDate::from_ymd_opt(2026, 2, 15).unwrap();
    for d in 0..32 {
        let dt = today - Duration::days(32 - d);
        let rmssd = if d < 28 { 70.0 + (d % 3) as f64 } else { 71.0 };
        lib.upsert_body_metric(&BodyMetric {
            id: None,
            date: dt,
            time: None,
            kind: "hrv".into(),
            value: rmssd,
            unit: "ms".into(),
            source: "test".into(),
        })
        .unwrap();
        lib.upsert_body_metric(&BodyMetric {
            id: None,
            date: dt,
            time: None,
            kind: "resting_hr".into(),
            value: 51.0,
            unit: "bpm".into(),
            source: "test".into(),
        })
        .unwrap();
    }

    // 3. Configure availability (Mon pinned run, Fri unavailable), override, test schedule, and goal.
    let mut avail = lib.availability_get().unwrap().days;
    assert_eq!(avail.len(), 7);
    for a in &mut avail {
        if a.weekday == Weekday::Mon {
            a.pinned_sport = Some(Sport::Run);
        }
        if a.weekday == Weekday::Fri {
            a.available = false;
            a.max_minutes = 0;
        }
    }
    lib.availability_set_pattern(&avail).unwrap();
    lib.availability_add_override(&AvailabilityOverride {
        date: today + Duration::days(3),
        available: false,
        max_minutes: 0,
    })
    .unwrap();
    lib.test_schedule_set(&TestScheduleRule {
        capacity: "bike_cp_curve".into(),
        spacing_days_min: 28,
        spacing_days_max: 42,
        preferred_weekday: Some(Weekday::Wed),
        max_sd: Some(15.0),
        last_test_date: None,
        current_sd: None,
    })
    .unwrap();
    let goals = lib
        .goals_upsert(&GoalRow {
            id: 0,
            event_id: None,
            date: Some(today + Duration::days(35)),
            capacity: "bike_cp_curve".into(),
            target_value: Some(300.0),
            weight: 1.0,
        })
        .unwrap();
    assert_eq!(goals.len(), 1);

    // 4. Add a handful of historical test observations so refit + backtest have data.
    {
        let conn = lib.conn();
        for (i, val) in [272.0, 276.0, 279.0, 281.0, 285.0, 288.0]
            .into_iter()
            .enumerate()
        {
            save_observation(
                &conn,
                lib.athlete(),
                "bike_cp_curve",
                None,
                today - Duration::days(150 - (i as i64) * 25),
                val,
                ObservationKind::Exact,
                Some(10.0),
                None,
                Some(4.0),
            )
            .unwrap();
        }
    }

    // 5. Run model_refit, backtest_run, plan_today, and plan_swap_day.
    let refits = lib.model_refit(Some("bike_cp_curve")).unwrap();
    assert_eq!(refits.len(), 1);
    assert!(refits[0].n_observations >= 6);

    let bt = lib
        .backtest_run(
            "bike_cp_curve",
            Some(today - Duration::days(180)),
            Some(today),
        )
        .unwrap();
    assert!(!bt.scores.is_empty());

    let today_plan = lib.plan_today(today).unwrap();
    assert_eq!(today_plan.plan.days.len(), 14);
    assert!(today_plan.session.is_some());
    // Override day (today + 3) must be Rest.
    assert_eq!(today_plan.plan.days[3].template_id, "rest");

    let swapped = lib
        .plan_swap_day(today + Duration::days(1), "z2_ride".into())
        .unwrap();
    assert_eq!(swapped.days[1].template_id, "z2_ride");

    // 6. Query via DataRequest::CapacityForecast and DataRequest::Plan.
    let reqs = vec![
        RequestEnvelope {
            schema: 1,
            id: "cap".into(),
            request: DataRequest::CapacityForecast {
                capacity: "bike_cp_curve".into(),
                from: Some(today - Duration::days(180)),
                to: Some(today + Duration::days(14)),
                include_planned: true,
            },
        },
        RequestEnvelope {
            schema: 1,
            id: "plan".into(),
            request: DataRequest::Plan {
                from: today,
                to: today + Duration::days(13),
            },
        },
    ];
    let results = resolve_all(&lib, &reqs);
    assert_eq!(results.len(), 2);
    match &results[0].result {
        DataResult::CapacityForecast { series } => {
            assert_eq!(series.capacity, "bike_cp_curve");
            assert!(!series.points.is_empty());
            assert!(series.points.iter().any(|p| p.is_forecast));
            assert_eq!(series.goals.len(), 1);
        }
        other => panic!("expected CapacityForecast, got {other:?}"),
    }
    match &results[1].result {
        DataResult::Plan { days } => {
            assert_eq!(days.len(), 14);
            assert_eq!(days[1].template_id.as_deref(), Some("z2_ride"));
        }
        other => panic!("expected Plan, got {other:?}"),
    }

    // 7. Submit background PlanSolve and ModelRefit jobs and confirm completion.
    let sink = Arc::new(Collect::default());
    let jobs = Jobs::start(lib.clone(), sink.clone());
    let j1 = jobs.submit_for(
        lib.athlete(),
        Job::PlanSolve {
            horizon_start: today,
            horizon_days: Some(14),
            fixed_days: vec![],
        },
    );
    let j2 = jobs.submit_for(
        lib.athlete(),
        Job::ModelRefit {
            capacity: Some("bike_cp_curve".into()),
        },
    );
    drop(jobs);
    let evs = sink.0.lock().unwrap();
    assert!(
        evs.iter()
            .any(|e| e.job_id == j1 && e.finished && e.error.is_none())
    );
    assert!(
        evs.iter()
            .any(|e| e.job_id == j2 && e.finished && e.error.is_none())
    );

    // 8. Exercise epoch_set_status & availability_delete_override cleanly.
    lib.epoch_set_status(999, EpochStatus::Confirmed).unwrap();
    let av_after = lib
        .availability_delete_override(today + Duration::days(3))
        .unwrap();
    assert!(av_after.overrides.is_empty());

    // Suppress unused import warning on AvailabilityDay if refactored later.
    let _ = AvailabilityDay::default_week();
}
