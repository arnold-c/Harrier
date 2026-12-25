//! GoldenCheetah activity `.json` files, as kept under an athlete's
//! `activities/` folder. Brings over samples, intervals (as laps and `PTEST`
//! test intervals), notes, weight, RPE, validated Objective→zone, workout
//! code, keywords, sport and title, and GoldenCheetah's other series as
//! fields: the extra `SAMPLES` keys (see [`SAMPLE_SERIES`]) and the
//! per-second `XDATA` series (see [`xdata_fields`]). A pool swim's lengths
//! come from `XDATA`'s `SWIM` series and give it its speed, distance and
//! stroke rate, as the FIT reader's do.
//!
//! Layout: `{"RIDE": {"STARTTIME": "2019/01/01 10:00:00 UTC ", "RECINTSECS": 1,
//! "DEVICETYPE": "...", "TAGS": {"Sport": "Bike", "Notes": "...", "RPE": "6"},
//! "INTERVALS": [{"NAME", "START", "STOP", "PTEST"}], "SAMPLES": [{"SECS",
//! "KM", "WATTS", "CAD", "KPH", "HR", "ALT", "LAT", "LON", "TEMP", ...}],
//! "XDATA": [{"NAME", "VALUES" | "VALUE", "UNITS" | "UNIT", "SAMPLES":
//! [{"SECS", "KM", "VALUES" | "VALUE"}]}]}}`.

use std::collections::HashSet;

use chrono::NaiveDateTime;
use harrier_core::{
    PoolSwim, RawActivity, RawField, RawLap, RawSample, SourceFormat, Sport, SwimLength,
};
use serde_json::{Map, Value};

use crate::pool::{apply_pool_lengths, strokes_field};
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
    as_num(m.get(key)?)
}

fn as_num(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// A GoldenCheetah series with no channel, and the field it is kept as.
#[derive(Clone, Copy)]
struct Series<'a> {
    /// GoldenCheetah's name: a `SAMPLES` key or an `XDATA` value name.
    gc: &'a str,
    /// The field's key: the FIT reader's name for the same record field
    /// where it has one, so a GoldenCheetah export stacked onto its FIT
    /// recording does not add a second copy.
    key: &'a str,
    unit: &'a str,
    /// Our unit per GoldenCheetah's.
    factor: f64,
    /// GoldenCheetah writes 0 where there is no reading.
    zero_is_gap: bool,
}

impl<'a> Series<'a> {
    const fn new(gc: &'a str, key: &'a str, unit: &'a str) -> Self {
        Self {
            gc,
            key,
            unit,
            factor: 1.0,
            zero_is_gap: false,
        }
    }

    const fn zero_is_gap(self) -> Self {
        Self {
            zero_is_gap: true,
            ..self
        }
    }

    fn field(&self, points: impl Iterator<Item = (f64, f64)>) -> RawField {
        RawField {
            key: self.key.to_string(),
            unit: self.unit.to_string(),
            points: points
                .filter(|(_, v)| v.is_finite() && !(self.zero_is_gap && *v == 0.0))
                .map(|(t, v)| (t, v * self.factor))
                .collect(),
        }
    }
}

/// `SAMPLES` keys with no channel. `SLOPE` is left out, as GoldenCheetah
/// works it out from altitude as normalising does; `RCAD` is a run's
/// cadence (see [`parse`]).
const SAMPLE_SERIES: &[Series<'static>] = &[
    Series::new("NM", "torque", "Nm"),
    Series::new("HEADWIND", "headwind", "km/h"),
    // Left leg's share in percent, unlike FIT's encoded `left_right_balance`.
    Series::new("LRBALANCE", "left_balance", "percent"),
    Series::new("LTE", "left_torque_effectiveness", "percent"),
    Series::new("RTE", "right_torque_effectiveness", "percent"),
    Series::new("LPS", "left_pedal_smoothness", "percent"),
    Series::new("RPS", "right_pedal_smoothness", "percent"),
    Series::new("LPCO", "left_pco", "mm"),
    Series::new("RPCO", "right_pco", "mm"),
    Series::new("LPPB", "left_power_phase_start", "degrees"),
    Series::new("LPPE", "left_power_phase_end", "degrees"),
    Series::new("RPPB", "right_power_phase_start", "degrees"),
    Series::new("RPPE", "right_power_phase_end", "degrees"),
    Series::new("LPPPB", "left_power_phase_peak_start", "degrees"),
    Series::new("LPPPE", "left_power_phase_peak_end", "degrees"),
    Series::new("RPPPB", "right_power_phase_peak_start", "degrees"),
    Series::new("RPPPE", "right_power_phase_peak_end", "degrees"),
    Series::new("SMO2", "saturated_hemoglobin_percent", "%").zero_is_gap(),
    Series::new("THB", "total_hemoglobin_conc", "g/dL").zero_is_gap(),
    Series {
        factor: 10.0, // GoldenCheetah's are in cm
        ..Series::new("RVERT", "vertical_oscillation", "mm").zero_is_gap()
    },
    Series::new("RCON", "stance_time", "ms").zero_is_gap(),
];

/// GoldenCheetah's names for the FIT record fields it keeps in `XDATA`'s
/// `EXTRA` series. In a series of several, a value a record lacks is
/// written as 0, so readings that are never 0 drop it.
const EXTRA_SERIES: &[Series<'static>] = &[
    Series::new("VERTICALSPEED", "vertical_speed", "m/s"),
    Series::new("STANCETIMEPERCENT", "stance_time_percent", "percent").zero_is_gap(),
    Series::new("COMBINEDSMOOTHNESS", "combined_pedal_smoothness", "percent"),
    Series::new("BATTERYSOC", "battery_soc", "percent").zero_is_gap(),
    Series::new("VERTICALRATIO", "vertical_ratio", "percent").zero_is_gap(),
    Series::new("STEPLENGTH", "step_length", "mm").zero_is_gap(),
    Series::new("CYCLELENGTH", "cycle_length16", "m").zero_is_gap(),
    Series::new("PERFORMANCECONDITION", "performance_condition", ""),
    Series::new(
        "RESPIRATIONRATE",
        "enhanced_respiration_rate",
        "Breaths/min",
    )
    .zero_is_gap(),
    Series::new("GRIT", "grit", ""),
    Series::new("FLOW", "flow", ""),
    Series::new("STRESS", "current_stress", "").zero_is_gap(),
    Series::new("PULSEOX", "pulse_ox", "%").zero_is_gap(),
    Series::new("WRISTHR", "wrist_hr", "bpm").zero_is_gap(),
    Series::new("POTENTIALSTAMINA", "potential_stamina", "%").zero_is_gap(),
    Series::new("STAMINA", "stamina", "%").zero_is_gap(),
    Series::new("TCORE", "core_temperature", "C").zero_is_gap(),
    Series::new("BODYBATTERY", "body_battery", "%").zero_is_gap(),
    Series::new("EXTERNALHR", "external_hr", "bpm").zero_is_gap(),
];

fn sample_fields(rows: &[&Map<String, Value>]) -> impl Iterator<Item = RawField> {
    SAMPLE_SERIES.iter().map(move |s| {
        s.field(
            rows.iter()
                .filter_map(|r| Some((num(r, "SECS")?, num(r, s.gc)?))),
        )
    })
}

/// The `XDATA` series.
fn xdata(ride: &Map<String, Value>) -> impl Iterator<Item = &Map<String, Value>> {
    ride.get("XDATA")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
}

/// The per-second series of `XDATA`: `EXTRA`, the recording's record
/// fields GoldenCheetah has no series for, and `DEVELOPER`, its Connect IQ
/// fields, kept under their own names as the FIT reader keeps them.
/// `SWIM` holds a pool swim's lengths (see [`pool_swim`]). The others
/// (`HRV`, `GEARS`, `WEATHER`, `POSITION`, and one for each other FIT
/// message kept, such as `LAP` and `SESSION`) are beats, events or
/// summaries rather than samples, so are not read.
fn xdata_fields(ride: &Map<String, Value>) -> Vec<RawField> {
    xdata(ride)
        .flat_map(|x| match text(x, "NAME") {
            Some("EXTRA") => xdata_series(x, extra_series),
            Some("DEVELOPER") => xdata_series(x, |name, unit| Some(Series::new(name, name, unit))),
            _ => Vec::new(),
        })
        .collect()
}

/// How an `EXTRA` value is kept: under the FIT reader's name if known,
/// else under GoldenCheetah's. Unnamed (`FIELD_n`) fields are skipped, as
/// the FIT reader skips them, and so is the activity type, an enum.
fn extra_series<'a>(name: &'a str, unit: &'a str) -> Option<Series<'a>> {
    if name.starts_with("FIELD_") || name == "ACTIVITYTYPE" {
        return None;
    }
    Some(match EXTRA_SERIES.iter().find(|s| s.gc == name) {
        Some(s) => *s,
        None => Series::new(name, name, unit),
    })
}

/// One `XDATA` series' values as fields, each named by `series`.
fn xdata_series<'a>(
    x: &'a Map<String, Value>,
    series: impl Fn(&'a str, &'a str) -> Option<Series<'a>>,
) -> Vec<RawField> {
    let names = strings(x, "VALUES", "VALUE");
    let units = strings(x, "UNITS", "UNIT");
    let rows = xdata_rows(x);
    names
        .iter()
        .enumerate()
        .filter_map(|(i, name)| {
            let s = series(name, units.get(i).copied().unwrap_or(""))?;
            Some(s.field(rows.iter().filter_map(|r| Some((r.secs, r.value(i)?)))))
        })
        .collect()
}

/// One point of an `XDATA` series.
struct XRow {
    secs: f64,
    km: Option<f64>,
    values: Vec<f64>,
}

impl XRow {
    fn value(&self, i: usize) -> Option<f64> {
        self.values.get(i).copied().filter(|v| v.is_finite())
    }
}

fn xdata_rows(x: &Map<String, Value>) -> Vec<XRow> {
    x.get("SAMPLES")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
        .filter_map(|s| {
            let values = match s.get("VALUES") {
                Some(Value::Array(vs)) => {
                    vs.iter().map(|v| as_num(v).unwrap_or(f64::NAN)).collect()
                }
                _ => vec![num(s, "VALUE")?],
            };
            Some(XRow {
                secs: num(s, "SECS")?,
                km: num(s, "KM"),
                values,
            })
        })
        .collect()
}

/// FIT's swim strokes, by number.
const STROKES: &[&str] = &[
    "freestyle",
    "backstroke",
    "breaststroke",
    "butterfly",
    "drill",
    "mixed",
    "im",
];

/// A pool swim from `XDATA`'s `SWIM` series, one point per length: its
/// `TYPE` (0 for a rest, else 1 + FIT's stroke number), `DURATION` and
/// `STROKES`. GoldenCheetah lays the lengths end to end, writing each
/// one's `SECS` without its fraction, so a length starts where the one
/// before ended unless its `SECS` is later. The pool is as long as the
/// `Pool Length` tag says, else as the first length's distance.
fn pool_swim(ride: &Map<String, Value>, tags: &Map<String, Value>) -> Option<PoolSwim> {
    let swim = xdata(ride).find(|x| text(x, "NAME") == Some("SWIM"))?;
    let names = strings(swim, "VALUES", "VALUE");
    let column = |name: &str| names.iter().position(|n| *n == name);
    let (kind, duration, strokes) = (column("TYPE"), column("DURATION")?, column("STROKES"));
    let rows = xdata_rows(swim);
    let mut lengths: Vec<SwimLength> = Vec::new();
    for r in &rows {
        let Some(duration_s) = r.value(duration).filter(|d| *d > 0.0) else {
            continue;
        };
        let kind = kind.and_then(|i| r.value(i)).unwrap_or(1.0);
        let active = kind >= 1.0;
        let strokes = strokes
            .and_then(|i| r.value(i))
            .filter(|s| active && *s > 0.0);
        lengths.push(SwimLength {
            start_s: lengths.last().map_or(r.secs, |l| l.end_s().max(r.secs)),
            duration_s,
            active,
            stroke: (kind as usize)
                .checked_sub(1)
                .and_then(|i| STROKES.get(i))
                .map(|s| s.to_string()),
            strokes,
            stroke_rate: strokes.map(|s| 60.0 * s / duration_s),
            speed: None,
        });
    }
    let first_length_m = || {
        rows.windows(2)
            .find_map(|w| Some(w[1].km? - w[0].km?).filter(|d| *d > 0.0))
            .map(|km| (km * 100_000.0).round() / 100.0)
    };
    (!lengths.is_empty()).then(|| PoolSwim {
        pool_m: num(tags, "Pool Length")
            .filter(|m| *m > 0.0)
            .or_else(first_length_m),
        lengths,
    })
}

/// A list of strings under `many`, or the one string under `one`.
fn strings<'a>(m: &'a Map<String, Value>, many: &str, one: &str) -> Vec<&'a str> {
    match m.get(many).and_then(Value::as_array) {
        Some(vs) => vs.iter().map(|v| v.as_str().unwrap_or("").trim()).collect(),
        None => text(m, one).into_iter().collect(),
    }
}

/// The fields with readings, the first of each key kept.
fn kept(fields: impl Iterator<Item = RawField>) -> Vec<RawField> {
    let mut seen = HashSet::new();
    fields
        .filter(|f| !f.points.is_empty() && seen.insert(f.key.clone()))
        .collect()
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
    // GoldenCheetah writes FIT's sub-sports with spaces: `lap swimming`.
    raw.sub_sport = text(tags, "SubSport")
        .map(|s| s.replace(' ', "_"))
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

    let rows: Vec<&Map<String, Value>> = ride
        .get("SAMPLES")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
        .collect();
    raw.samples = rows
        .iter()
        .filter_map(|s| {
            let nonzero = |k: &str| num(s, k).filter(|v| *v != 0.0);
            Some(RawSample {
                t: num(s, "SECS")?,
                distance: num(s, "KM").map(|km| km * 1000.0),
                speed: num(s, "KPH").map(|kph| kph / 3.6),
                power: num(s, "WATTS"),
                // GoldenCheetah moves a run's cadence to `RCAD`.
                cadence: num(s, "CAD").or_else(|| num(s, "RCAD")),
                hr: nonzero("HR"),
                alt: num(s, "ALT"),
                lat: nonzero("LAT"),
                lon: nonzero("LON"),
                temp: num(s, "TEMP").filter(|t| *t > -255.0),
            })
        })
        .collect();
    raw.fields = kept(sample_fields(&rows).chain(xdata_fields(ride)));
    if sp == Sport::Swim
        && let Some(pool) = pool_swim(ride, tags)
    {
        apply_pool_lengths(&mut raw.samples, &pool);
        raw.fields.extend(strokes_field(&pool));
        raw.pool = Some(pool);
    }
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

    fn field<'a>(raw: &'a RawActivity, key: &str) -> &'a RawField {
        raw.fields
            .iter()
            .find(|f| f.key == key)
            .unwrap_or_else(|| panic!("no {key} in {:?}", raw.fields))
    }

    #[test]
    fn keeps_extra_sample_series_as_fields() {
        let doc = r#"{"RIDE": {
            "STARTTIME": "2024/05/10 08:00:00 UTC ",
            "TAGS": {"Sport": "Run "},
            "SAMPLES": [
                { "SECS": 0, "KPH": 12, "SLOPE": 1.5, "RCAD": 88, "RVERT": 8.4, "RCON": 245, "SMO2": 0 },
                { "SECS": 1, "KPH": 12, "SLOPE": 1.6, "RCAD": 89, "RVERT": 8.6, "RCON": 0, "SMO2": 61.5 }
            ]
        }}"#;
        let raw = parse(doc.as_bytes()).unwrap();
        // A run's cadence is in `RCAD`; slope is worked out again.
        assert_eq!(raw.samples[1].cadence, Some(89.0));
        let keys: Vec<_> = raw.fields.iter().map(|f| f.key.as_str()).collect();
        assert_eq!(
            keys,
            [
                "saturated_hemoglobin_percent",
                "vertical_oscillation",
                "stance_time"
            ]
        );
        let vo = field(&raw, "vertical_oscillation");
        assert_eq!(
            (vo.unit.as_str(), &vo.points[..]),
            ("mm", &[(0.0, 84.0), (1.0, 86.0)][..])
        );
        // Zero is no reading for these.
        assert_eq!(field(&raw, "stance_time").points, [(0.0, 245.0)]);
        assert_eq!(
            field(&raw, "saturated_hemoglobin_percent").points,
            [(1.0, 61.5)]
        );
    }

    #[test]
    fn keeps_per_second_xdata_series_as_fields() {
        let doc = r#"{"RIDE": {
            "STARTTIME": "2024/05/10 08:00:00 UTC ",
            "TAGS": {"Sport": "Run "},
            "SAMPLES": [ { "SECS": 0, "HR": 140 }, { "SECS": 2, "HR": 141 } ],
            "XDATA": [
                { "NAME" : "EXTRA",
                  "VALUES" : [ "RESPIRATIONRATE", "FIELD_135", "WRISTHR", "GAP" ],
                  "UNITS" : [ "", "", "", "" ],
                  "SAMPLES" : [
                    { "SECS":0, "KM":0, "VALUES":[ 14.8, 176, 0, 3.1 ] },
                    { "SECS":1, "KM":0, "VALUES":[ 15.2, 177, 81, 3.2 ] } ] },
                { "NAME" : "DEVELOPER",
                  "VALUE" : "Form Power",
                  "UNIT" : "Watts",
                  "SAMPLES" : [ { "SECS":0, "KM":0, "VALUE":70 }, { "SECS":1, "KM":0, "VALUE":0 } ] },
                { "NAME" : "LAP",
                  "VALUES" : [ "total_elapsed_time", "avg_heart_rate" ],
                  "UNITS" : [ "", "" ],
                  "SAMPLES" : [ { "SECS":1, "KM":0, "VALUES":[ 669145, 117 ] } ] },
                { "NAME" : "SWIM",
                  "VALUES" : [ "TYPE", "DURATION", "STROKES" ],
                  "UNITS" : [ "stroketype", "secs", "" ],
                  "SAMPLES" : [ { "SECS":0, "KM":0, "VALUES":[ 1, 27.75, 10 ] } ] }
            ]
        }}"#;
        let raw = parse(doc.as_bytes()).unwrap();
        let keys: Vec<_> = raw.fields.iter().map(|f| f.key.as_str()).collect();
        assert_eq!(
            keys,
            ["enhanced_respiration_rate", "wrist_hr", "GAP", "Form Power"]
        );
        let rr = field(&raw, "enhanced_respiration_rate");
        assert_eq!(rr.unit, "Breaths/min");
        assert_eq!(rr.points, [(0.0, 14.8), (1.0, 15.2)]);
        // A value the record lacked is written as 0.
        assert_eq!(field(&raw, "wrist_hr").points, [(1.0, 81.0)]);
        let form = field(&raw, "Form Power");
        assert_eq!(form.unit, "Watts");
        assert_eq!(form.points, [(0.0, 70.0), (1.0, 0.0)]);
    }

    const SWIM: &str = r#"{"RIDE": {
        "STARTTIME": "2021/08/09 17:16:10 UTC ",
        "TAGS": {"Sport": "Swim ", "SubSport": "lap swimming ", "Pool Length": "25 "},
        "SAMPLES": [ { "SECS": 0, "HR": 90 }, { "SECS": 60, "HR": 120 } ],
        "XDATA": [ { "NAME" : "SWIM",
            "VALUES" : [ "TYPE", "DURATION", "STROKES" ],
            "UNITS" : [ "stroketype", "secs", "" ],
            "SAMPLES" : [
                { "SECS":0, "KM":0, "VALUES":[ 1, 20.5, 10 ] },
                { "SECS":20, "KM":0.025, "VALUES":[ 3, 25, 12 ] },
                { "SECS":45, "KM":0.05, "VALUES":[ 0, 14.5, 0 ] } ] } ]
    }}"#;

    #[test]
    fn pool_swims_are_built_from_their_lengths() {
        let raw = parse(SWIM.as_bytes()).unwrap();
        assert_eq!(raw.sub_sport.as_deref(), Some("lap_swimming"));
        let pool = raw.pool.as_ref().unwrap();
        assert_eq!(pool.pool_m, Some(25.0));
        let starts: Vec<_> = pool.lengths.iter().map(|l| l.start_s).collect();
        assert_eq!(starts, [0.0, 20.5, 45.5], "end to end, not truncated");
        let (free, breast, rest) = (&pool.lengths[0], &pool.lengths[1], &pool.lengths[2]);
        assert_eq!(free.stroke.as_deref(), Some("freestyle"));
        assert_eq!(breast.stroke.as_deref(), Some("breaststroke"));
        assert_eq!(breast.stroke_rate, Some(60.0 * 12.0 / 25.0));
        assert!(!rest.active && rest.stroke.is_none() && rest.strokes.is_none());
        assert_eq!(pool.distance_m(), 50.0);

        // Each length at its own speed, a sample for every second of it.
        let at = |t: f64| raw.samples.iter().find(|s| s.t == t).unwrap();
        assert_eq!(at(10.0).speed, Some(25.0 / 20.5));
        assert_eq!(at(30.0).cadence, Some(60.0 * 12.0 / 25.0));
        assert_eq!((at(50.0).speed, at(50.0).distance), (Some(0.0), Some(50.0)));
        assert_eq!(at(60.0).hr, Some(120.0));
        assert_eq!(field(&raw, "strokes_per_length").points[0], (0.0, 10.0));
    }

    #[test]
    fn without_a_pool_length_the_first_lengths_distance_is_taken() {
        let raw = parse(SWIM.replace(r#", "Pool Length": "25 ""#, "").as_bytes()).unwrap();
        assert_eq!(raw.pool.unwrap().pool_m, Some(25.0));
    }
}
