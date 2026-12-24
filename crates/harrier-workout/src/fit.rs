//! FIT workout files, for loading a workout onto a watch or bike computer.
//!
//! The file holds a `file_id` (type workout), a `workout` and one
//! `workout_step` per step, with repeat blocks as "repeat until steps
//! complete" steps that point back to their first step. Targets are
//! resolved on the planned date and written as custom ranges (power and
//! heart rate with FIT's offsets, speed in mm/s), so the device follows
//! the athlete's own numbers; zones, percentages and ramps become those
//! ranges. Cadence rides along as a secondary target, or the only one.

use chrono::{DateTime, Utc};
use harrier_core::Sport;

use crate::model::{StepIntensity, StepLength, Workout, WorkoutItem, WorkoutStep};
use crate::resolve::{Context, Measure};

const FILE_ID: u16 = 0;
const WORKOUT: u16 = 26;
const WORKOUT_STEP: u16 = 27;

/// Seconds between the Unix and FIT epochs (1989-12-31).
const FIT_EPOCH: i64 = 631_065_600;
const PROFILE_VERSION: u16 = 2140;

// Base types.
const ENUM: u8 = 0x00;
const STRING: u8 = 0x07;
const UINT16: u8 = 0x84;
const UINT32: u8 = 0x86;
const UINT32Z: u8 = 0x8C;

// Duration types.
const DURATION_TIME: u8 = 0;
const DURATION_DISTANCE: u8 = 1;
const DURATION_OPEN: u8 = 5;
const DURATION_REPEAT: u8 = 6;
const DURATION_REPS: u8 = 29;

// Target types.
const TARGET_SPEED: u8 = 0;
const TARGET_HR: u8 = 1;
const TARGET_OPEN: u8 = 2;
const TARGET_CADENCE: u8 = 3;
const TARGET_POWER: u8 = 4;

enum Value {
    Enum(u8),
    U16(u16),
    U32(u32),
    U32z(u32),
    Str(String),
}

impl Value {
    fn base(&self) -> u8 {
        match self {
            Value::Enum(_) => ENUM,
            Value::U16(_) => UINT16,
            Value::U32(_) => UINT32,
            Value::U32z(_) => UINT32Z,
            Value::Str(_) => STRING,
        }
    }

    fn bytes(&self) -> Vec<u8> {
        match self {
            Value::Enum(v) => vec![*v],
            Value::U16(v) => v.to_le_bytes().to_vec(),
            Value::U32(v) | Value::U32z(v) => v.to_le_bytes().to_vec(),
            Value::Str(s) => {
                // At most 254 bytes on a character boundary, then a null.
                let mut end = s.len().min(254);
                while !s.is_char_boundary(end) {
                    end -= 1;
                }
                let mut b = s.as_bytes()[..end].to_vec();
                b.push(0);
                b
            }
        }
    }
}

/// Appends a definition and a data message for `fields`, local type 0.
fn message(out: &mut Vec<u8>, global: u16, fields: &[(u8, Value)]) {
    out.push(0x40);
    out.push(0);
    out.push(0); // little-endian
    out.extend_from_slice(&global.to_le_bytes());
    out.push(fields.len() as u8);
    let data: Vec<Vec<u8>> = fields.iter().map(|(_, v)| v.bytes()).collect();
    for ((num, v), d) in fields.iter().zip(&data) {
        out.extend_from_slice(&[*num, d.len() as u8, v.base()]);
    }
    out.push(0x00);
    for d in data {
        out.extend(d);
    }
}

const CRC_TABLE: [u16; 16] = [
    0x0000, 0xCC01, 0xD801, 0x1400, 0xF001, 0x3C00, 0x2800, 0xE401, 0xA001, 0x6C00, 0x7800, 0xB401,
    0x5000, 0x9C01, 0x8801, 0x4400,
];

/// FIT's CRC-16.
pub fn crc(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0u16, |mut crc, &b| {
        for nibble in [b & 0x0F, b >> 4] {
            let tmp = CRC_TABLE[(crc & 0xF) as usize];
            crc = (crc >> 4) & 0x0FFF;
            crc = crc ^ tmp ^ CRC_TABLE[nibble as usize];
        }
        crc
    })
}

fn sport_codes(sport: Sport, sub_sport: Option<&str>) -> (u8, u8) {
    let sport_code = match sport {
        Sport::Run => 1,
        Sport::Bike => 2,
        Sport::Swim => 5,
        Sport::Strength => 10,
        Sport::Walk => 11,
        Sport::Ski => 12,
        Sport::Row => 15,
        Sport::Hike => 17,
        Sport::Other => 0,
    };
    let sub = match (sport, sub_sport) {
        (_, Some("treadmill")) => 1,
        (_, Some("trail")) => 3,
        (_, Some("track")) => 4,
        (_, Some("indoor_cycling")) => 6,
        (_, Some("road")) => 7,
        (_, Some("mountain")) => 8,
        (_, Some("lap_swimming")) => 17,
        (_, Some("open_water")) => 18,
        (Sport::Strength, _) => 20,
        _ => 0,
    };
    (sport_code, sub)
}

fn intensity_code(i: StepIntensity) -> u8 {
    match i {
        StepIntensity::Active => 0,
        StepIntensity::Rest => 1,
        StepIntensity::Warmup => 2,
        StepIntensity::Cooldown => 3,
        StepIntensity::Recovery => 4,
    }
}

/// A target as FIT's type and custom low and high values. Absolute power
/// is written as watts + 1000 and heart rate as bpm + 100: FIT reads
/// smaller values as percentages of FTP and of maximum heart rate.
fn target(ctx: &Context, step: &WorkoutStep) -> Option<(u8, u32, u32)> {
    let t = ctx.resolve(step.target.as_ref()?)?;
    let (lo, hi) = (t.range.low, t.range.high);
    match t.measure {
        Measure::Power => Some((
            TARGET_POWER,
            lo.round() as u32 + 1000,
            hi.round() as u32 + 1000,
        )),
        Measure::HeartRate => Some((TARGET_HR, lo.round() as u32 + 100, hi.round() as u32 + 100)),
        Measure::Speed => Some((
            TARGET_SPEED,
            (lo * 1000.0).round() as u32,
            (hi * 1000.0).round() as u32,
        )),
        Measure::Rpe | Measure::Rir | Measure::Weight => None,
    }
}

struct Steps<'a> {
    ctx: &'a Context<'a>,
    out: Vec<Vec<(u8, Value)>>,
}

impl Steps<'_> {
    fn items(&mut self, items: &[WorkoutItem]) {
        for item in items {
            match item {
                WorkoutItem::Step(s) => self.step(s),
                WorkoutItem::Block(b) => {
                    let first = self.out.len();
                    self.items(&b.items);
                    if b.repeat > 1 && self.out.len() > first {
                        let index = self.out.len() as u16;
                        self.out.push(vec![
                            (254, Value::U16(index)),
                            (1, Value::Enum(DURATION_REPEAT)),
                            (2, Value::U32(first as u32)),
                            (3, Value::Enum(TARGET_OPEN)),
                            (4, Value::U32(b.repeat)),
                        ]);
                    }
                }
            }
        }
    }

    fn step(&mut self, s: &WorkoutStep) {
        let index = self.out.len() as u16;
        let mut fields = vec![(254, Value::U16(index))];
        if let Some(label) = s.label.as_deref().filter(|l| !l.is_empty()) {
            fields.push((0, Value::Str(label.to_string())));
        }
        let (duration_type, duration_value) = match s.length {
            StepLength::Time { seconds } => {
                (DURATION_TIME, Some((seconds * 1000.0).round() as u32))
            }
            StepLength::Distance { metres } => {
                (DURATION_DISTANCE, Some((metres * 100.0).round() as u32))
            }
            StepLength::Reps { reps } => (DURATION_REPS, Some(reps)),
            StepLength::Open => (DURATION_OPEN, None),
        };
        fields.push((1, Value::Enum(duration_type)));
        if let Some(v) = duration_value {
            fields.push((2, Value::U32(v)));
        }
        let cadence = s
            .cadence
            .map(|c| (TARGET_CADENCE, c.low.round() as u32, c.high.round() as u32));
        let (primary, secondary) = match target(self.ctx, s) {
            Some(t) => (Some(t), cadence),
            None => (cadence, None),
        };
        match primary {
            Some((kind, lo, hi)) => fields.extend([
                (3, Value::Enum(kind)),
                (4, Value::U32(0)),
                (5, Value::U32(lo)),
                (6, Value::U32(hi)),
            ]),
            None => fields.push((3, Value::Enum(TARGET_OPEN))),
        }
        fields.push((7, Value::Enum(intensity_code(s.intensity))));
        if let Some(note) = s.note.as_deref().filter(|n| !n.is_empty()) {
            fields.push((8, Value::Str(note.to_string())));
        }
        if let Some((kind, lo, hi)) = secondary {
            fields.extend([
                (19, Value::Enum(kind)),
                (20, Value::U32(0)),
                (21, Value::U32(lo)),
                (22, Value::U32(hi)),
            ]);
        }
        self.out.push(fields);
    }
}

/// The workout as a FIT workout file, targets resolved in `ctx`.
pub fn encode(w: &Workout, ctx: &Context, created: DateTime<Utc>) -> Vec<u8> {
    let ctx = Context {
        sport: w.sport,
        sub_sport: w.sub_sport.as_deref(),
        ..*ctx
    };
    let mut steps = Steps {
        ctx: &ctx,
        out: Vec::new(),
    };
    steps.items(&w.items);

    let mut data = Vec::new();
    let created = (created.timestamp() - FIT_EPOCH).max(0) as u32;
    message(
        &mut data,
        FILE_ID,
        &[
            (0, Value::Enum(5)),
            (1, Value::U16(255)),
            (2, Value::U16(0)),
            (3, Value::U32z(created.max(1))),
            (4, Value::U32(created)),
        ],
    );
    let (sport, sub) = sport_codes(w.sport, w.sub_sport.as_deref());
    let mut workout = vec![
        (4, Value::Enum(sport)),
        (11, Value::Enum(sub)),
        (6, Value::U16(steps.out.len() as u16)),
        (8, Value::Str(w.name.clone())),
    ];
    if let Some(pool) = w.pool_length_m.filter(|_| w.sport == Sport::Swim) {
        workout.push((14, Value::U16((pool * 100.0).round() as u16)));
        workout.push((15, Value::Enum(0)));
    }
    message(&mut data, WORKOUT, &workout);
    for fields in steps.out {
        message(&mut data, WORKOUT_STEP, &fields);
    }

    let mut out = Vec::with_capacity(data.len() + 16);
    out.push(14);
    out.push(0x20);
    out.extend_from_slice(&PROFILE_VERSION.to_le_bytes());
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(b".FIT");
    let header_crc = crc(&out);
    out.extend_from_slice(&header_crc.to_le_bytes());
    out.extend(data);
    let file_crc = crc(&out);
    out.extend_from_slice(&file_crc.to_le_bytes());
    out
}

/// A file name for a workout: "<date> <name>.fit" without characters file
/// systems refuse.
pub fn file_name(date: chrono::NaiveDate, name: &str) -> String {
    let clean: String = name
        .chars()
        .map(|c| {
            if "/\\:*?\"<>|".contains(c) || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .collect();
    format!("{date} {}.fit", clean.trim())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::tests::{day, profile};
    use crate::text::parse_steps;
    use fitparser::profile::MesgNum;

    fn workout(sport: Sport, text: &str) -> Workout {
        Workout {
            name: "Threshold 4×8".into(),
            sport,
            sub_sport: None,
            description: String::new(),
            pool_length_m: None,
            items: parse_steps(text, sport).unwrap(),
        }
    }

    fn field<'a>(r: &'a fitparser::FitDataRecord, name: &str) -> Option<&'a fitparser::Value> {
        r.fields()
            .iter()
            .find(|f| f.name() == name)
            .map(|f| f.value())
    }

    #[test]
    fn crc_matches_the_reference() {
        // FIT's CRC is CRC-16/ARC; this is its standard check value.
        assert_eq!(crc(b"123456789"), 0xBB3D);
    }

    #[test]
    fn writes_a_file_fit_readers_accept() {
        let p = profile();
        let ctx = Context::new(&p, Sport::Bike, day());
        let w = workout(
            Sport::Bike,
            "Warmup\n- 10m ramp 50-75%\n\nMain 4x\n- 8m 95-105% CP 90-100rpm\n- Recover 3m Z1\n\n- lap \"spin out\"",
        );
        let bytes = encode(
            &w,
            &ctx,
            DateTime::from_timestamp(1_767_225_600, 0).unwrap(),
        );
        let records = fitparser::from_bytes(&bytes).expect("a valid FIT file");
        let kinds: Vec<MesgNum> = records.iter().map(|r| r.kind()).collect();
        assert_eq!(kinds[0], MesgNum::FileId);
        assert_eq!(kinds[1], MesgNum::Workout);
        let steps: Vec<_> = records
            .iter()
            .filter(|r| r.kind() == MesgNum::WorkoutStep)
            .collect();
        // warm-up, work, recover, repeat, lap
        assert_eq!(steps.len(), 5);
        let workout = &records[1];
        assert_eq!(
            field(workout, "wkt_name").map(|v| v.to_string()),
            Some("Threshold 4×8".into())
        );
        // Over 1000 is watts plus 1000; under is % of FTP.
        let work = steps[1];
        assert_eq!(
            field(work, "custom_target_power_low").map(|v| v.to_string()),
            Some("1247".into())
        );
        let repeat = steps[3];
        assert_eq!(
            field(repeat, "duration_type").map(|v| v.to_string()),
            Some("repeat_until_steps_cmplt".into())
        );
    }

    #[test]
    fn swims_carry_their_pool_and_file_names_are_safe() {
        let p = profile();
        let mut w = workout(Sport::Swim, "Main 4x\n- 100mtr RPE 6\n- Rest 15s");
        w.pool_length_m = Some(25.0);
        let bytes = encode(&w, &Context::new(&p, Sport::Swim, day()), Utc::now());
        assert!(fitparser::from_bytes(&bytes).is_ok());
        assert_eq!(
            file_name(day(), "4×8: hard/fast"),
            "2026-03-01 4×8- hard-fast.fit"
        );
    }
}
