//! GoldenCheetah activity `.json` files, as kept under an athlete's
//! `activities/` folder. Brings over samples, intervals (as laps), notes,
//! RPE, workout code, sport and title.
//!
//! Layout: `{"RIDE": {"STARTTIME": "2019/01/01 10:00:00 UTC ", "RECINTSECS": 1,
//! "DEVICETYPE": "...", "TAGS": {"Sport": "Bike", "Notes": "...", "RPE": "6"},
//! "INTERVALS": [{"NAME", "START", "STOP"}], "SAMPLES": [{"SECS", "KM",
//! "WATTS", "CAD", "KPH", "HR", "ALT", "LAT", "LON", "TEMP"}]}}`.

use chrono::NaiveDateTime;
use harrier_core::{RawActivity, RawLap, RawSample, SourceFormat, Sport};
use serde_json::{Map, Value};

use crate::{ImportError, Result};

/// True for JSON whose first key is GoldenCheetah's `RIDE`.
pub fn looks_like(bytes: &[u8]) -> bool {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(256)]);
    let head = head.trim_start_matches('\u{feff}').trim_start();
    head.starts_with('{') && head.contains("\"RIDE\"")
}

fn text<'a>(m: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    m.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn num(m: &Map<String, Value>, key: &str) -> Option<f64> {
    match m.get(key)? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn sport(label: &str) -> Sport {
    match label.to_ascii_lowercase().as_str() {
        "gym" | "weights" => Sport::Strength,
        other => Sport::from_label(other),
    }
}

pub fn parse(bytes: &[u8]) -> Result<RawActivity> {
    let text_all = String::from_utf8_lossy(bytes);
    let json: Value = serde_json::from_str(text_all.trim_start_matches('\u{feff}'))
        .map_err(|e| ImportError::Json(e.to_string()))?;
    let ride = json
        .get("RIDE")
        .and_then(Value::as_object)
        .ok_or_else(|| ImportError::Invalid("no RIDE object".into()))?;
    let start_text =
        text(ride, "STARTTIME").ok_or_else(|| ImportError::Invalid("no STARTTIME".into()))?;
    let start = NaiveDateTime::parse_from_str(
        start_text.trim_end_matches("UTC").trim(),
        "%Y/%m/%d %H:%M:%S",
    )
    .map_err(|e| ImportError::Invalid(format!("STARTTIME {start_text:?}: {e}")))?
    .and_utc();

    let empty = Map::new();
    let tags = ride
        .get("TAGS")
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    let mut raw = RawActivity::new(
        SourceFormat::GoldenCheetah,
        start,
        text(tags, "Sport").map_or(Sport::Other, sport),
    );
    raw.sub_sport = text(tags, "SubSport").map(str::to_string);
    raw.name = ["Title", "Workout Title", "Name"]
        .iter()
        .find_map(|k| text(tags, k))
        .map(str::to_string);
    raw.notes = text(tags, "Notes").map(str::to_string);
    raw.rpe = num(tags, "RPE").filter(|r| *r > 0.0);
    raw.workout_code = text(tags, "Workout Code").map(str::to_string);
    raw.device = text(ride, "DEVICETYPE")
        .or_else(|| text(tags, "Device"))
        .map(str::to_string);

    let samples = ride
        .get("SAMPLES")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    raw.samples = samples
        .iter()
        .filter_map(Value::as_object)
        .filter_map(|s| {
            let nonzero = |k: &str| num(s, k).filter(|v| *v != 0.0);
            Some(RawSample {
                t: num(s, "SECS")?,
                distance: num(s, "KM").map(|km| km * 1000.0),
                speed: num(s, "KPH").map(|kph| kph / 3.6),
                power: num(s, "WATTS"),
                cadence: num(s, "CAD"),
                hr: nonzero("HR"),
                alt: num(s, "ALT"),
                lat: nonzero("LAT"),
                lon: nonzero("LON"),
                temp: num(s, "TEMP").filter(|t| *t > -255.0),
            })
        })
        .collect();
    let intervals = ride
        .get("INTERVALS")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    raw.laps = intervals
        .iter()
        .filter_map(Value::as_object)
        .filter_map(|i| {
            Some(RawLap {
                start_s: num(i, "START")?,
                end_s: num(i, "STOP")?,
                trigger: text(i, "NAME").map(str::to_string),
            })
        })
        .collect();
    if raw.samples.is_empty() {
        raw.totals.elapsed_s = num(tags, "Duration").or_else(|| num(tags, "Time Moving"));
    }
    Ok(raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GC: &str = "\u{feff}{
\t\"RIDE\":{
\t\t\"STARTTIME\":\"2019\\/06\\/02 07:15:00 UTC \",
\t\t\"RECINTSECS\":1,
\t\t\"DEVICETYPE\":\"Garmin FR935 \",
\t\t\"IDENTIFIER\":\" \",
\t\t\"TAGS\":{
\t\t\t\"Sport\":\"Run \",
\t\t\t\"Notes\":\"Hill repeats \",
\t\t\t\"RPE\":\"7 \",
\t\t\t\"Workout Code\":\"6x3min hill repeats \",
\t\t\t\"Workout Title\":\"Hills \"
\t\t},
\t\t\"INTERVALS\":[
\t\t\t{ \"NAME\":\"Lap 1 \", \"START\": 0, \"STOP\": 1, \"COLOR\":\"#000000\", \"PTEST\":\"false\" }
\t\t],
\t\t\"SAMPLES\":[
\t\t\t{ \"SECS\":0, \"KM\":0, \"KPH\":10.8, \"HR\":140, \"ALT\":100.5, \"LAT\":46.5, \"LON\":7.1 },
\t\t\t{ \"SECS\":1, \"KM\":0.003, \"KPH\":10.8, \"HR\":0, \"ALT\":100.7, \"LAT\":46.50003, \"LON\":7.1 }
\t\t]
\t}
}";

    #[test]
    fn reads_tags_samples_and_intervals() {
        assert!(looks_like(GC.as_bytes()));
        let raw = parse(GC.as_bytes()).unwrap();
        assert_eq!(raw.start_utc.to_rfc3339(), "2019-06-02T07:15:00+00:00");
        assert_eq!(raw.sport, Sport::Run);
        assert_eq!(raw.name.as_deref(), Some("Hills"));
        assert_eq!(raw.notes.as_deref(), Some("Hill repeats"));
        assert_eq!(raw.rpe, Some(7.0));
        assert_eq!(raw.workout_code.as_deref(), Some("6x3min hill repeats"));
        assert_eq!(raw.device.as_deref(), Some("Garmin FR935"));
        assert_eq!(raw.laps.len(), 1);
        let (a, b) = (&raw.samples[0], &raw.samples[1]);
        assert_eq!(
            (a.speed, a.hr, a.distance),
            (Some(3.0), Some(140.0), Some(0.0))
        );
        assert_eq!((b.hr, b.distance), (None, Some(3.0)));
    }

    #[test]
    fn ignores_other_json() {
        assert!(!looks_like(b"{\"type\": \"FeatureCollection\"}"));
    }
}
