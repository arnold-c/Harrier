//! Snapshot tests over the real files in `activities/`. A parser or
//! normaliser change shows up as a readable diff of these summaries.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use harrier_core::streams::{finite_max, finite_mean};
use harrier_import::{normalise, parse};
use serde::Serialize;

#[derive(Serialize)]
struct ChannelSummary {
    finite: usize,
    mean: Option<f64>,
    max: Option<f64>,
}

#[derive(Serialize)]
struct Summary {
    format: String,
    start_utc: String,
    tz_offset_s: i32,
    sport: String,
    sub_sport: Option<String>,
    name: String,
    device: Option<String>,
    duration_s: f64,
    moving_s: f64,
    distance_m: Option<f64>,
    ascent_m: Option<f64>,
    samples: usize,
    laps: usize,
    sets: usize,
    channels: BTreeMap<String, ChannelSummary>,
    /// Fields kept as the file named them, keyed `name (unit)`.
    fields: BTreeMap<String, ChannelSummary>,
}

fn channel_summary(v: &[f32]) -> ChannelSummary {
    ChannelSummary {
        finite: v.iter().filter(|x| x.is_finite()).count(),
        mean: finite_mean(v).map(round),
        max: finite_max(v).map(round),
    }
}

/// Position channels are left out: their means say where the athlete
/// trains, and the other channels already catch parser changes.
const PRIVATE_CHANNELS: [&str; 2] = ["lat", "lon"];

fn round(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn summarise(path: &Path) -> Vec<Summary> {
    let bytes = std::fs::read(path).unwrap();
    let (format, raws) = parse(&bytes).unwrap();
    raws.iter()
        .map(|raw| {
            let n = normalise(raw);
            let a = &n.activity;
            Summary {
                format: format!("{format:?}"),
                start_utc: a.start_utc.to_rfc3339(),
                tz_offset_s: a.tz_offset_s,
                sport: a.sport.to_string(),
                sub_sport: a.sub_sport.clone(),
                name: a.name.clone(),
                device: a.device.clone(),
                duration_s: round(a.duration_s),
                moving_s: round(a.moving_s),
                distance_m: a.distance_m.map(round),
                ascent_m: a.ascent_m.map(round),
                samples: n.streams.len(),
                laps: n.laps.len(),
                sets: n.sets.len(),
                channels: n
                    .streams
                    .channels()
                    .map(|(c, v)| (c.to_string(), v))
                    .filter(|(c, _)| !PRIVATE_CHANNELS.contains(&c.as_str()))
                    .map(|(c, v)| (c, channel_summary(v)))
                    .collect(),
                fields: n
                    .streams
                    .fields()
                    .map(|(k, f)| (format!("{k} ({})", f.unit), channel_summary(&f.values)))
                    .collect(),
            }
        })
        .collect()
}

fn activity_files() -> Vec<PathBuf> {
    let dir = harrier_fixtures::path("activities");
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|d| {
            d.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.is_file())
                .collect()
        })
        .unwrap_or_default();
    files.sort();
    files
}

#[test]
fn real_activity_files() {
    harrier_fixtures::require!("activities");
    for path in activity_files() {
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        insta::assert_yaml_snapshot!(name.clone(), summarise(&path));
    }
}
