//! GoldenCheetah activity `.json` files, as kept under an athlete's
//! `activities/` folder. Brings over samples, intervals (as laps and `PTEST`
//! test intervals), notes, weight, RPE, validated Objective→zone, workout
//! code, keywords, sport and title.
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

fn sport_and_default_sub(label: &str) -> (Sport, Option<&'static str>) {
    match label.to_ascii_lowercase().trim() {
        "gym" | "weights" => (Sport::Strength, None),
        "xc skiing" | "xc_skiing" => (Sport::Ski, Some("xc_skiing")),
        "alpine skiing" | "alpine_skiing" => (Sport::Ski, Some("resort")),
        "erg" => (Sport::Row, Some("indoor_rowing")),
        other => (Sport::from_label(other), None),
    }
}

/// Validates a GoldenCheetah `Objective` tag as a training zone (1..=7).
/// Accepts bare `"1"`..`"7"` or `"Z1"`..`"Z7"` / `"Zone 1"`..`"Zone 7"`
/// (case-insensitive, optionally followed by a separator and zone name such as
/// `"Z2 Endurance"` or `"Zone 4 - Threshold"`). Rejects arbitrary prose or
/// out-of-range numbers.
pub fn parse_objective_zone(raw: &str) -> Option<u8> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Ok(n) = s.parse::<u8>() {
        return (1..=7).contains(&n).then_some(n);
    }
    let lower = s.to_ascii_lowercase();
    let rest = if let Some(r) = lower.strip_prefix("zone") {
        r.trim_start_matches([' ', '-', ':', '_'])
    } else if let Some(r) = lower.strip_prefix('z') {
        r
    } else {
        return None;
    };
    let mut chars = rest.chars();
    let digit = chars.next()?;
    if !('1'..='7').contains(&digit) {
        return None;
    }
    match chars.next() {
        None => Some((digit as u8) - b'0'),
        Some(c) if matches!(c, ' ' | '\t' | ':' | '-' | '/' | '(' | ',' | '.') => {
            Some((digit as u8) - b'0')
        }
        Some(_) => None,
    }
}

/// Splits a GoldenCheetah `Keywords` tag (comma, semicolon or newline
/// separated) into trimmed, deduplicated keywords.
pub fn parse_keywords(raw: &str) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for part in raw.split([',', ';', '\n', '\r']) {
        let tidy = part.split_whitespace().collect::<Vec<_>>().join(" ");
        if !tidy.is_empty() && seen.insert(tidy.to_ascii_lowercase()) {
            out.push(tidy);
        }
    }
    out
}

fn is_truthy(m: &Map<String, Value>, key: &str) -> bool {
    match m.get(key) {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => {
            matches!(s.trim().to_ascii_lowercase().as_str(), "true" | "1" | "yes")
        }
        Some(Value::Number(n)) => n.as_i64().is_some_and(|v| v != 0),
        _ => false,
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
    let (sp, default_sub) = text(tags, "Sport")
        .map(sport_and_default_sub)
        .unwrap_or((Sport::Other, None));
    let mut raw = RawActivity::new(SourceFormat::GoldenCheetah, start, sp);
    raw.sub_sport = text(tags, "SubSport")
        .map(str::to_string)
        .or_else(|| default_sub.map(str::to_string));
    raw.name = ["Title", "Workout Title", "Name"]
        .iter()
        .find_map(|k| text(tags, k))
        .map(str::to_string);
    raw.notes = text(tags, "Notes").map(str::to_string);
    raw.rpe = num(tags, "RPE").filter(|r| *r > 0.0);
    raw.weight_kg = num(tags, "Weight").filter(|w| w.is_finite() && *w > 0.0);
    raw.workout_zone = text(tags, "Objective").and_then(parse_objective_zone);
    raw.workout_code = text(tags, "Workout Code").map(str::to_string);
    raw.keywords = text(tags, "Keywords")
        .map(parse_keywords)
        .unwrap_or_default();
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
    for i in intervals.iter().filter_map(Value::as_object) {
        let (Some(start_s), Some(end_s)) = (num(i, "START"), num(i, "STOP")) else {
            continue;
        };
        raw.laps.push(RawLap {
            start_s,
            end_s,
            trigger: text(i, "NAME").map(str::to_string),
        });
        if is_truthy(i, "PTEST") && end_s > start_s {
            raw.is_test = true;
            raw.test_intervals.push((start_s, end_s));
        }
    }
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

    #[test]
    fn parses_weight_keywords_validated_objective_and_ptest() {
        let doc = r#"{
            "RIDE": {
                "STARTTIME": "2024/05/10 08:00:00 UTC ",
                "TAGS": {
                    "Sport": "XC skiing ",
                    "SubSport": "skate ",
                    "Weight": "79.9 ",
                    "Objective": "Z4 Threshold ",
                    "Keywords": "Hills, Race; FTP, hills "
                },
                "INTERVALS": [
                    { "NAME": "Warmup", "START": 0, "STOP": 600, "PTEST": "false" },
                    { "NAME": "20m CP test", "START": 600, "STOP": 1800, "PTEST": "true" }
                ],
                "SAMPLES": [
                    { "SECS": 0, "WATTS": 150 },
                    { "SECS": 1800, "WATTS": 320 }
                ]
            }
        }"#;
        let raw = parse(doc.as_bytes()).unwrap();
        assert_eq!(raw.sport, Sport::Ski);
        assert_eq!(raw.sub_sport.as_deref(), Some("skate"));
        assert_eq!(raw.weight_kg, Some(79.9));
        assert_eq!(raw.workout_zone, Some(4));
        assert_eq!(raw.keywords, vec!["Hills", "Race", "FTP"]);
        assert!(raw.is_test);
        assert_eq!(raw.test_intervals, vec![(600.0, 1800.0)]);

        assert_eq!(parse_objective_zone("2"), Some(2));
        assert_eq!(parse_objective_zone("Zone 3 - Tempo"), Some(3));
        assert_eq!(parse_objective_zone("z7"), Some(7));
        assert_eq!(parse_objective_zone("0"), None);
        assert_eq!(parse_objective_zone("8"), None);
        assert_eq!(parse_objective_zone("5k race prep"), None);
        assert_eq!(parse_objective_zone("Build endurance"), None);
    }
}
