//! Performance budgets from the plan. They are slow, so they are ignored by
//! default; run them in release mode:
//!
//! ```sh
//! cargo test --release -p harrier-query --test perf -- --ignored --nocapture
//! ```

use std::time::{Duration, Instant};

use chrono::{Days, NaiveDate, TimeZone, Utc};
use harrier_core::{Channel, Sport};
use harrier_metrics::pmc::{Lens, PmcConstants};
use harrier_query::request::{DataRequest, RequestEnvelope, XAxis};
use harrier_service::{DuplicatePolicy, Library};

/// A synthetic GPX ride of `seconds` at 1 Hz starting `day` days after
/// 2020-01-01, so each file has a unique start and hash.
fn gpx(day: u64, seconds: usize) -> String {
    let start = Utc.with_ymd_and_hms(2020, 1, 1, 7, 0, 0).unwrap() + Days::new(day);
    let mut s = String::from(
        r#"<?xml version="1.0"?><gpx version="1.1" xmlns:gpxtpx="http://www.garmin.com/xmlschemas/TrackPointExtension/v1"><trk><type>cycling</type><trkseg>"#,
    );
    for i in 0..seconds {
        let t = start + chrono::Duration::seconds(i as i64);
        let lat = 47.0 + (i as f64) * 0.00008;
        let hr = 120 + (i % 40);
        let power = 150 + (i % 100);
        s.push_str(&format!(
            r#"<trkpt lat="{lat:.6}" lon="8.0"><ele>{:.1}</ele><time>{}</time><extensions><power>{power}</power><gpxtpx:TrackPointExtension><gpxtpx:hr>{hr}</gpxtpx:hr></gpxtpx:TrackPointExtension></extensions></trkpt>"#,
            400.0 + (i as f64 * 0.01).sin() * 50.0,
            t.format("%Y-%m-%dT%H:%M:%SZ")
        ));
    }
    s.push_str("</trkseg></trk></gpx>");
    s
}

fn report(what: &str, took: Duration, budget: Duration) {
    println!("{what}: {took:.2?} (budget {budget:?})");
    assert!(
        took <= budget,
        "{what} took {took:?}, over the {budget:?} budget"
    );
}

#[test]
#[ignore = "performance budget"]
fn bulk_import_of_1000_files() {
    let dir = tempfile::tempdir().unwrap();
    let lib = Library::open(dir.path()).unwrap();
    let files: Vec<String> = (0..1000).map(|d| gpx(d, 3600)).collect();
    let t = Instant::now();
    for f in &files {
        lib.import_bytes(f.as_bytes(), None, DuplicatePolicy::Ask)
            .unwrap();
    }
    lib.recompute_stale(&mut |_, _| {}).unwrap();
    report(
        "import and compute 1000 one-hour files",
        t.elapsed(),
        Duration::from_secs(300),
    );
}

#[test]
#[ignore = "performance budget"]
fn opening_a_six_hour_ride() {
    let dir = tempfile::tempdir().unwrap();
    let lib = Library::open(dir.path()).unwrap();
    lib.import_bytes(gpx(0, 6 * 3600).as_bytes(), None, DuplicatePolicy::Ask)
        .unwrap();
    let id = lib.list_activities(&Default::default()).unwrap()[0].id;
    let t = Instant::now();
    let req = RequestEnvelope {
        schema: 1,
        id: "plots".into(),
        request: DataRequest::Streams {
            activity: id,
            channels: [Channel::Hr, Channel::Power, Channel::Speed, Channel::Alt]
                .map(Into::into)
                .to_vec(),
            x_axis: XAxis::Time,
            window: None,
            max_points: Some(3000),
            units: Default::default(),
            processing: Default::default(),
            edits: Default::default(),
        },
    };
    let bytes = harrier_query::binary::encode(harrier_query::resolve_all(&lib, &[req]));
    assert!(bytes.len() > 1000);
    report(
        "streams for a 6-hour ride's plots",
        t.elapsed(),
        Duration::from_millis(300),
    );
}

#[test]
#[ignore = "performance budget"]
fn pmc_over_five_years() {
    let dir = tempfile::tempdir().unwrap();
    let lib = Library::open(dir.path()).unwrap();
    {
        let conn = lib.conn();
        let start = Utc.with_ymd_and_hms(2020, 1, 1, 7, 0, 0).unwrap();
        for day in 0..(5 * 365) {
            let a = harrier_core::NewActivity {
                athlete_id: 1,
                start_utc: start + Days::new(day),
                tz_offset_s: 0,
                sport: Sport::Bike,
                sub_sport: None,
                custom_sport: None,
                name: "ride".into(),
                duration_s: 3600.0,
                moving_s: 3600.0,
                distance_m: None,
                ascent_m: None,
                device: None,
                format: harrier_core::SourceFormat::Manual,
                file_hash: None,
                source_path: None,
                rpe: None,
                weight_kg: None,
                workout_zone: None,
                workout_code: None,
                keywords: Vec::new(),
                places: Vec::new(),
                notes_md: String::new(),
                manual: true,
                is_test: false,
                edited_fields: Vec::new(),
            };
            let id = harrier_store::activities::insert(&conn, &a).unwrap();
            harrier_store::metrics::save(
                &conn,
                id,
                &[("load".into(), 60.0 + (day % 7) as f64 * 10.0, 1)],
                "x",
            )
            .unwrap();
        }
    }
    let lens = Lens::builtin("combined", 1.0).unwrap();
    let from = NaiveDate::from_ymd_opt(2020, 1, 1).unwrap();
    let to = NaiveDate::from_ymd_opt(2024, 12, 31).unwrap();
    let t = Instant::now();
    let points = lib.pmc(&lens, from, to, PmcConstants::default()).unwrap();
    assert_eq!(points.len(), 1827);
    report(
        "PMC over five years",
        t.elapsed(),
        Duration::from_millis(250),
    );
}
