//! FIT reader built on `fitparser`.
//!
//! Reads `record`, `lap`, `length`, `session`, `sport`, `file_id`,
//! `activity` and `set` messages. Everything else is ignored. Numeric
//! `record` fields with no channel, native (running dynamics) or developer
//! (Connect IQ, such as Stryd's), are kept as fields under the file's names.
//!
//! A pool swim's records hold distance and speed only as each length ends,
//! so its speed and distance come from its `length` messages instead: each
//! length at its own steady speed, rests at none. Each length's stroke rate
//! becomes its cadence, and its stroke count the `strokes_per_length` field.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, TimeZone, Utc};
use fitparser::profile::MesgNum;
use fitparser::{FitDataRecord, Value};
use harrier_core::{
    RawActivity, RawField, RawLap, RawPart, RawSample, RawSet, SourceFormat, Sport,
};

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

/// Reads every activity in a FIT file: one, or for a multisport file (a
/// triathlon, say) one per session, legs and transitions in order.
pub fn parse(bytes: &[u8]) -> Result<Vec<RawActivity>> {
    let records = fitparser::from_bytes(bytes).map_err(|e| ImportError::Fit(e.to_string()))?;
    from_file(&records)
}

fn from_file(records: &[FitDataRecord]) -> Result<Vec<RawActivity>> {
    let sessions: Vec<&FitDataRecord> = records
        .iter()
        .filter(|r| r.kind() == MesgNum::Session)
        .collect();
    if sessions.len() < 2 {
        return Ok(vec![from_records(records)?]);
    }
    let ends: Vec<Option<DateTime<Utc>>> = sessions.iter().map(|s| time(s, "timestamp")).collect();
    let mut transitions = 0;
    sessions
        .iter()
        .enumerate()
        .map(|(i, session)| {
            let own: Vec<&FitDataRecord> = records
                .iter()
                .filter(|r| session_of(r, &ends) == Some(i))
                .collect();
            let mut raw = read(records, &own, Some(session))?;
            let transition = text(session, "sport").as_deref() == Some("transition");
            if transition {
                transitions += 1;
                raw.sub_sport = Some("transition".into());
                raw.name = Some(format!("Transition {transitions}"));
            }
            raw.part = Some(RawPart {
                index: i as u32,
                transition,
            });
            Ok(raw)
        })
        .collect()
}

/// The session a timed message belongs to: the first that ends at or
/// after it, or the last. `None` for messages that belong to the file.
fn session_of(r: &FitDataRecord, ends: &[Option<DateTime<Utc>>]) -> Option<usize> {
    if !matches!(
        r.kind(),
        MesgNum::Record | MesgNum::Lap | MesgNum::Length | MesgNum::Set
    ) {
        return None;
    }
    let t = time(r, "timestamp")?;
    Some(
        ends.iter()
            .position(|end| end.is_some_and(|end| t <= end))
            .unwrap_or(ends.len() - 1),
    )
}

fn from_records(records: &[FitDataRecord]) -> Result<RawActivity> {
    let session = records.iter().find(|r| r.kind() == MesgNum::Session);
    let all: Vec<&FitDataRecord> = records.iter().collect();
    read(records, &all, session)
}

/// One activity from `own`'s records, laps and sets, with what the whole
/// `file` says of its device and time zone.
fn read(
    file: &[FitDataRecord],
    own: &[&FitDataRecord],
    session: Option<&FitDataRecord>,
) -> Result<RawActivity> {
    let of = |kind: MesgNum| own.iter().copied().filter(move |r| r.kind() == kind);
    let in_file = |kind: MesgNum| file.iter().find(move |r| r.kind() == kind);
    let sport_msg = in_file(MesgNum::Sport);
    let file_id = in_file(MesgNum::FileId);

    let points: Vec<(DateTime<Utc>, &FitDataRecord)> = of(MesgNum::Record)
        .filter_map(|r| Some((time(r, "timestamp")?, r)))
        .collect();

    let start = session
        .and_then(|s| span(s).map(|(begin, _)| begin))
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
    raw.tz_offset_s = in_file(MesgNum::Activity).and_then(tz_offset);

    let stand_ins = stand_ins(&points);
    raw.samples = points
        .iter()
        .map(|(t, r)| sample(start, *t, r, &stand_ins))
        .collect();
    raw.fields = fields(start, &points, &stand_ins);
    if sport == Sport::Swim {
        let pool_m = session.and_then(|s| num(s, "pool_length"));
        let lengths = pool_lengths(start, of(MesgNum::Length), pool_m);
        apply_pool_lengths(&mut raw.samples, &lengths);
        raw.fields.extend(strokes_field(&lengths));
    }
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
    let elapsed = num(l, "total_elapsed_time")?;
    let (begin, _) = span(l)?;
    let start_s = offset_s(start, begin);
    Some(RawLap {
        start_s,
        end_s: start_s + elapsed,
        trigger: text(l, "lap_trigger"),
    })
}

/// One length of a pool swim, in seconds after the start.
#[derive(Debug, Clone, PartialEq)]
struct PoolLength {
    start_s: f64,
    end_s: f64,
    /// Metres a second; none for a rest at the wall (an idle length).
    speed: f64,
    /// Metres swum before it.
    before_m: f64,
    /// Strokes a minute, when the watch counted them; none at rest.
    stroke_rate: Option<f64>,
    /// Strokes over the length, when the watch counted them; none at rest.
    strokes: Option<f64>,
}

/// What a pool swim reads at a moment within a length.
#[derive(Debug, Clone, Copy, PartialEq)]
struct PoolReading {
    speed: f64,
    distance: f64,
    stroke_rate: Option<f64>,
    strokes: Option<f64>,
}

/// A pool swim's lengths, in order, from its `length` messages. An active
/// length covers `pool_m` (or its average speed's worth when the pool
/// length is unknown); an idle one, none.
fn pool_lengths<'a>(
    start: DateTime<Utc>,
    messages: impl Iterator<Item = &'a FitDataRecord>,
    pool_m: Option<f64>,
) -> Vec<PoolLength> {
    let mut before_m = 0.0;
    let mut out: Vec<PoolLength> = messages
        .filter_map(|l| {
            let (begin, elapsed) = length_span(l)?;
            let start_s = offset_s(start, begin);
            let end_s = start_s + elapsed;
            if elapsed <= 0.0 {
                return None;
            }
            let active = text(l, "length_type").as_deref() != Some("idle");
            let metres = match (active, pool_m.filter(|m| *m > 0.0)) {
                (false, _) => 0.0,
                (true, Some(m)) => m,
                (true, None) => num(l, "avg_speed").unwrap_or(0.0) * elapsed,
            };
            let counted = |name: &str| num(l, name).filter(|_| active);
            let length = PoolLength {
                start_s,
                end_s,
                speed: metres / elapsed,
                before_m,
                stroke_rate: counted("avg_swimming_cadence"),
                strokes: counted("total_strokes"),
            };
            before_m += metres;
            Some(length)
        })
        .collect();
    out.sort_by(|a, b| a.start_s.total_cmp(&b.start_s));
    out
}

/// When a length began, and how long it lasted in seconds. Some watches
/// write lengths in batches, all stamped as the batch is written, so a
/// length's timestamp is not its end: its start and elapsed time are
/// read first.
fn length_span(l: &FitDataRecord) -> Option<(DateTime<Utc>, f64)> {
    let elapsed = num(l, "total_elapsed_time").or_else(|| num(l, "total_timer_time"));
    match (time(l, "start_time"), elapsed, time(l, "timestamp")) {
        (Some(s), Some(x), _) => Some((s, x)),
        (None, Some(x), Some(e)) => Some((e - millis(x), x)),
        (Some(s), None, Some(e)) => Some((s, offset_s(s, e))),
        _ => None,
    }
}

/// What the swim reads `t` seconds in, from the length then under way;
/// none between lengths, as while the timer is paused.
fn pool_reading(lengths: &[PoolLength], t: f64) -> Option<PoolReading> {
    let i = lengths.partition_point(|l| l.start_s <= t).checked_sub(1)?;
    let l = &lengths[i];
    (t <= l.end_s).then(|| PoolReading {
        speed: l.speed,
        distance: l.before_m + l.speed * (t - l.start_s),
        stroke_rate: l.stroke_rate,
        strokes: l.strokes,
    })
}

/// Whole seconds from the first length's start to the last one's end.
fn pool_seconds(lengths: &[PoolLength]) -> std::ops::RangeInclusive<i64> {
    let first = lengths.first().map_or(0, |l| l.start_s.ceil() as i64);
    let last = lengths.iter().map(|l| l.end_s).fold(0.0, f64::max).floor() as i64;
    first..=last
}

fn set_pool_reading(s: &mut RawSample, reading: Option<PoolReading>) {
    s.speed = reading.map(|r| r.speed);
    s.distance = reading.map(|r| r.distance);
    s.cadence = reading.and_then(|r| r.stroke_rate);
}

/// Gives the samples the lengths' speed, distance and stroke rate, adding
/// a sample for each second of a length the records skip, so each length
/// reads steady rather than as a spike when it ends. Without lengths (an
/// open water swim) the samples are left as they are.
fn apply_pool_lengths(samples: &mut Vec<RawSample>, lengths: &[PoolLength]) {
    if lengths.is_empty() {
        return;
    }
    for s in samples.iter_mut() {
        set_pool_reading(s, pool_reading(lengths, s.t));
    }
    let have: HashSet<i64> = samples.iter().map(|s| s.t.round() as i64).collect();
    let missing: Vec<RawSample> = pool_seconds(lengths)
        .filter(|t| !have.contains(t))
        .filter_map(|t| {
            let reading = pool_reading(lengths, t as f64)?;
            let mut s = RawSample {
                t: t as f64,
                ..RawSample::default()
            };
            set_pool_reading(&mut s, Some(reading));
            Some(s)
        })
        .collect();
    samples.extend(missing);
    samples.sort_by(|a, b| a.t.total_cmp(&b.t));
}

/// Strokes over each length, held through the length, when the watch
/// counted them.
fn strokes_field(lengths: &[PoolLength]) -> Option<RawField> {
    let points: Vec<(f64, f64)> = pool_seconds(lengths)
        .filter_map(|t| Some((t as f64, pool_reading(lengths, t as f64)?.strokes?)))
        .collect();
    (!points.is_empty()).then(|| RawField {
        key: "strokes_per_length".into(),
        unit: "strokes".into(),
        points,
    })
}

/// Start times later than the elapsed time allows by more than this were
/// written when a paused timer restarted.
const LATE_START_S: f64 = 2.0;

/// When a session or lap began and ended. It began at its start time,
/// unless that is well after its end less its elapsed time: a
/// transition's timer may restart only as the next leg begins.
fn span(m: &FitDataRecord) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
    let start = time(m, "start_time");
    let end = time(m, "timestamp");
    let elapsed = num(m, "total_elapsed_time");
    match (start, end, elapsed) {
        (Some(s), Some(e), Some(x)) => {
            let by_elapsed = e - millis(x);
            let late = offset_s(by_elapsed, s) > LATE_START_S;
            Some((if late { by_elapsed } else { s }, e))
        }
        (Some(s), None, Some(x)) => Some((s, s + millis(x))),
        (None, Some(e), Some(x)) => Some((e - millis(x), e)),
        (Some(s), Some(e), None) => Some((s, e)),
        (Some(s), None, None) => Some((s, s)),
        _ => None,
    }
}

fn millis(seconds: f64) -> chrono::Duration {
    chrono::Duration::milliseconds((seconds * 1000.0).round() as i64)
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
        message(MesgNum::Record, t, fields)
    }

    fn stamp(t: DateTime<Utc>) -> Value {
        Value::Timestamp(t.with_timezone(&Local))
    }

    fn message(kind: MesgNum, t: DateTime<Utc>, fields: &[(&str, &str, Value)]) -> FitDataRecord {
        let mut r = FitDataRecord::new(kind);
        r.push(fitparser::FitDataField::new(
            "timestamp".into(),
            253,
            None,
            stamp(t),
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

    /// A length message for `from..to` seconds after `t0`.
    fn length(t0: DateTime<Utc>, from: i64, to: i64, kind: &str, avg_speed: f64) -> FitDataRecord {
        stamped_length(t0, from, to, kind, avg_speed, to)
    }

    /// A length message for `from..to` seconds after `t0`, stamped
    /// `stamped` seconds after it.
    fn stamped_length(
        t0: DateTime<Utc>,
        from: i64,
        to: i64,
        kind: &str,
        avg_speed: f64,
        stamped: i64,
    ) -> FitDataRecord {
        let at = |s: i64| t0 + chrono::Duration::seconds(s);
        message(
            MesgNum::Length,
            at(stamped),
            &[
                ("start_time", "", stamp(at(from))),
                (
                    "total_elapsed_time",
                    "s",
                    Value::Float64((to - from) as f64),
                ),
                ("avg_speed", "m/s", Value::Float64(avg_speed)),
                ("length_type", "", Value::String(kind.into())),
                (
                    "total_strokes",
                    "strokes",
                    Value::UInt16(if kind == "idle" { 0 } else { 18 }),
                ),
                (
                    "avg_swimming_cadence",
                    "strokes/min",
                    Value::UInt8(if kind == "idle" { 0 } else { 36 }),
                ),
            ],
        )
    }

    #[test]
    fn pool_swims_hold_each_lengths_speed() {
        let t0 = Utc.with_ymd_and_hms(2025, 5, 1, 7, 0, 0).unwrap();
        let at = |s: i64| t0 + chrono::Duration::seconds(s);
        // 25 m in 30 s, 10 s at the wall, 25 m in 20 s. The records hold
        // heart rate every 5 s, and speed and distance only as a length ends.
        let mut records = vec![message(
            MesgNum::Session,
            at(60),
            &[
                ("start_time", "", stamp(t0)),
                ("total_elapsed_time", "s", Value::Float64(60.0)),
                ("sport", "", Value::String("swimming".into())),
                ("sub_sport", "", Value::String("lap_swimming".into())),
                ("pool_length", "m", Value::Float64(25.0)),
            ],
        )];
        records.extend((0..=60).step_by(5).map(|s| {
            let mut fields = vec![("heart_rate", "bpm", Value::UInt8(120))];
            if s == 30 || s == 60 {
                fields.push(("speed", "m/s", Value::Float64(1.0)));
                fields.push((
                    "distance",
                    "m",
                    Value::Float64(if s == 30 { 25.0 } else { 50.0 }),
                ));
            }
            record(at(s), &fields)
        }));
        records.push(length(t0, 0, 30, "active", 0.8));
        records.push(length(t0, 30, 40, "idle", 0.0));
        records.push(length(t0, 40, 60, "active", 1.2));

        let raw = from_records(&records).unwrap();
        let at_s = |t: f64| raw.samples.iter().find(|s| s.t == t).unwrap();
        // A sample every second, the records' heart rate kept.
        assert_eq!(raw.samples.len(), 61);
        assert_eq!(at_s(10.0).hr, Some(120.0));
        assert!((at_s(12.0).speed.unwrap() - 25.0 / 30.0).abs() < 1e-9);
        assert!((at_s(12.0).distance.unwrap() - 10.0).abs() < 1e-9);
        assert_eq!(at_s(35.0).speed, Some(0.0));
        assert_eq!(at_s(35.0).distance, Some(25.0));
        assert!((at_s(50.0).speed.unwrap() - 1.25).abs() < 1e-9);
        assert!((at_s(50.0).distance.unwrap() - 37.5).abs() < 1e-9);
        assert!((at_s(60.0).distance.unwrap() - 50.0).abs() < 1e-9);
        // Stroke rate as cadence, and strokes per length, through each
        // length but not at the wall.
        assert_eq!(at_s(12.0).cadence, Some(36.0));
        assert_eq!(at_s(35.0).cadence, None);
        let strokes = raw
            .fields
            .iter()
            .find(|f| f.key == "strokes_per_length")
            .unwrap();
        assert!(strokes.points.contains(&(12.0, 18.0)));
        assert!(!strokes.points.iter().any(|(t, _)| *t == 35.0));

        // The stream holds steady over each length; the rest is not moving.
        let n = crate::normalise::normalise(&raw);
        let speed = n.streams.get(harrier_core::Channel::Speed).unwrap();
        assert!(speed[1..30].iter().all(|v| (v - 25.0 / 30.0).abs() < 1e-6));
        assert!(speed[31..40].iter().all(|v| *v == 0.0));
        let moving = n.streams.get(harrier_core::Channel::Moving).unwrap();
        assert_eq!((moving[20], moving[35]), (1.0, 0.0));
    }

    #[test]
    fn pool_lengths_fall_back_on_average_speed() {
        let t0 = Utc.with_ymd_and_hms(2025, 5, 1, 7, 0, 0).unwrap();
        let messages = [
            length(t0, 0, 20, "active", 1.1),
            length(t0, 20, 50, "active", 0.9),
        ];
        let lengths = pool_lengths(t0, messages.iter(), None);
        assert!((lengths[0].speed - 1.1).abs() < 1e-9);
        assert!((lengths[1].before_m - 22.0).abs() < 1e-9);
        assert_eq!(pool_reading(&lengths, 51.0), None);
    }

    #[test]
    fn pool_lengths_written_in_batches_keep_their_own_times() {
        // A Forerunner 945 stamps every length of a batch as the batch is
        // written, minutes after most of them ended.
        let t0 = Utc.with_ymd_and_hms(2025, 5, 1, 7, 0, 0).unwrap();
        let batched = |from, to, kind| stamped_length(t0, from, to, kind, 1.0, 240);
        let messages = [
            batched(0, 25, "active"),
            batched(25, 35, "idle"),
            batched(35, 55, "active"),
        ];
        let lengths = pool_lengths(t0, messages.iter(), Some(25.0));
        let spans: Vec<_> = lengths.iter().map(|l| (l.start_s, l.end_s)).collect();
        assert_eq!(spans, vec![(0.0, 25.0), (25.0, 35.0), (35.0, 55.0)]);
        assert!((lengths[0].speed - 1.0).abs() < 1e-9);
        assert!((lengths[2].speed - 1.25).abs() < 1e-9);
    }

    #[test]
    fn swims_without_lengths_keep_their_records() {
        let mut samples = vec![RawSample {
            t: 0.0,
            speed: Some(1.0),
            ..RawSample::default()
        }];
        apply_pool_lengths(&mut samples, &[]);
        assert_eq!(samples[0].speed, Some(1.0));
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse(b"not a fit file at all").is_err());
    }
}
