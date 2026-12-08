//! FIT reader built on `fitparser`.
//!
//! Reads `record`, `lap`, `session`, `sport`, `file_id`, `activity` and `set`
//! messages. Everything else is ignored.

use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, TimeZone, Utc};
use fitparser::profile::MesgNum;
use fitparser::{FitDataRecord, Value};
use harrier_core::{RawActivity, RawLap, RawSample, RawSet, SourceFormat, Sport};

use crate::{ImportError, Result};

/// Degrees per FIT semicircle.
const DEG_PER_SEMICIRCLE: f64 = 180.0 / 2_147_483_648.0;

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

    raw.samples = points.iter().map(|(t, r)| sample(start, *t, r)).collect();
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

fn sample(start: DateTime<Utc>, t: DateTime<Utc>, r: &FitDataRecord) -> RawSample {
    let first = |names: &[&str]| names.iter().find_map(|n| num(r, n));
    RawSample {
        t: (t - start).num_milliseconds() as f64 / 1000.0,
        lat: num(r, "position_lat").map(|v| v * DEG_PER_SEMICIRCLE),
        lon: num(r, "position_long").map(|v| v * DEG_PER_SEMICIRCLE),
        alt: first(&["enhanced_altitude", "altitude"]),
        distance: num(r, "distance"),
        hr: num(r, "heart_rate"),
        speed: first(&["enhanced_speed", "speed"]),
        power: num(r, "power"),
        cadence: num(r, "cadence").map(|c| c + num(r, "fractional_cadence").unwrap_or(0.0)),
        temp: num(r, "temperature"),
    }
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

    #[test]
    fn rejects_garbage() {
        assert!(parse(b"not a fit file at all").is_err());
    }
}
