//! FIT reader built on `fitparser`.
//!
//! Reads `record`, `lap`, `session`, `sport`, `file_id`, `activity` and `set`
//! messages. Everything else is ignored. Numeric `record` fields with no
//! channel, native (running dynamics) or developer (Connect IQ, such as
//! Stryd's), are kept as fields under the file's names.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, TimeZone, Utc};
use fitparser::profile::MesgNum;
use fitparser::{FitDataRecord, Value};
use harrier_core::{RawActivity, RawField, RawLap, RawSample, RawSet, SourceFormat, Sport};

use crate::{ImportError, Result};

/// Degrees per FIT semicircle.
const DEG_PER_SEMICIRCLE: f64 = 180.0 / 2_147_483_648.0;

/// `record` fields read into samples, so not kept as fields.
const SAMPLE_FIELDS: &[&str] = &[
    "timestamp",
    "position_lat",
    "position_long",
    "altitude",
    "enhanced_altitude",
    "distance",
    "heart_rate",
    "speed",
    "enhanced_speed",
    "power",
    "cadence",
    "fractional_cadence",
    "temperature",
];

/// Developer fields that stand in for a native field the file lacks:
/// Stryd's Connect IQ field records running power as `Power`.
const STAND_INS: &[(&str, &str)] = &[("power", "Power")];

pub fn parse(bytes: &[u8]) -> Result<RawActivity> {
    let records = fitparser::from_bytes(bytes).map_err(|e| ImportError::Fit(e.to_string()))?;
    from_records(&records)
}

fn from_records(records: &[FitDataRecord]) -> Result<RawActivity> {
    let of = |kind: MesgNum| records.iter().filter(move |r| r.kind() == kind);
    let session = of(MesgNum::Session).next();
    let sport_msg = of(MesgNum::Sport).next();
    let file_id = of(MesgNum::FileId).next();

    let points: Vec<(DateTime<Utc>, &FitDataRecord)> = of(MesgNum::Record)
        .filter_map(|r| Some((time(r, "timestamp")?, r)))
        .collect();

    let start = session
        .and_then(|s| time(s, "start_time"))
        .or_else(|| points.first().map(|p| p.0))
        .or_else(|| file_id.and_then(|f| time(f, "time_created")))
        .ok_or_else(|| ImportError::Invalid("FIT file has no start time".into()))?;

    let sport_label = session.or(sport_msg).and_then(|m| text(m, "sport"));
    let sub_label = session.or(sport_msg).and_then(|m| text(m, "sub_sport"));
    let sport = fit_sport(sport_label.as_deref().unwrap_or(""), sub_label.as_deref());

    let mut raw = RawActivity::new(SourceFormat::Fit, start, sport);
    raw.sub_sport = sub_label.filter(|s| s != "generic");
    // FIT has no activity title: `sport_profile_name` is the watch profile
    // ("Bike"), so the normaliser's default name is used instead.
    raw.device = file_id.and_then(device_name);
    raw.tz_offset_s = of(MesgNum::Activity).next().and_then(tz_offset);

    let stand_ins = stand_ins(&points);
    raw.samples = points
        .iter()
        .map(|(t, r)| sample(start, *t, r, &stand_ins))
        .collect();
    raw.fields = fields(start, &points, &stand_ins);
    raw.laps = of(MesgNum::Lap).filter_map(|l| lap(start, l)).collect();
    if sport == Sport::Strength {
        raw.sets = of(MesgNum::Set)
            .filter(|s| text(s, "set_type").as_deref() != Some("rest"))
            .enumerate()
            .map(|(i, s)| set(i as u32, s))
            .collect();
    }
    if let Some(s) = session {
        raw.totals.elapsed_s = num(s, "total_elapsed_time");
        raw.totals.moving_s = num(s, "total_timer_time");
        raw.totals.distance_m = num(s, "total_distance");
        raw.totals.ascent_m = num(s, "total_ascent");
    }
    Ok(raw)
}

/// Maps FIT sport and sub-sport names onto a [`Sport`].
fn fit_sport(sport: &str, sub: Option<&str>) -> Sport {
    match (sport, sub.unwrap_or("")) {
        ("training", "strength_training") => Sport::Strength,
        ("training", _) => Sport::Other,
        ("fitness_equipment", "indoor_rowing") => Sport::Row,
        ("fitness_equipment", "indoor_cycling") => Sport::Bike,
        ("fitness_equipment", "treadmill") => Sport::Run,
        ("fitness_equipment", _) => Sport::Other,
        (s, _) => Sport::from_label(s),
    }
}

/// Seconds from `start` to `t`.
fn offset_s(start: DateTime<Utc>, t: DateTime<Utc>) -> f64 {
    (t - start).num_milliseconds() as f64 / 1000.0
}

type StandIns = Vec<(&'static str, &'static str)>;

/// The stand-ins to read, for native fields no record of the file has.
fn stand_ins(points: &[(DateTime<Utc>, &FitDataRecord)]) -> StandIns {
    STAND_INS
        .iter()
        .filter(|(native, _)| !points.iter().any(|(_, r)| num(r, native).is_some()))
        .copied()
        .collect()
}

/// A native field, or its stand-in when the file has none.
fn native(r: &FitDataRecord, name: &str, stand_ins: &StandIns) -> Option<f64> {
    let read = stand_ins
        .iter()
        .find(|(n, _)| *n == name)
        .map_or(name, |(_, dev)| *dev);
    num(r, read)
}

fn sample(
    start: DateTime<Utc>,
    t: DateTime<Utc>,
    r: &FitDataRecord,
    stand_ins: &StandIns,
) -> RawSample {
    let first = |names: &[&str]| names.iter().find_map(|n| num(r, n));
    RawSample {
        t: offset_s(start, t),
        lat: num(r, "position_lat").map(|v| v * DEG_PER_SEMICIRCLE),
        lon: num(r, "position_long").map(|v| v * DEG_PER_SEMICIRCLE),
        alt: first(&["enhanced_altitude", "altitude"]),
        distance: num(r, "distance"),
        hr: num(r, "heart_rate"),
        speed: first(&["enhanced_speed", "speed"]),
        power: native(r, "power", stand_ins),
        cadence: num(r, "cadence").map(|c| c + num(r, "fractional_cadence").unwrap_or(0.0)),
        temp: num(r, "temperature"),
    }
}

/// Every numeric `record` field not read into samples, in first-seen order.
/// Unnamed (`unknown_*`) fields are skipped.
fn fields(
    start: DateTime<Utc>,
    points: &[(DateTime<Utc>, &FitDataRecord)],
    stand_ins: &StandIns,
) -> Vec<RawField> {
    let skip = |name: &str| {
        SAMPLE_FIELDS.contains(&name)
            || name.starts_with("unknown_")
            || stand_ins.iter().any(|(_, dev)| *dev == name)
    };
    let mut out: Vec<RawField> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for (t, r) in points {
        let t = offset_s(start, *t);
        let mut seen = HashSet::new();
        for f in r.fields() {
            let name = f.name();
            // A name twice in one record (two apps' fields) keeps the first.
            if skip(name) || !seen.insert(name) {
                continue;
            }
            let Some(v) = value_num(f.value()) else {
                continue;
            };
            let i = *index.entry(name.to_string()).or_insert_with(|| {
                out.push(RawField {
                    key: name.to_string(),
                    unit: f.units().to_string(),
                    points: Vec::new(),
                });
                out.len() - 1
            });
            out[i].points.push((t, v));
        }
    }
    out
}

fn lap(start: DateTime<Utc>, l: &FitDataRecord) -> Option<RawLap> {
    let begin = time(l, "start_time")?;
    let elapsed = num(l, "total_elapsed_time")?;
    let start_s = (begin - start).num_milliseconds() as f64 / 1000.0;
    Some(RawLap {
        start_s,
        end_s: start_s + elapsed,
        trigger: text(l, "lap_trigger"),
    })
}

fn set(idx: u32, s: &FitDataRecord) -> RawSet {
    let exercise = field(s, "category")
        .and_then(|v| match v {
            Value::Array(items) => items.iter().find_map(value_text),
            other => value_text(other),
        })
        .unwrap_or_else(|| "unknown".into());
    RawSet {
        exercise,
        set_idx: idx,
        reps: num(s, "repetitions").map(|r| r as u32),
        load_kg: num(s, "weight"),
        duration_s: num(s, "duration"),
        warmup: text(s, "set_type").as_deref() == Some("warmup"),
        ..Default::default()
    }
}

fn device_name(f: &FitDataRecord) -> Option<String> {
    let maker = text(f, "manufacturer");
    let product = text(f, "garmin_product").or_else(|| text(f, "product_name"));
    match (maker, product) {
        (Some(m), Some(p)) => Some(format!("{m} {p}")),
        (m, p) => m.or(p),
    }
}

/// Local minus UTC from the `activity` message, rounded to 15 minutes.
fn tz_offset(a: &FitDataRecord) -> Option<i32> {
    let utc = time(a, "timestamp")?;
    let local = match field(a, "local_timestamp")? {
        Value::Timestamp(t) => fit_local_naive(*t)?,
        _ => return None,
    };
    let secs = (local - utc.naive_utc()).num_seconds();
    let quarter = 15 * 60;
    let rounded = ((secs as f64 / quarter as f64).round() as i64) * quarter;
    (rounded.abs() <= 14 * 3600).then_some(rounded as i32)
}

/// Recovers the wall-clock time a FIT `local_date_time` field holds.
///
/// fitparser adds the raw seconds to the FIT epoch read in the host's zone,
/// so the host's DST shifts leak into `naive_local()`. Undo that exactly by
/// measuring the seconds from the same host-zone epoch.
fn fit_local_naive(t: DateTime<Local>) -> Option<NaiveDateTime> {
    let epoch = NaiveDate::from_ymd_opt(1989, 12, 31)?.and_hms_opt(0, 0, 0)?;
    let epoch_host = Local.from_local_datetime(&epoch).earliest()?;
    Some(epoch + (t - epoch_host))
}

fn field<'a>(r: &'a FitDataRecord, name: &str) -> Option<&'a Value> {
    r.fields()
        .iter()
        .find(|f| f.name() == name)
        .map(|f| f.value())
}

fn num(r: &FitDataRecord, name: &str) -> Option<f64> {
    field(r, name).and_then(value_num)
}

fn text(r: &FitDataRecord, name: &str) -> Option<String> {
    field(r, name).and_then(value_text)
}

fn time(r: &FitDataRecord, name: &str) -> Option<DateTime<Utc>> {
    match field(r, name)? {
        Value::Timestamp(t) => Some(to_utc(*t)),
        _ => None,
    }
}

fn to_utc(t: DateTime<Local>) -> DateTime<Utc> {
    t.with_timezone(&Utc)
}

fn value_num(v: &Value) -> Option<f64> {
    match v {
        Value::Invalid | Value::String(_) | Value::Array(_) | Value::Timestamp(_) => None,
        other => other
            .clone()
            .try_into()
            .ok()
            .filter(|f: &f64| f.is_finite()),
    }
}

fn value_text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_fit_sports() {
        assert_eq!(fit_sport("cycling", Some("indoor_cycling")), Sport::Bike);
        assert_eq!(
            fit_sport("training", Some("strength_training")),
            Sport::Strength
        );
        assert_eq!(fit_sport("training", Some("yoga")), Sport::Other);
        assert_eq!(
            fit_sport("cross_country_skiing", Some("skate_skiing")),
            Sport::Ski
        );
        assert_eq!(fit_sport("running", None), Sport::Run);
    }

    fn record(t: DateTime<Utc>, fields: &[(&str, &str, Value)]) -> FitDataRecord {
        let mut r = FitDataRecord::new(MesgNum::Record);
        r.push(fitparser::FitDataField::new(
            "timestamp".into(),
            253,
            None,
            Value::Timestamp(t.with_timezone(&Local)),
            "s".into(),
        ));
        for (name, unit, v) in fields {
            r.push(fitparser::FitDataField::new(
                name.to_string(),
                0,
                None,
                v.clone(),
                unit.to_string(),
            ));
        }
        r
    }

    #[test]
    fn keeps_unmapped_fields_and_stands_in_for_missing_power() {
        let t0 = Utc.with_ymd_and_hms(2025, 5, 1, 7, 0, 0).unwrap();
        let t1 = t0 + chrono::Duration::seconds(1);
        // A run with running dynamics and Stryd's Connect IQ fields.
        let records = vec![
            record(
                t0,
                &[
                    ("heart_rate", "bpm", Value::UInt8(140)),
                    ("stance_time", "ms", Value::Float64(251.0)),
                    ("Power", "Watts", Value::UInt16(280)),
                    ("Form Power", "Watts", Value::UInt16(70)),
                    ("unknown_field_107", "", Value::UInt8(3)),
                ],
            ),
            record(
                t1,
                &[
                    ("heart_rate", "bpm", Value::UInt8(141)),
                    ("Power", "Watts", Value::UInt16(282)),
                    ("Form Power", "Watts", Value::UInt16(71)),
                    ("Form Power", "Watts", Value::UInt16(9)),
                ],
            ),
        ];
        let raw = from_records(&records).unwrap();
        assert_eq!(raw.samples[1].power, Some(282.0));
        let keys: Vec<_> = raw.fields.iter().map(|f| f.key.as_str()).collect();
        assert_eq!(keys, vec!["stance_time", "Form Power"]);
        assert_eq!(raw.fields[0].unit, "ms");
        assert_eq!(raw.fields[0].points, vec![(0.0, 251.0)]);
        assert_eq!(raw.fields[1].points, vec![(0.0, 70.0), (1.0, 71.0)]);

        // With native power anywhere, Stryd's is kept beside it, unmixed.
        let mut with_native = records.clone();
        with_native[0].push(fitparser::FitDataField::new(
            "power".into(),
            7,
            None,
            Value::UInt16(300),
            "watts".into(),
        ));
        let raw = from_records(&with_native).unwrap();
        assert_eq!(raw.samples[0].power, Some(300.0));
        assert_eq!(raw.samples[1].power, None);
        let stryd = raw.fields.iter().find(|f| f.key == "Power").unwrap();
        assert_eq!(stryd.points, vec![(0.0, 280.0), (1.0, 282.0)]);
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse(b"not a fit file at all").is_err());
    }
}
