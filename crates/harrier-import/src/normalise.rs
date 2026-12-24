//! Turns a [`RawActivity`] into 1 Hz streams and a summary row.
//!
//! Gaps longer than [`NormaliseOptions::max_gap_s`] (timer pauses,
//! dropouts) become `NaN` and a zero in the `moving` mask, never zeros in
//! the data.

use chrono::{Duration, Local, Offset, Timelike};
use harrier_core::geo::{ascent_with_hysteresis, haversine_m};
use harrier_core::{
    Channel, Lap, NewActivity, PoolSwim, RawActivity, RawField, RawSample, RawSet, Sport, Streams,
};
use serde::{Deserialize, Serialize};
use specta::Type;

/// Longest gap between samples that is interpolated across by default, in
/// seconds: GoldenCheetah's limit for filling Garmin's smart recording.
pub const DEFAULT_MAX_GAP_S: f64 = 25.0;

/// The range [`NormaliseOptions::max_gap_s`] may be set in, in seconds.
pub const MAX_GAP_RANGE_S: std::ops::RangeInclusive<f64> = 1.0..=300.0;

/// How samples become 1 Hz streams.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct NormaliseOptions {
    /// Longest gap between samples that is interpolated across, in
    /// seconds; longer gaps are left as gaps.
    pub max_gap_s: f64,
}

impl Default for NormaliseOptions {
    fn default() -> Self {
        Self {
            max_gap_s: DEFAULT_MAX_GAP_S,
        }
    }
}

impl NormaliseOptions {
    /// Why the options cannot be used, if they cannot.
    pub fn problem(&self) -> Option<String> {
        (!MAX_GAP_RANGE_S.contains(&self.max_gap_s)).then(|| {
            format!(
                "the longest gap filled must be {} to {} seconds",
                MAX_GAP_RANGE_S.start(),
                MAX_GAP_RANGE_S.end()
            )
        })
    }
}
/// Hysteresis for ascent when the file gives no total, in metres.
pub const ASCENT_HYSTERESIS_M: f64 = 3.0;

/// The result of normalising one activity.
#[derive(Debug, Clone, PartialEq)]
pub struct Normalised {
    /// Summary row; `athlete_id`, `file_hash` and `source_path` are filled in
    /// by the caller.
    pub activity: NewActivity,
    pub streams: Streams,
    pub laps: Vec<Lap>,
    pub sets: Vec<RawSet>,
    /// Shifted test intervals `(start_s, end_s)` in seconds after start.
    pub test_intervals: Vec<(f64, f64)>,
    /// What the file recorded, as [`recording`]; none for an activity not
    /// read from a file, such as a merge.
    pub recording: Option<String>,
    /// A pool swim's lengths, in seconds after the (shifted) start.
    pub pool: Option<PoolSwim>,
}

/// A hash of the activity as read, before normalising: the same for the
/// same session in any file, such as a lifting app's backup that repeats
/// its whole history each time. It changes when anything read changes.
pub fn recording(raw: &RawActivity) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    serde_json::to_writer(&mut hasher, raw).expect("a raw activity serialises");
    hex::encode(hasher.finalize())
}

/// Normalises with the default options.
pub fn normalise(raw: &RawActivity) -> Normalised {
    normalise_with(raw, &NormaliseOptions::default())
}

pub fn normalise_with(raw: &RawActivity, options: &NormaliseOptions) -> Normalised {
    let mut samples: Vec<RawSample> = raw.samples.clone();
    samples.sort_by(|a, b| a.t.total_cmp(&b.t));
    // Some files log a few samples before the session start; move the start
    // back so no sample has a negative time.
    let shift = samples.first().map_or(0.0, |s| s.t.min(0.0));
    samples.iter_mut().for_each(|s| s.t -= shift);
    let start_utc = raw.start_utc + Duration::milliseconds((shift * 1000.0) as i64);

    let mut streams = build_streams(&samples, raw.sport, options.max_gap_s);
    add_fields(&mut streams, &raw.fields, shift, options.max_gap_s);
    let len = streams.len();
    let tz_offset_s = raw.tz_offset_s.unwrap_or_else(|| {
        start_utc
            .with_timezone(&Local)
            .offset()
            .fix()
            .local_minus_utc()
    });

    let stream_distance = streams
        .get(Channel::Distance)
        .and_then(|d| d.iter().rev().find(|v| v.is_finite()).copied())
        .map(f64::from)
        .filter(|d| *d > 0.0);
    let stream_ascent = streams
        .get(Channel::Alt)
        .map(|a| ascent_with_hysteresis(a, ASCENT_HYSTERESIS_M));
    let duration_s = raw.totals.elapsed_s.unwrap_or(len as f64);
    let moving_s = if streams.has(Channel::Speed) || raw.totals.moving_s.is_none() {
        if len > 0 {
            streams.moving_seconds() as f64
        } else {
            duration_s
        }
    } else {
        raw.totals.moving_s.unwrap_or(duration_s)
    };

    let activity = NewActivity {
        athlete_id: 1,
        start_utc,
        tz_offset_s,
        sport: raw.sport,
        sub_sport: raw.sub_sport.clone(),
        custom_sport: None,
        name: raw.name.clone().unwrap_or_else(|| {
            let local = start_utc + Duration::seconds(tz_offset_s.into());
            default_name(raw.sport, local.hour())
        }),
        duration_s,
        moving_s,
        distance_m: raw
            .totals
            .distance_m
            .filter(|d| *d > 0.0)
            .or(stream_distance),
        ascent_m: raw.totals.ascent_m.or(stream_ascent),
        device: raw.device.clone(),
        format: raw.format,
        file_hash: None,
        source_path: None,
        rpe: raw.rpe,
        weight_kg: raw.weight_kg.filter(|kg| kg.is_finite() && *kg > 0.0),
        workout_zone: raw.workout_zone.filter(|z| (1..=7).contains(z)),
        workout_code: raw.workout_code.clone(),
        keywords: raw.keywords.clone(),
        // Looked up when the activity is stored; see harrier_geo::place.
        places: Vec::new(),
        notes_md: raw.notes.clone().unwrap_or_default(),
        manual: false,
        is_test: raw.is_test || !raw.test_intervals.is_empty(),
        edited_fields: Vec::new(),
    };

    let laps = raw
        .laps
        .iter()
        .enumerate()
        .map(|(i, l)| Lap {
            idx: i as u32,
            start_s: (l.start_s - shift).max(0.0),
            end_s: (l.end_s - shift).max(0.0),
            trigger: l.trigger.clone(),
        })
        .collect();

    let test_intervals = raw
        .test_intervals
        .iter()
        .filter_map(|&(a, b)| {
            let start = (a - shift).max(0.0);
            let end = (b - shift).max(0.0);
            (end > start).then_some((start, end))
        })
        .collect();

    let pool = raw.pool.clone().map(|mut p| {
        for l in &mut p.lengths {
            l.start_s -= shift;
        }
        p
    });

    Normalised {
        activity,
        streams,
        laps,
        sets: raw.sets.clone(),
        test_intervals,
        recording: Some(recording(raw)),
        pool,
    }
}

/// "Morning ride", "Evening run", ... from the local start hour.
pub fn default_name(sport: Sport, local_hour: u32) -> String {
    let part = match local_hour {
        5..=11 => "Morning",
        12..=16 => "Afternoon",
        17..=20 => "Evening",
        _ => "Night",
    };
    let noun = match sport {
        Sport::Bike => "ride",
        Sport::Run => "run",
        Sport::Swim => "swim",
        Sport::Walk => "walk",
        Sport::Hike => "hike",
        Sport::Row => "row",
        Sport::Ski => "ski",
        Sport::Strength => "lift",
        Sport::Other => "session",
    };
    format!("{part} {noun}")
}

type Points = Vec<(f64, f64)>;

fn points(
    samples: &[RawSample],
    get: impl Fn(&RawSample) -> Option<f64>,
    ok: impl Fn(f64) -> bool,
) -> Points {
    samples
        .iter()
        .filter_map(|s| get(s).filter(|v| v.is_finite() && ok(*v)).map(|v| (s.t, v)))
        .collect()
}

fn build_streams(samples: &[RawSample], sport: Sport, max_gap_s: f64) -> Streams {
    let Some(last) = samples.last() else {
        return Streams::new(0);
    };
    let len = last.t.ceil() as usize + 1;
    let max_speed = sport.max_speed_mps() * 1.5;

    let (lat_pts, lon_pts) = gps_points(samples, max_speed);
    let raw_channels: Vec<(Channel, Points)> = vec![
        (
            Channel::Hr,
            points(samples, |s| s.hr, |v| (25.0..=250.0).contains(&v)),
        ),
        (
            Channel::Power,
            points(samples, |s| s.power, |v| (0.0..=3000.0).contains(&v)),
        ),
        (
            Channel::Cadence,
            points(samples, |s| s.cadence, |v| (0.0..=300.0).contains(&v)),
        ),
        (
            Channel::Speed,
            points(samples, |s| s.speed, |v| (0.0..=max_speed).contains(&v)),
        ),
        (
            Channel::Alt,
            points(samples, |s| s.alt, |v| (-500.0..=9000.0).contains(&v)),
        ),
        (
            Channel::Temp,
            points(samples, |s| s.temp, |v| (-50.0..=70.0).contains(&v)),
        ),
        (Channel::Lat, lat_pts),
        (Channel::Lon, lon_pts),
        (
            Channel::Distance,
            points(samples, |s| s.distance, |v| v >= 0.0),
        ),
    ];

    let mut streams = Streams::new(len);
    let mut present = vec![false; len];
    for (channel, pts) in raw_channels.into_iter().filter(|(_, p)| !p.is_empty()) {
        let values = resample(&pts, len, max_gap_s);
        for (p, v) in present.iter_mut().zip(&values) {
            *p |= v.is_finite();
        }
        streams.insert(channel, values);
    }
    // Samples with only a timestamp still count as recorded time.
    for s in samples {
        if let Some(p) = present.get_mut(s.t.round() as usize) {
            *p = true;
        }
    }

    fill_distance(&mut streams);
    fill_speed(&mut streams, &present);
    fill_grade(&mut streams);
    let moving = moving_mask(&streams, &present, sport);
    streams.insert(Channel::Moving, moving);
    streams
}

/// Resamples each field like a channel. Fields outside the samples' span
/// are cut to it; a field named like a channel gets a `(file)` suffix so
/// the two stay apart.
fn add_fields(streams: &mut Streams, fields: &[RawField], shift: f64, max_gap_s: f64) {
    let len = streams.len();
    for f in fields {
        let mut pts: Points = f
            .points
            .iter()
            .map(|(t, v)| (t - shift, *v))
            .filter(|(_, v)| v.is_finite())
            .collect();
        pts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let values = resample(&pts, len, max_gap_s);
        if !values.iter().any(|v| v.is_finite()) {
            continue;
        }
        let key = match f.key.parse::<Channel>() {
            Ok(_) => format!("{} (file)", f.key),
            Err(_) => f.key.clone(),
        };
        streams.insert_field(&key, &f.unit, values);
    }
}

/// Lat/lon fixes with null-island points and jumps faster than `max_speed`
/// removed.
fn gps_points(samples: &[RawSample], max_speed: f64) -> (Points, Points) {
    let mut lat = Vec::new();
    let mut lon = Vec::new();
    let mut last: Option<(f64, f64, f64)> = None;
    for s in samples {
        let (Some(la), Some(lo)) = (s.lat, s.lon) else {
            continue;
        };
        if !(la.is_finite() && lo.is_finite()) || (la.abs() < 1e-6 && lo.abs() < 1e-6) {
            continue;
        }
        if let Some((t0, la0, lo0)) = last {
            let dt = (s.t - t0).max(1.0);
            if haversine_m(la0, lo0, la, lo) / dt > max_speed {
                continue;
            }
        }
        last = Some((s.t, la, lo));
        lat.push((s.t, la));
        lon.push((s.t, lo));
    }
    (lat, lon)
}

/// Linear interpolation onto whole seconds `0..len`, with `NaN` across gaps
/// longer than `max_gap_s`.
pub fn resample(points: &[(f64, f64)], len: usize, max_gap_s: f64) -> Vec<f32> {
    let mut out = vec![f32::NAN; len];
    let mut k = 0;
    for (i, slot) in out.iter_mut().enumerate() {
        let t = i as f64;
        while k + 1 < points.len() && points[k + 1].0 <= t {
            k += 1;
        }
        let Some(&(ta, va)) = points.get(k) else {
            break;
        };
        if (ta - t).abs() < 1e-9 {
            *slot = va as f32;
        } else if ta < t {
            if let Some(&(tb, vb)) = points.get(k + 1) {
                if tb - ta <= max_gap_s {
                    *slot = (va + (vb - va) * (t - ta) / (tb - ta)) as f32;
                }
            } else if t - ta < 1.0 {
                *slot = va as f32;
            }
        } else if ta - t < 1.0 && k == 0 {
            // First sample falls just after this second.
            *slot = va as f32;
        }
    }
    out
}

/// Makes distance cumulative across gaps, deriving it from GPS if missing.
fn fill_distance(streams: &mut Streams) {
    let len = streams.len();
    let mut dist = match streams.get(Channel::Distance) {
        Some(d) => d.to_vec(),
        None => match (streams.get(Channel::Lat), streams.get(Channel::Lon)) {
            (Some(lat), Some(lon)) => gps_distance(lat, lon),
            _ => return,
        },
    };
    let mut best = f32::NAN;
    for v in dist.iter_mut().take(len) {
        if v.is_finite() {
            best = if best.is_finite() { best.max(*v) } else { *v };
        }
        *v = best;
    }
    streams.insert(Channel::Distance, dist);
}

fn gps_distance(lat: &[f32], lon: &[f32]) -> Vec<f32> {
    let mut out = vec![f32::NAN; lat.len()];
    let mut total = 0.0f64;
    let mut last: Option<(f64, f64)> = None;
    for i in 0..lat.len() {
        if lat[i].is_finite() && lon[i].is_finite() {
            let p = (lat[i] as f64, lon[i] as f64);
            if let Some(q) = last {
                total += haversine_m(q.0, q.1, p.0, p.1);
            }
            last = Some(p);
            out[i] = total as f32;
        }
    }
    out
}

/// Derives speed from distance when the file has none.
fn fill_speed(streams: &mut Streams, present: &[bool]) {
    if streams.has(Channel::Speed) {
        return;
    }
    let Some(dist) = streams.get(Channel::Distance) else {
        return;
    };
    let speed: Vec<f32> = (0..dist.len())
        .map(|i| {
            if i == 0 || !present[i] || !present[i - 1] {
                return f32::NAN;
            }
            (dist[i] - dist[i - 1]).max(0.0)
        })
        .collect();
    let smoothed = centred_mean(&speed, 2);
    streams.insert(Channel::Speed, smoothed);
}

/// Grade in percent from altitude smoothed over ±7 s and distance over ±5 s.
fn fill_grade(streams: &mut Streams) {
    let (Some(alt), Some(dist)) = (streams.get(Channel::Alt), streams.get(Channel::Distance))
    else {
        return;
    };
    let alt = centred_mean(alt, 7);
    let n = alt.len();
    let mut grade = vec![f32::NAN; n];
    let mut last = 0.0f32;
    for i in 0..n {
        if !alt[i].is_finite() {
            continue;
        }
        let (a, b) = (i.saturating_sub(5), (i + 5).min(n - 1));
        let dd = dist[b] - dist[a];
        if alt[a].is_finite() && alt[b].is_finite() && dd.is_finite() && dd >= 5.0 {
            last = (100.0 * (alt[b] - alt[a]) / dd).clamp(-40.0, 40.0);
        }
        grade[i] = last;
    }
    streams.insert(Channel::Grade, grade);
}

fn moving_mask(streams: &Streams, present: &[bool], sport: Sport) -> Vec<f32> {
    let threshold = sport.moving_threshold_mps() as f32;
    let speed = streams.get(Channel::Speed);
    (0..streams.len())
        .map(|i| {
            let moving = present[i] && speed.is_none_or(|s| !s[i].is_finite() || s[i] >= threshold);
            if moving { 1.0 } else { 0.0 }
        })
        .collect()
}

/// Centred moving average over `±half` samples, ignoring `NaN`; a `NaN`
/// input stays `NaN`.
pub fn centred_mean(values: &[f32], half: usize) -> Vec<f32> {
    let n = values.len();
    let mut prefix = vec![(0.0f64, 0u32); n + 1];
    for i in 0..n {
        let (s, c) = prefix[i];
        prefix[i + 1] = if values[i].is_finite() {
            (s + values[i] as f64, c + 1)
        } else {
            (s, c)
        };
    }
    (0..n)
        .map(|i| {
            if !values[i].is_finite() {
                return f32::NAN;
            }
            let (a, b) = (i.saturating_sub(half), (i + half + 1).min(n));
            let (s, c) = (prefix[b].0 - prefix[a].0, prefix[b].1 - prefix[a].1);
            (s / c as f64) as f32
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};
    use harrier_core::SourceFormat;
    use proptest::prelude::*;

    fn raw_with(samples: Vec<RawSample>) -> RawActivity {
        let mut raw = RawActivity::new(
            SourceFormat::Fit,
            Utc.with_ymd_and_hms(2025, 5, 1, 7, 0, 0).unwrap(),
            Sport::Bike,
        );
        raw.tz_offset_s = Some(3600);
        raw.samples = samples;
        raw
    }

    fn at(t: f64) -> RawSample {
        RawSample {
            t,
            ..Default::default()
        }
    }

    #[test]
    fn resamples_and_breaks_long_gaps() {
        let pts = [(0.0, 100.0), (2.0, 120.0), (40.0, 150.0)];
        let v = resample(&pts, 41, DEFAULT_MAX_GAP_S);
        assert_eq!(&v[..3], &[100.0, 110.0, 120.0]);
        assert!(v[3].is_nan() && v[39].is_nan());
        assert_eq!(v[40], 150.0);
    }

    #[test]
    fn the_longest_gap_filled_is_an_option() {
        // A 20 s gap, as Garmin's smart recording leaves on a steady ride.
        let samples: Vec<_> = [0.0, 20.0]
            .iter()
            .map(|&t| RawSample {
                hr: Some(120.0),
                ..at(t)
            })
            .collect();
        let raw = raw_with(samples);
        let hr = |n: &Normalised| n.streams.get(Channel::Hr).unwrap()[10];
        assert_eq!(hr(&normalise(&raw)), 120.0);
        let strict = NormaliseOptions { max_gap_s: 15.0 };
        assert!(hr(&normalise_with(&raw, &strict)).is_nan());

        assert_eq!(NormaliseOptions::default().problem(), None);
        assert!(NormaliseOptions { max_gap_s: 0.0 }.problem().is_some());
    }

    #[test]
    fn pause_is_not_moving_and_has_no_hr() {
        let mut samples: Vec<_> = (0..10)
            .map(|t| RawSample {
                hr: Some(130.0),
                speed: Some(5.0),
                ..at(t as f64)
            })
            .collect();
        samples.extend((100..110).map(|t| RawSample {
            hr: Some(140.0),
            speed: Some(5.0),
            ..at(t as f64)
        }));
        let n = normalise(&raw_with(samples));
        let hr = n.streams.get(Channel::Hr).unwrap();
        assert_eq!(n.streams.len(), 110);
        assert!(hr[50].is_nan());
        assert_eq!(n.streams.moving_seconds(), 20);
        assert_eq!(n.activity.moving_s, 20.0);
        assert_eq!(n.activity.duration_s, 110.0);
        assert_eq!(n.activity.name, "Morning ride");
    }

    #[test]
    fn drops_hr_spikes_and_gps_jumps() {
        let samples = vec![
            RawSample {
                hr: Some(120.0),
                lat: Some(50.0),
                lon: Some(8.0),
                ..at(0.0)
            },
            RawSample {
                hr: Some(255.0),
                lat: Some(50.0001),
                lon: Some(8.0),
                ..at(1.0)
            },
            RawSample {
                hr: Some(122.0),
                lat: Some(51.0),
                lon: Some(8.0),
                ..at(2.0)
            },
            RawSample {
                hr: Some(124.0),
                lat: Some(50.0002),
                lon: Some(8.0),
                ..at(3.0)
            },
        ];
        let n = normalise(&raw_with(samples));
        assert_eq!(n.streams.get(Channel::Hr).unwrap()[1], 121.0);
        let lat = n.streams.get(Channel::Lat).unwrap();
        assert!((lat[2] - 50.00015).abs() < 1e-4, "{}", lat[2]);
    }

    #[test]
    fn derives_distance_speed_and_grade_from_gps() {
        // 0.0001° of latitude ≈ 11.1 m per second, climbing 1 m per second.
        let samples = (0..60)
            .map(|t| RawSample {
                lat: Some(50.0 + 0.0001 * t as f64),
                lon: Some(8.0),
                alt: Some(100.0 + t as f64),
                ..at(t as f64)
            })
            .collect();
        let n = normalise(&raw_with(samples));
        let d = n.streams.get(Channel::Distance).unwrap();
        assert!((d[59] - 59.0 * 11.12).abs() < 2.0, "{}", d[59]);
        let speed = n.streams.get(Channel::Speed).unwrap();
        assert!((speed[30] - 11.12).abs() < 0.1, "{}", speed[30]);
        let grade = n.streams.get(Channel::Grade).unwrap();
        assert!((grade[30] - 9.0).abs() < 0.5, "{}", grade[30]);
        assert!((n.activity.ascent_m.unwrap() - 59.0).abs() < 0.01);
    }

    #[test]
    fn resamples_fields_beside_channels() {
        let mut raw = raw_with((0..4).map(|t| at(t as f64)).collect());
        raw.fields = vec![
            RawField {
                key: "stance_time".into(),
                unit: "ms".into(),
                points: vec![(2.0, 260.0), (0.0, 240.0)],
            },
            RawField {
                key: "hr".into(),
                unit: "bpm".into(),
                points: vec![(0.0, 120.0)],
            },
            RawField {
                key: "empty".into(),
                unit: "".into(),
                points: vec![(1.0, f64::NAN)],
            },
        ];
        let n = normalise(&raw);
        let gct = n.streams.field("stance_time").unwrap();
        assert_eq!(gct.unit, "ms");
        assert_eq!(&gct.values[..3], &[240.0, 250.0, 260.0]);
        assert!(gct.values[3].is_nan());
        assert!(n.streams.field("hr (file)").is_some());
        assert!(n.streams.field("empty").is_none());
    }

    #[test]
    fn no_samples_gives_empty_streams() {
        let mut raw = raw_with(vec![]);
        raw.sport = Sport::Strength;
        raw.totals.elapsed_s = Some(1800.0);
        let n = normalise(&raw);
        assert!(n.streams.is_empty());
        assert_eq!(n.activity.duration_s, 1800.0);
        assert_eq!(n.activity.moving_s, 1800.0);
    }

    proptest! {
        #[test]
        fn resampling_keeps_duration(ts in proptest::collection::vec(0.0f64..5000.0, 1..200)) {
            let samples = ts.iter().map(|t| RawSample { hr: Some(120.0), ..at(*t) }).collect();
            let n = normalise(&raw_with(samples));
            let last = ts.iter().cloned().fold(0.0, f64::max);
            prop_assert_eq!(n.streams.len(), last.ceil() as usize + 1);
        }
    }
}
