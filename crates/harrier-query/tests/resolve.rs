use chrono::NaiveDate;
use harrier_core::{BodyMetric, Channel, Sport};
use harrier_query::request::*;
use harrier_query::{range_stats, resolve_all};
use harrier_service::{DuplicatePolicy, Library};

const RIDE: &str = "20260201-110758-activity_21769983496.fit";

fn library() -> (tempfile::TempDir, Library, i64) {
    let dir = tempfile::tempdir().unwrap();
    let lib = Library::open(dir.path()).unwrap();
    let fixtures = harrier_fixtures::path("activities");
    for f in harrier_service::import::collect_files(&[fixtures]).unwrap() {
        lib.import_file(&f, DuplicatePolicy::Ask);
    }
    lib.upsert_body_metric(&BodyMetric {
        id: None,
        date: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
        time: None,
        kind: "weight".into(),
        value: 80.0,
        unit: "kg".into(),
        source: "manual".into(),
    })
    .unwrap();
    lib.recompute_stale(&mut |_, _| {}).unwrap();
    let ride = lib
        .list_activities(&Default::default())
        .unwrap()
        .into_iter()
        .find(|a| {
            a.fields
                .source_path
                .as_deref()
                .is_some_and(|p| p.ends_with(RIDE))
        })
        .unwrap()
        .id;
    (dir, lib, ride)
}

fn one(lib: &Library, json: serde_json::Value) -> DataResult {
    let env: RequestEnvelope =
        serde_json::from_value(serde_json::json!({ "id": "x", "request": json })).unwrap();
    resolve_all(lib, &[env]).pop().unwrap().result
}

#[test]
fn resolves_the_request_vocabulary() {
    harrier_fixtures::require!("activities");
    let (_dir, lib, ride) = library();

    // Streams: downsampled with gap markers, on a distance axis.
    let DataResult::Streams {
        series,
        length,
        x_axis,
    } = one(
        &lib,
        serde_json::json!({"kind": "streams", "activity": ride, "channels": ["hr", "speed"], "x_axis": "distance", "max_points": 500}),
    )
    else {
        panic!()
    };
    assert_eq!(x_axis, XAxis::Distance);
    assert_eq!(length, 15604);
    assert!(series[0].x.len() <= 520, "{}", series[0].x.len());
    assert!(
        series[0].y.iter().any(|v| v.is_nan()),
        "pauses show as gaps"
    );
    assert!(series[0].x.windows(2).all(|w| w[0] <= w[1]));

    // A time window returns only samples inside it.
    let DataResult::Streams { series, .. } = one(
        &lib,
        serde_json::json!({"kind": "streams", "activity": ride, "channels": ["hr"], "window": [100.0, 200.0]}),
    ) else {
        panic!()
    };
    assert!(series[0].x.iter().all(|x| (100.0..=200.0).contains(x)));

    // Fields come by key, beside channels, with their units; the activity
    // lists what it has.
    let DataResult::StreamInfo { channels, fields } = one(
        &lib,
        serde_json::json!({"kind": "stream-info", "activity": ride}),
    ) else {
        panic!()
    };
    assert!(channels.contains(&Channel::Hr));
    let field = fields
        .iter()
        .find(|f| f.key == "enhanced_respiration_rate")
        .unwrap();
    assert_eq!(field.unit, "Breaths/min");
    let DataResult::Streams { series, .. } = one(
        &lib,
        serde_json::json!({"kind": "streams", "activity": ride, "channels": ["hr", "enhanced_respiration_rate", "nothing"]}),
    ) else {
        panic!()
    };
    assert_eq!(series.len(), 2);
    assert_eq!(
        (&series[0].channel, &series[0].unit),
        (&Channel::Hr.into(), &None)
    );
    assert_eq!(series[1].unit.as_deref(), Some("Breaths/min"));
    assert!(series[1].y.iter().any(|v| v.is_finite()));

    let DataResult::MetricSeries { points, .. } = one(
        &lib,
        serde_json::json!({"kind": "metric-series", "metric": "duration", "aggregation": "month"}),
    ) else {
        panic!()
    };
    assert_eq!(points.len(), 3);
    assert_eq!(points[0].date, NaiveDate::from_ymd_opt(2024, 9, 1).unwrap());

    let DataResult::Pmc {
        points,
        lens,
        load_model,
    } = one(
        &lib,
        serde_json::json!({"kind": "pmc", "lens": "combined", "from": "2026-01-25", "to": "2026-02-07"}),
    )
    else {
        panic!()
    };
    assert_eq!((lens.as_str(), points.len()), ("combined", 14));
    assert_eq!(load_model, harrier_metrics::pmc::LoadModel::Coggan);

    let DataResult::Pmc { load_model, .. } = one(
        &lib,
        serde_json::json!({"kind": "pmc", "lens": "bike", "from": "2026-01-25", "to": "2026-02-07", "load_model": "trimp_raw"}),
    ) else {
        panic!()
    };
    assert_eq!(load_model, harrier_metrics::pmc::LoadModel::TrimpRaw);

    let DataResult::MeanMax { curve } = one(
        &lib,
        serde_json::json!({"kind": "mean-max", "channel": "hr", "scope": {"type": "activity", "activity": ride}}),
    ) else {
        panic!()
    };
    assert_eq!(curve.values[0], Some(191.0));

    let DataResult::BodyMetrics { points } = one(
        &lib,
        serde_json::json!({"kind": "body-metrics", "kinds": ["weight"], "smoothing_days": 7}),
    ) else {
        panic!()
    };
    assert_eq!(points[0].smoothed, Some(80.0));

    let DataResult::Activities { rows } = one(
        &lib,
        serde_json::json!({"kind": "activities", "filter": {"sports": ["bike"], "text": null, "from": null, "to": null, "limit": null, "offset": null}, "metrics": ["weight"]}),
    ) else {
        panic!()
    };
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].metrics.len(), 1);
    assert_eq!(rows[0].metrics["weight"], 80.0);

    let DataResult::Route { route } =
        one(&lib, serde_json::json!({"kind": "route", "activity": ride}))
    else {
        panic!()
    };
    assert!(!route.coordinates.is_empty());

    let seg = lib.create_segment(ride, 3600.0, 4200.0, "Climb").unwrap();
    lib.rematch_segment(seg.id, &mut |_, _| {}).unwrap();
    let DataResult::ActivityEfforts { efforts } = one(
        &lib,
        serde_json::json!({"kind": "activity-efforts", "activity": ride}),
    ) else {
        panic!()
    };
    assert_eq!(efforts.len(), 1);
    assert_eq!(efforts[0].segment_name.as_deref(), Some("Climb"));
    let DataResult::Segment { segment } = one(
        &lib,
        serde_json::json!({"kind": "segment", "segment": seg.id}),
    ) else {
        panic!()
    };
    assert_eq!((segment.name.as_str(), segment.effort_count), ("Climb", 1));

    // Bad requests fail alone.
    assert!(matches!(
        one(
            &lib,
            serde_json::json!({"kind": "pmc", "lens": "swim", "from": "2026-01-01", "to": "2026-01-02"})
        ),
        DataResult::Error { .. }
    ));
}

/// The weight chart's trend line: scale and trend weights in one request.
#[test]
fn scale_and_trend_weights_come_together() {
    use harrier_service::food_tracker::TREND_KIND;
    let dir = tempfile::tempdir().unwrap();
    let lib = Library::open(dir.path()).unwrap();
    let metric = |kind: &str, kg| BodyMetric {
        id: None,
        date: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
        time: None,
        kind: kind.into(),
        value: kg,
        unit: "kg".into(),
        source: "food tracker".into(),
    };
    lib.upsert_body_metric(&metric("weight", 80.0)).unwrap();
    lib.upsert_body_metric(&metric(TREND_KIND, 79.5)).unwrap();
    let DataResult::BodyMetrics { points } = one(
        &lib,
        serde_json::json!({"kind": "body-metrics", "kinds": ["weight", TREND_KIND]}),
    ) else {
        panic!()
    };
    let mut got: Vec<(String, f64, Option<f64>)> = points
        .into_iter()
        .map(|p| (p.kind, p.value, p.smoothed))
        .collect();
    got.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(
        got,
        vec![
            (TREND_KIND.to_string(), 79.5, None),
            ("weight".to_string(), 80.0, None)
        ]
    );
}

#[test]
fn streams_can_preview_processing_rules_and_draft_edits() {
    use harrier_metrics::processing::{ProcessingOptions, ProcessingParams};
    use harrier_metrics::smoothing::{SmoothMethod, Smoothing};
    use harrier_service::edits::{EditCell, EditOp, EditsView};
    use harrier_service::processing::StreamProcessing;
    harrier_fixtures::require!("activities");
    let (_dir, lib, ride) = library();
    let hr_with = |processing: StreamProcessing, edits: EditsView| {
        let req = DataRequest::Streams {
            activity: ride,
            channels: vec![Channel::Hr.into()],
            x_axis: XAxis::Time,
            window: Some([600.0, 900.0]),
            max_points: Some(100_000),
            units: PowerUnits::Watts,
            processing,
            edits,
        };
        let res = resolve_all(
            &lib,
            &[RequestEnvelope {
                schema: 1,
                id: "s".into(),
                request: req,
            }],
        );
        let DataResult::Streams { series, .. } = &res[0].result else {
            panic!("{:?}", res[0].result)
        };
        series[0].y.clone()
    };
    let hr = |processing| hr_with(processing, EditsView::Saved);
    let trial = ProcessingOptions {
        global: ProcessingParams {
            smoothing: Some(Smoothing {
                method: SmoothMethod::Mean,
                window_s: 61,
            }),
            ..Default::default()
        },
        ..Default::default()
    };
    let raw = hr(StreamProcessing::Unprocessed);
    assert_eq!(hr(StreamProcessing::Processed), raw, "no rules set");
    let smooth = hr(StreamProcessing::Trial { options: trial });
    assert_eq!(smooth.len(), raw.len());
    assert_ne!(smooth, raw);

    // The editor's page shows its draft before it is saved.
    let cell = EditCell {
        value: Some(222.0),
        edited: true,
    };
    lib.edit_draft(
        ride,
        &[EditOp::Write {
            stream: Channel::Hr.into(),
            start: 700,
            cells: vec![cell],
        }],
    )
    .unwrap();
    assert_eq!(
        hr_with(StreamProcessing::Unprocessed, EditsView::Draft)[100],
        222.0
    );
    assert_eq!(hr(StreamProcessing::Unprocessed), raw);
}

#[test]
fn watts_per_kg_and_range_stats() {
    harrier_fixtures::require!("activities");
    let (_dir, lib, ride) = library();
    let req = DataRequest::Streams {
        activity: ride,
        channels: vec![Channel::Hr.into()],
        x_axis: XAxis::Time,
        window: Some([0.0, 10.0]),
        max_points: None,
        units: PowerUnits::WattsPerKg,
        processing: Default::default(),
        edits: Default::default(),
    };
    let res = resolve_all(
        &lib,
        &[RequestEnvelope {
            schema: 1,
            id: "s".into(),
            request: req,
        }],
    );
    assert!(matches!(res[0].result, DataResult::Streams { .. }));

    let stats = range_stats(&lib, ride, 3600.0, 4200.0).unwrap();
    assert_eq!(stats.duration_s, 600.0);
    assert!(stats.distance_m.unwrap() > 500.0);
    let hr = stats
        .channels
        .iter()
        .find(|c| c.channel == Some(Channel::Hr))
        .unwrap();
    assert!(hr.avg.unwrap() > 60.0 && hr.max.unwrap() >= hr.avg.unwrap());
    assert!(lib.activity(ride).unwrap().fields.sport == Sport::Bike);
}
