//! The workout text format, close to intervals.icu's:
//!
//! ```text
//! Warmup
//! - 10m ramp 50-75% FTP
//!
//! Main 4x
//! - 8m 95-105% CP 90-100rpm
//! - Recover 3m Z1
//!   Sprints 3x
//!     - 10s 150% CP
//!     - 50s Z1
//!
//! - 20m Z2 HR "steady"
//! ```
//!
//! A line that does not start with `-` opens a block: its label, then
//! `Nx` to repeat it. A top-level block takes the lines after it until a
//! blank line or the next top-level block; a nested block (indented) takes
//! the lines indented more than its own line.
//!
//! A step is `- [label] length [ramp] [target] [cadence] [#intensity]
//! ["note"]`:
//!
//! - length: `1h30m`, `90s`, `5km`, `400mtr`, `2mi`, `100yd`, `8reps`, or
//!   `lap` (until the lap button);
//! - target: `Z2` or `Z2-Z3` with `HR`, `Pace` or `Power`; `75%` or
//!   `70-80%` with `FTP`, `CP`, `CP30`, `LTHR`, `MaxHR`, `HRR`, `AeT`,
//!   `AeTPower`, `Pace`, `AeTPace`; `250w`; `150bpm`; `4:30/km`, `7:00/mi`
//!   or `1:40/100m`; `30km/h`, `4m/s`; `RPE 7`; `RIR 2` (reps in
//!   reserve); `60kg`;
//! - cadence `90rpm`; intensity `#warmup`, `#cooldown`, `#recovery`,
//!   `#rest`, `#active`.
//!
//! A label holding a word that reads as a length goes in brackets:
//! `- [Hill 30s] 30s Z5`. Zones and percentages without a kind take the
//! sport's default (power and FTP for rides; HR and threshold pace for
//! foot sports and swims). A step's intensity defaults to its section's
//! (`Warmup`, `Cooldown`), or recovery and rest for steps labelled so.
//!
//! [`print_steps`] writes every field back, so text and the step editor
//! are two views of one model: `parse_steps(print_steps(x)) == x`.

use harrier_core::{DerivedRef, Sport, ThresholdKind, ZoneKind, ZoneRef};

use crate::model::{
    StepIntensity, StepLength, StepTarget, TargetKind, ValueRange, WorkoutBlock, WorkoutItem,
    WorkoutStep,
};

/// A line that could not be read.
#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    thiserror::Error,
    serde::Serialize,
    serde::Deserialize,
    specta::Type,
)]
#[error("line {line}: {message}")]
pub struct ParseError {
    /// From 1.
    pub line: usize,
    pub message: String,
}

const METRES_PER_MILE: f64 = 1609.344;
const METRES_PER_YARD: f64 = 0.9144;
const KG_PER_LB: f64 = 0.453_592_37;

/// Reference names, as printed first, then aliases.
const REFS: &[(ZoneRef, &[&str])] = &[
    (ZoneRef::Threshold(ThresholdKind::Ftp), &["FTP"]),
    (ZoneRef::Threshold(ThresholdKind::Cp), &["CP"]),
    (ZoneRef::Derived(DerivedRef::Cp30), &["CP30"]),
    (ZoneRef::Threshold(ThresholdKind::Lthr), &["LTHR"]),
    (ZoneRef::Threshold(ThresholdKind::MaxHr), &["MaxHR", "HR"]),
    (ZoneRef::Derived(DerivedRef::Hrr), &["HRR"]),
    (ZoneRef::Threshold(ThresholdKind::RestHr), &["RestHR"]),
    (ZoneRef::Threshold(ThresholdKind::AetHr), &["AeT", "AeTHR"]),
    (ZoneRef::Threshold(ThresholdKind::AetPower), &["AeTPower"]),
    (ZoneRef::Threshold(ThresholdKind::ThresholdPace), &["Pace"]),
    (ZoneRef::Threshold(ThresholdKind::AetPace), &["AeTPace"]),
    (ZoneRef::Threshold(ThresholdKind::WPrime), &["WPrime"]),
];

const ZONE_KINDS: &[(ZoneKind, &str)] = &[
    (ZoneKind::Power, "Power"),
    (ZoneKind::Hr, "HR"),
    (ZoneKind::Pace, "Pace"),
];

/// The zone kind a bare `Z2` means for a sport.
pub fn default_zone_kind(sport: Sport) -> ZoneKind {
    match sport {
        Sport::Bike | Sport::Row | Sport::Ski | Sport::Other => ZoneKind::Power,
        _ => ZoneKind::Hr,
    }
}

/// What a bare `75%` is a percentage of for a sport.
pub fn default_ref(sport: Sport) -> ZoneRef {
    match sport {
        Sport::Run | Sport::Walk | Sport::Hike | Sport::Swim => {
            ZoneRef::Threshold(ThresholdKind::ThresholdPace)
        }
        _ => ZoneRef::Threshold(ThresholdKind::Ftp),
    }
}

/// The intensity a section's label implies for its steps.
fn section_intensity(label: Option<&str>) -> Option<StepIntensity> {
    let l = label?.to_ascii_lowercase();
    if l.contains("warm") {
        Some(StepIntensity::Warmup)
    } else if l.contains("cool") {
        Some(StepIntensity::Cooldown)
    } else {
        None
    }
}

/// The intensity a step gets when the text does not say.
fn inferred_intensity(label: Option<&str>, section: Option<StepIntensity>) -> StepIntensity {
    let l = label.unwrap_or("").to_ascii_lowercase();
    if l.starts_with("rest") {
        StepIntensity::Rest
    } else if l.starts_with("recover") {
        StepIntensity::Recovery
    } else {
        section.unwrap_or_default()
    }
}

// ---- parsing ---------------------------------------------------------------

struct OpenBlock {
    indent: usize,
    block: WorkoutBlock,
}

/// Reads workout text for `sport` into items.
pub fn parse_steps(text: &str, sport: Sport) -> Result<Vec<WorkoutItem>, ParseError> {
    let mut root: Vec<WorkoutItem> = Vec::new();
    let mut stack: Vec<OpenBlock> = Vec::new();
    for (n, raw) in text.lines().enumerate() {
        let err = |message: String| ParseError {
            line: n + 1,
            message,
        };
        let trimmed = raw.trim_end();
        if trimmed.trim().is_empty() {
            close(&mut stack, &mut root, 0);
            continue;
        }
        let indent = trimmed.len() - trimmed.trim_start().len();
        let body = trimmed.trim_start();
        if let Some(step) = body.strip_prefix('-') {
            close_nested(&mut stack, &mut root, indent);
            let section = stack
                .iter()
                .rev()
                .find_map(|b| section_intensity(b.block.label.as_deref()));
            let step = parse_step(step, sport, section).map_err(err)?;
            push(&mut stack, &mut root, WorkoutItem::Step(step));
        } else {
            close_nested(&mut stack, &mut root, indent);
            if indent == 0 {
                close(&mut stack, &mut root, 0);
            }
            stack.push(OpenBlock {
                indent,
                block: parse_header(body),
            });
        }
    }
    close(&mut stack, &mut root, 0);
    Ok(root)
}

/// Closes nested blocks that a line at `indent` is not inside.
fn close_nested(stack: &mut Vec<OpenBlock>, root: &mut Vec<WorkoutItem>, indent: usize) {
    while stack
        .last()
        .is_some_and(|b| b.indent > 0 && indent <= b.indent)
    {
        pop(stack, root);
    }
}

/// Closes every block down to `keep` open ones.
fn close(stack: &mut Vec<OpenBlock>, root: &mut Vec<WorkoutItem>, keep: usize) {
    while stack.len() > keep {
        pop(stack, root);
    }
}

fn pop(stack: &mut Vec<OpenBlock>, root: &mut Vec<WorkoutItem>) {
    if let Some(b) = stack.pop() {
        push(stack, root, WorkoutItem::Block(b.block));
    }
}

fn push(stack: &mut [OpenBlock], root: &mut Vec<WorkoutItem>, item: WorkoutItem) {
    match stack.last_mut() {
        Some(b) => b.block.items.push(item),
        None => root.push(item),
    }
}

fn parse_header(body: &str) -> WorkoutBlock {
    let (label, repeat) = match body.rsplit_once(char::is_whitespace) {
        Some((rest, last)) if repeat_count(last).is_some() => (rest.trim(), repeat_count(last)),
        _ if repeat_count(body).is_some() => ("", repeat_count(body)),
        _ => (body.trim(), None),
    };
    WorkoutBlock {
        label: (!label.is_empty()).then(|| label.to_string()),
        repeat: repeat.unwrap_or(1),
        items: Vec::new(),
    }
}

fn repeat_count(word: &str) -> Option<u32> {
    word.strip_suffix(['x', 'X'])?.parse().ok()
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Word(String),
    Quoted(String),
    Bracket(String),
}

fn tokenize(s: &str) -> Result<Vec<Tok>, String> {
    let mut out = Vec::new();
    let mut chars = s.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
        } else if c == '"' {
            chars.next();
            let mut text = String::new();
            loop {
                match chars.next() {
                    Some('\\') => text.extend(chars.next()),
                    Some('"') => break,
                    Some(ch) => text.push(ch),
                    None => return Err("a note is missing its closing quote".into()),
                }
            }
            out.push(Tok::Quoted(text));
        } else if c == '[' {
            chars.next();
            let mut text = String::new();
            loop {
                match chars.next() {
                    Some(']') => break,
                    Some(ch) => text.push(ch),
                    None => return Err("a label is missing its closing bracket".into()),
                }
            }
            out.push(Tok::Bracket(text));
        } else {
            let mut word = String::new();
            while let Some(&ch) = chars.peek() {
                if ch.is_whitespace() {
                    break;
                }
                word.push(ch);
                chars.next();
            }
            out.push(Tok::Word(word));
        }
    }
    Ok(out)
}

fn parse_step(
    text: &str,
    sport: Sport,
    section: Option<StepIntensity>,
) -> Result<WorkoutStep, String> {
    let toks = tokenize(text)?;
    let mut i = 0;
    let mut label: Option<String> = None;
    if let Some(Tok::Bracket(l)) = toks.first() {
        label = Some(l.clone());
        i = 1;
    } else {
        let mut words = Vec::new();
        while let Some(Tok::Word(w)) = toks.get(i) {
            if parse_length(w).is_some() {
                break;
            }
            words.push(w.as_str());
            i += 1;
        }
        if !words.is_empty() {
            label = Some(words.join(" "));
        }
    }
    let length = match toks.get(i) {
        Some(Tok::Word(w)) => parse_length(w).ok_or_else(|| format!("unknown length \"{w}\""))?,
        _ => return Err("a step needs a length, such as 10m, 5km, 8reps or lap".into()),
    };
    i += 1;

    let mut ramp = false;
    let mut target: Option<StepTarget> = None;
    let mut cadence = None;
    let mut intensity = None;
    let mut note = None;
    let mut set_target = |t: (TargetKind, ValueRange)| -> Result<(), String> {
        if target.is_some() {
            return Err("a step has one target".into());
        }
        target = Some(StepTarget {
            kind: t.0,
            range: t.1,
            ramp: false,
        });
        Ok(())
    };
    while let Some(tok) = toks.get(i) {
        i += 1;
        let w = match tok {
            Tok::Quoted(q) => {
                note = Some(q.clone());
                continue;
            }
            Tok::Bracket(b) => return Err(format!("unexpected label [{b}]")),
            Tok::Word(w) => w.as_str(),
        };
        let next = match toks.get(i) {
            Some(Tok::Word(n)) => Some(n.as_str()),
            _ => None,
        };
        let lower = w.to_ascii_lowercase();
        if lower == "ramp" {
            ramp = true;
        } else if let Some(tag) = w.strip_prefix('#') {
            intensity = Some(
                StepIntensity::ALL
                    .into_iter()
                    .find(|k| k.as_str().eq_ignore_ascii_case(tag))
                    .ok_or_else(|| format!("unknown intensity #{tag}"))?,
            );
        } else if lower == "rpe" {
            let r = next
                .and_then(parse_range)
                .ok_or("RPE needs a value, such as RPE 7")?;
            i += 1;
            set_target((TargetKind::Rpe, r))?;
        } else if let Some(r) = lower.strip_prefix("rpe").and_then(parse_range) {
            set_target((TargetKind::Rpe, r))?;
        } else if lower == "rir" {
            let r = next
                .and_then(parse_range)
                .ok_or("RIR needs a value, such as RIR 2")?;
            i += 1;
            set_target((TargetKind::Rir, r))?;
        } else if let Some(r) = lower.strip_prefix("rir").and_then(parse_range) {
            set_target((TargetKind::Rir, r))?;
        } else if let Some(r) = with_suffix(&lower, &["rpm", "spm"]) {
            cadence = Some(r);
        } else if let Some(r) = parse_zones(w) {
            let kind = match next.and_then(zone_kind_named) {
                Some(k) => {
                    i += 1;
                    k
                }
                None => default_zone_kind(sport),
            };
            set_target((TargetKind::Zone { zone_kind: kind }, r))?;
        } else if let Some(r) = w.strip_suffix('%').and_then(parse_range) {
            let of = match next.and_then(ref_named) {
                Some(r) => {
                    i += 1;
                    r
                }
                None => default_ref(sport),
            };
            set_target((TargetKind::Percent { of }, r))?;
        } else if let Some(r) = with_suffix(&lower, &["w"]) {
            set_target((TargetKind::Power, r))?;
        } else if let Some(r) = with_suffix(&lower, &["bpm"]) {
            set_target((TargetKind::HeartRate, r))?;
        } else if let Some(r) = parse_speed(&lower) {
            if next.is_some_and(|n| n.eq_ignore_ascii_case("pace")) {
                i += 1;
            }
            set_target((TargetKind::Speed, r))?;
        } else if let Some(r) = with_suffix(&lower, &["kg"]) {
            set_target((TargetKind::Weight, r))?;
        } else if let Some(r) = with_suffix(&lower, &["lb"]) {
            set_target((TargetKind::Weight, r.scaled(KG_PER_LB)))?;
        } else {
            return Err(format!("unknown \"{w}\""));
        }
    }
    if let Some(t) = target.as_mut() {
        t.ramp = ramp;
    } else if ramp {
        return Err("ramp needs a target, such as ramp 50-75%".into());
    }
    let intensity = intensity.unwrap_or_else(|| inferred_intensity(label.as_deref(), section));
    Ok(WorkoutStep {
        label,
        length,
        intensity,
        target,
        cadence,
        note,
    })
}

fn number(s: &str) -> Option<f64> {
    let first = s.chars().next()?;
    if !(first.is_ascii_digit() || first == '.') {
        return None;
    }
    s.parse::<f64>().ok().filter(|v| v.is_finite() && *v >= 0.0)
}

/// `a` or `a-b`; `low` is the smaller.
fn parse_range(s: &str) -> Option<ValueRange> {
    let (a, b) = match s.split_once('-') {
        Some((a, b)) => (number(a)?, number(b)?),
        None => {
            let v = number(s)?;
            (v, v)
        }
    };
    Some(ValueRange {
        low: a.min(b),
        high: a.max(b),
    })
}

fn with_suffix(lower: &str, suffixes: &[&str]) -> Option<ValueRange> {
    suffixes
        .iter()
        .find_map(|sfx| lower.strip_suffix(sfx).and_then(parse_range))
}

fn parse_zones(w: &str) -> Option<ValueRange> {
    let rest = w.strip_prefix(['Z', 'z'])?;
    let (a, b) = match rest.split_once('-') {
        Some((a, b)) => (number(a)?, number(b.trim_start_matches(['Z', 'z']))?),
        None => {
            let v = number(rest)?;
            (v, v)
        }
    };
    Some(ValueRange {
        low: a.min(b),
        high: a.max(b),
    })
}

fn zone_kind_named(w: &str) -> Option<ZoneKind> {
    ZONE_KINDS
        .iter()
        .find(|(_, n)| n.eq_ignore_ascii_case(w))
        .map(|(k, _)| *k)
}

fn ref_named(w: &str) -> Option<ZoneRef> {
    REFS.iter()
        .find(|(_, names)| names.iter().any(|n| n.eq_ignore_ascii_case(w)))
        .map(|(r, _)| *r)
}

fn ref_name(r: ZoneRef) -> &'static str {
    REFS.iter()
        .find(|(x, _)| *x == r)
        .map_or("FTP", |(_, names)| names[0])
}

/// A length word: `1h30m`, `90s`, `5km`, `400mtr`, `2mi`, `100yd`,
/// `8reps` or `lap`.
fn parse_length(w: &str) -> Option<StepLength> {
    let l = w.to_ascii_lowercase();
    if l == "lap" {
        return Some(StepLength::Open);
    }
    if let Some(n) = l.strip_suffix("reps").or_else(|| l.strip_suffix("rep")) {
        return n.parse().ok().map(|reps| StepLength::Reps { reps });
    }
    for (sfx, k) in [
        ("km", 1000.0),
        ("mtr", 1.0),
        ("mi", METRES_PER_MILE),
        ("yd", METRES_PER_YARD),
    ] {
        if let Some(v) = l.strip_suffix(sfx).and_then(number) {
            return Some(StepLength::Distance { metres: v * k });
        }
    }
    parse_time(&l).map(|seconds| StepLength::Time { seconds })
}

/// `1h30m20s`, each unit at most once and in that order.
fn parse_time(l: &str) -> Option<f64> {
    let mut total = 0.0;
    let mut rest = l;
    let mut units = ['h', 'm', 's'].iter();
    let mut any = false;
    while !rest.is_empty() {
        let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.'))?;
        let v = number(&rest[..end])?;
        let unit = rest[end..].chars().next()?;
        units.by_ref().find(|u| **u == unit)?;
        total += v * match unit {
            'h' => 3600.0,
            'm' => 60.0,
            _ => 1.0,
        };
        rest = &rest[end + 1..];
        any = true;
    }
    any.then_some(total)
}

/// Pace (`4:30/km`, `4:20-4:40/km`, `7:00/mi`, `1:40/100m`, `1:30/100yd`)
/// or speed (`30km/h`, `18mph`, `4m/s`), as m/s.
fn parse_speed(lower: &str) -> Option<ValueRange> {
    for (sfx, k) in [
        ("km/h", 1.0 / 3.6),
        ("kph", 1.0 / 3.6),
        ("mph", METRES_PER_MILE / 3600.0),
        ("m/s", 1.0),
    ] {
        if let Some(r) = lower.strip_suffix(sfx).and_then(parse_range) {
            return Some(r.scaled(k));
        }
    }
    let (paces, per) = lower.rsplit_once('/')?;
    let metres = match per {
        "km" => 1000.0,
        "mi" => METRES_PER_MILE,
        "100m" => 100.0,
        "100yd" => 100.0 * METRES_PER_YARD,
        _ => return None,
    };
    let speed = |p: &str| -> Option<f64> {
        let secs = parse_clock(p)?;
        (secs > 0.0).then(|| metres / secs)
    };
    let (a, b) = match paces.split_once('-') {
        Some((a, b)) => (speed(a)?, speed(b)?),
        None => {
            let v = speed(paces)?;
            (v, v)
        }
    };
    Some(ValueRange {
        low: a.min(b),
        high: a.max(b),
    })
}

/// `m:ss` or `h:mm:ss`, seconds possibly fractional.
fn parse_clock(s: &str) -> Option<f64> {
    let parts: Vec<&str> = s.split(':').collect();
    if parts.len() < 2 || parts.len() > 3 {
        return None;
    }
    parts
        .iter()
        .try_fold(0.0, |acc, p| Some(acc * 60.0 + number(p)?))
}

// ---- printing --------------------------------------------------------------

/// Writes items as text for `sport`; [`parse_steps`] reads it back.
pub fn print_steps(items: &[WorkoutItem], sport: Sport) -> String {
    let mut lines = Vec::new();
    for (i, item) in items.iter().enumerate() {
        match item {
            WorkoutItem::Step(s) => lines.push(format!("- {}", step_text(s, sport, None))),
            WorkoutItem::Block(b) => {
                print_block(b, 0, sport, None, &mut lines);
                if i + 1 < items.len() {
                    lines.push(String::new());
                }
            }
        }
    }
    lines.join("\n")
}

/// A top-level block (`indent` 0) lists its steps at its own indent; a
/// nested one, two deeper.
fn print_block(
    b: &WorkoutBlock,
    indent: usize,
    sport: Sport,
    section: Option<StepIntensity>,
    lines: &mut Vec<String>,
) {
    let pad = |n: usize| " ".repeat(n);
    lines.push(format!("{}{}", pad(indent), header_text(b)));
    let section = section_intensity(b.label.as_deref()).or(section);
    let child = if indent == 0 { 0 } else { indent + 2 };
    for item in &b.items {
        match item {
            WorkoutItem::Step(s) => {
                lines.push(format!("{}- {}", pad(child), step_text(s, sport, section)))
            }
            WorkoutItem::Block(inner) => print_block(inner, indent + 2, sport, section, lines),
        }
    }
}

fn header_text(b: &WorkoutBlock) -> String {
    let label = b
        .label
        .as_deref()
        .map(|l| {
            l.replace('\n', " ")
                .trim()
                .trim_start_matches('-')
                .trim()
                .to_string()
        })
        .unwrap_or_default();
    let ambiguous = label
        .rsplit(char::is_whitespace)
        .next()
        .is_some_and(|w| repeat_count(w).is_some());
    match (label.is_empty(), b.repeat) {
        (true, n) => format!("{n}x"),
        (false, 1) if !ambiguous => label,
        (false, n) => format!("{label} {n}x"),
    }
}

fn step_text(s: &WorkoutStep, sport: Sport, section: Option<StepIntensity>) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(l) = s.label.as_deref() {
        parts.push(label_text(l));
    }
    parts.push(length_text(s.length));
    if let Some(t) = &s.target {
        if t.ramp {
            parts.push("ramp".into());
        }
        parts.push(target_text(t, sport));
    }
    if let Some(c) = &s.cadence {
        parts.push(format!("{}rpm", range_text(c)));
    }
    if s.intensity != inferred_intensity(s.label.as_deref(), section) {
        parts.push(format!("#{}", s.intensity.as_str()));
    }
    if let Some(n) = &s.note {
        parts.push(format!(
            "\"{}\"",
            n.replace('\\', "\\\\").replace('"', "\\\"")
        ));
    }
    parts.join(" ")
}

/// A label as is when it reads back the same, else in brackets.
fn label_text(l: &str) -> String {
    let plain = !l.is_empty()
        && l.split_whitespace().collect::<Vec<_>>().join(" ") == l
        && l.split_whitespace()
            .all(|w| !w.starts_with(['#', '"', '[']) && parse_length(w).is_none());
    if plain {
        l.to_string()
    } else {
        format!("[{}]", l.replace(']', ")").replace('\n', " "))
    }
}

fn num(v: f64) -> String {
    format!("{v}")
}

fn range_text(r: &ValueRange) -> String {
    if r.low == r.high {
        num(r.low)
    } else {
        format!("{}-{}", num(r.low), num(r.high))
    }
}

/// The first candidate that reads back as `value`.
fn exact<T: PartialEq>(
    value: T,
    candidates: impl IntoIterator<Item = Option<String>>,
    read: impl Fn(&str) -> Option<T>,
    fallback: String,
) -> String {
    candidates
        .into_iter()
        .flatten()
        .find(|c| read(c).as_ref() == Some(&value))
        .unwrap_or(fallback)
}

fn length_text(l: StepLength) -> String {
    match l {
        StepLength::Open => "lap".into(),
        StepLength::Reps { reps } => format!("{reps}reps"),
        StepLength::Time { seconds } => exact(
            l,
            [clock_units(seconds)],
            parse_length,
            format!("{}s", num(seconds)),
        ),
        StepLength::Distance { metres } => exact(
            l,
            [(metres >= 1000.0).then(|| format!("{}km", num(metres / 1000.0)))],
            parse_length,
            format!("{}mtr", num(metres)),
        ),
    }
}

/// Whole seconds as `1h30m`, `1m30s`, `45s`.
fn clock_units(seconds: f64) -> Option<String> {
    if seconds.fract() != 0.0 || seconds < 0.0 {
        return None;
    }
    let s = seconds as u64;
    let (h, m, sec) = (s / 3600, s % 3600 / 60, s % 60);
    let mut out = String::new();
    if h > 0 {
        out.push_str(&format!("{h}h"));
    }
    if m > 0 {
        out.push_str(&format!("{m}m"));
    }
    if sec > 0 || out.is_empty() {
        out.push_str(&format!("{sec}s"));
    }
    Some(out)
}

fn target_text(t: &StepTarget, sport: Sport) -> String {
    let r = &t.range;
    match t.kind {
        TargetKind::Zone { zone_kind } => {
            let zones = if r.low == r.high {
                format!("Z{}", num(r.low))
            } else {
                format!("Z{}-Z{}", num(r.low), num(r.high))
            };
            if zone_kind == default_zone_kind(sport) {
                zones
            } else {
                let name = ZONE_KINDS
                    .iter()
                    .find(|(k, _)| *k == zone_kind)
                    .map_or("Power", |(_, n)| n);
                format!("{zones} {name}")
            }
        }
        TargetKind::Percent { of } => {
            if of == default_ref(sport) {
                format!("{}%", range_text(r))
            } else {
                format!("{}% {}", range_text(r), ref_name(of))
            }
        }
        TargetKind::Power => format!("{}w", range_text(r)),
        TargetKind::HeartRate => format!("{}bpm", range_text(r)),
        TargetKind::Rpe => format!("RPE {}", range_text(r)),
        TargetKind::Rir => format!("RIR {}", range_text(r)),
        TargetKind::Weight => format!("{}kg", range_text(r)),
        TargetKind::Speed => {
            let per = if sport == Sport::Swim {
                (100.0, "100m")
            } else {
                (1000.0, "km")
            };
            let candidates = [
                (sport != Sport::Bike).then(|| pace_text(r, per)).flatten(),
                Some(format!("{}km/h", range_text(&r.scaled(3.6)))),
            ];
            exact(
                *r,
                candidates,
                |c| parse_speed(&c.to_ascii_lowercase()),
                format!("{}m/s", range_text(r)),
            )
        }
    }
}

/// `4:20-4:40/km`: the faster pace first.
fn pace_text(r: &ValueRange, (metres, unit): (f64, &str)) -> Option<String> {
    let clock = |speed: f64| -> Option<String> {
        if speed <= 0.0 {
            return None;
        }
        let secs = metres / speed;
        let whole = secs.round();
        let (m, s) = ((whole as u64) / 60, (whole as u64) % 60);
        Some(format!("{m}:{s:02}"))
    };
    if r.low == r.high {
        Some(format!("{}/{unit}", clock(r.low)?))
    } else {
        Some(format!("{}-{}/{unit}", clock(r.high)?, clock(r.low)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn steps(text: &str, sport: Sport) -> Vec<WorkoutItem> {
        parse_steps(text, sport).unwrap_or_else(|e| panic!("{e}"))
    }

    fn only_step(item: &WorkoutItem) -> &WorkoutStep {
        match item {
            WorkoutItem::Step(s) => s,
            WorkoutItem::Block(_) => panic!("not a step"),
        }
    }

    #[test]
    fn reads_an_icu_style_workout() {
        let text = "Warmup\n- 10m ramp 50-75% FTP\n\nMain 4x\n- 8m 95-105% CP 90-100rpm\n- Recover 3m Z1\n\n- 20m Z2 HR \"steady\"\n\nCooldown\n- 10m Z1";
        let items = steps(text, Sport::Bike);
        assert_eq!(items.len(), 4);
        let WorkoutItem::Block(warm) = &items[0] else {
            panic!()
        };
        let w = only_step(&warm.items[0]);
        assert_eq!(w.intensity, StepIntensity::Warmup);
        assert_eq!(w.length, StepLength::Time { seconds: 600.0 });
        let t = w.target.unwrap();
        assert!(t.ramp);
        assert_eq!((t.range.low, t.range.high), (50.0, 75.0));
        let WorkoutItem::Block(main) = &items[1] else {
            panic!()
        };
        assert_eq!(main.repeat, 4);
        assert_eq!(main.label.as_deref(), Some("Main"));
        let work = only_step(&main.items[0]);
        assert_eq!(
            work.target.unwrap().kind,
            TargetKind::Percent {
                of: ZoneRef::Threshold(ThresholdKind::Cp)
            }
        );
        assert_eq!(
            work.cadence,
            Some(ValueRange {
                low: 90.0,
                high: 100.0
            })
        );
        let rec = only_step(&main.items[1]);
        assert_eq!(rec.intensity, StepIntensity::Recovery);
        assert_eq!(rec.label.as_deref(), Some("Recover"));
        let steady = only_step(&items[2]);
        assert_eq!(
            steady.target.unwrap().kind,
            TargetKind::Zone {
                zone_kind: ZoneKind::Hr
            }
        );
        assert_eq!(steady.note.as_deref(), Some("steady"));
        let WorkoutItem::Block(cool) = &items[3] else {
            panic!()
        };
        assert_eq!(only_step(&cool.items[0]).intensity, StepIntensity::Cooldown);
    }

    #[test]
    fn reads_paces_distances_and_strength() {
        let run = steps("- 5km 4:20-4:40/km\n- 400mtr 90% \n- 2mi Z3", Sport::Run);
        let first = only_step(&run[0]);
        assert_eq!(first.length, StepLength::Distance { metres: 5000.0 });
        let r = first.target.unwrap().range;
        assert!((r.low - 1000.0 / 280.0).abs() < 1e-12 && (r.high - 1000.0 / 260.0).abs() < 1e-12);
        assert_eq!(
            only_step(&run[1]).target.unwrap().kind,
            TargetKind::Percent {
                of: ZoneRef::Threshold(ThresholdKind::ThresholdPace)
            }
        );
        assert_eq!(
            only_step(&run[2]).target.unwrap().kind,
            TargetKind::Zone {
                zone_kind: ZoneKind::Hr
            }
        );
        let lift = steps(
            "Squat 3x\n- Back squat 5reps 100kg\n- Rest 2m RPE 2\n- Front squat 8reps RIR 1-2",
            Sport::Strength,
        );
        let WorkoutItem::Block(b) = &lift[0] else {
            panic!()
        };
        let s = only_step(&b.items[0]);
        assert_eq!(s.length, StepLength::Reps { reps: 5 });
        assert_eq!(s.label.as_deref(), Some("Back squat"));
        assert_eq!(only_step(&b.items[1]).intensity, StepIntensity::Rest);
        let rir = only_step(&b.items[2]).target.unwrap();
        assert_eq!(
            (rir.kind, rir.range.low, rir.range.high),
            (TargetKind::Rir, 1.0, 2.0)
        );
        assert_eq!(
            print_steps(&lift, Sport::Strength).lines().last(),
            Some("- Front squat 8reps RIR 1-2")
        );
    }

    #[test]
    fn nested_blocks_follow_indentation() {
        let text =
            "Main 3x\n- 5m Z4\n  Sprints 2x\n    - 10s 150% CP\n    - 50s Z1\n- 2m Z1\n\n- 10m Z1";
        let items = steps(text, Sport::Bike);
        assert_eq!(items.len(), 2);
        let WorkoutItem::Block(main) = &items[0] else {
            panic!()
        };
        assert_eq!(main.items.len(), 3);
        let WorkoutItem::Block(sprints) = &main.items[1] else {
            panic!()
        };
        assert_eq!((sprints.repeat, sprints.items.len()), (2, 2));
    }

    #[test]
    fn reports_the_line_of_a_mistake() {
        let e = parse_steps("- 10m Z2\n- Z2", Sport::Bike).unwrap_err();
        assert_eq!(e.line, 2);
        let e = parse_steps("- 10m Z2 Z3", Sport::Bike).unwrap_err();
        assert!(e.message.contains("one target"), "{}", e.message);
        assert!(parse_steps("- 10m wobble", Sport::Bike).is_err());
    }

    #[test]
    fn prints_canonical_text() {
        let text = "Warmup\n- 10m ramp 50-75%\n\nMain 4x\n- 8m 95-105% CP 90-100rpm\n- Recover 3m Z1\n  Sprints 2x\n    - 10s 150% CP\n    - 50s Z1\n\n- [Hill 30s] 30s Z5 #recovery \"go\"\n- 1h30m Z2 HR";
        let items = steps(text, Sport::Bike);
        assert_eq!(print_steps(&items, Sport::Bike), text);
        let run = "- 5km 4:20-4:40/km\n- 400mtr 90%\n- lap 16:40/km";
        assert_eq!(print_steps(&steps(run, Sport::Run), Sport::Run), run);
        let swim = "- 400mtr 1:40/100m\n- 15s RPE 2 #rest";
        assert_eq!(print_steps(&steps(swim, Sport::Swim), Sport::Swim), swim);
        let mph = steps("- 1h 18mph", Sport::Bike);
        assert!(
            print_steps(&mph, Sport::Bike).ends_with("m/s")
                || print_steps(&mph, Sport::Bike).ends_with("km/h")
        );
    }

    fn arb_range(max: f64) -> impl Strategy<Value = ValueRange> {
        (0.0..max, 0.0..max).prop_map(|(a, b)| ValueRange {
            low: a.min(b),
            high: a.max(b),
        })
    }

    fn arb_ref() -> impl Strategy<Value = ZoneRef> {
        proptest::sample::select(REFS.iter().map(|(r, _)| *r).collect::<Vec<_>>())
    }

    fn arb_target() -> impl Strategy<Value = StepTarget> {
        let kind = prop_oneof![
            proptest::sample::select(vec![ZoneKind::Power, ZoneKind::Hr, ZoneKind::Pace])
                .prop_map(|zone_kind| TargetKind::Zone { zone_kind }),
            arb_ref().prop_map(|of| TargetKind::Percent { of }),
            Just(TargetKind::Power),
            Just(TargetKind::HeartRate),
            Just(TargetKind::Speed),
            Just(TargetKind::Rpe),
            Just(TargetKind::Rir),
            Just(TargetKind::Weight),
        ];
        (kind, arb_range(500.0), any::<bool>(), 1u32..8, 1u32..8).prop_map(
            |(kind, range, ramp, z1, z2)| {
                let range = match kind {
                    TargetKind::Zone { .. } => ValueRange {
                        low: z1.min(z2) as f64,
                        high: z1.max(z2) as f64,
                    },
                    TargetKind::Speed => ValueRange {
                        low: range.low.max(0.5) / 50.0,
                        high: range.high.max(0.5) / 50.0,
                    },
                    _ => range,
                };
                StepTarget { kind, range, ramp }
            },
        )
    }

    fn arb_label() -> impl Strategy<Value = Option<String>> {
        proptest::option::of(prop_oneof![
            "[A-Za-z][a-z]{0,6}( [a-z0-9]{1,5}){0,2}",
            Just("Hill 30s".to_string()),
            Just("rest  easy".to_string()),
            Just("#tag".to_string()),
        ])
    }

    fn arb_step() -> impl Strategy<Value = WorkoutStep> {
        let length = prop_oneof![
            (0.0..20_000.0f64).prop_map(|seconds| StepLength::Time { seconds }),
            (0u32..20_000).prop_map(|s| StepLength::Time { seconds: s as f64 }),
            (1.0..50_000.0f64).prop_map(|metres| StepLength::Distance { metres }),
            (1u32..30).prop_map(|reps| StepLength::Reps { reps }),
            Just(StepLength::Open),
        ];
        (
            arb_label(),
            length,
            proptest::sample::select(StepIntensity::ALL.to_vec()),
            proptest::option::of(arb_target()),
            proptest::option::of(arb_range(130.0)),
            proptest::option::of("[ -~]{1,20}"),
        )
            .prop_map(
                |(label, length, intensity, target, cadence, note)| WorkoutStep {
                    label,
                    length,
                    intensity,
                    target,
                    cadence,
                    note,
                },
            )
    }

    fn arb_items() -> impl Strategy<Value = Vec<WorkoutItem>> {
        let leaf = arb_step().prop_map(WorkoutItem::Step);
        let tree = leaf.prop_recursive(3, 24, 4, |inner| {
            (
                proptest::option::of("[A-Z][a-z]{0,6}( [a-z]{1,4})?"),
                1u32..6,
                proptest::collection::vec(inner, 0..4),
            )
                .prop_map(|(label, repeat, items)| {
                    WorkoutItem::Block(WorkoutBlock {
                        label,
                        repeat,
                        items,
                    })
                })
        });
        proptest::collection::vec(tree, 0..5)
    }

    proptest! {
        #[test]
        fn printing_round_trips(items in arb_items(), sport in proptest::sample::select(Sport::ALL.to_vec())) {
            let text = print_steps(&items, sport);
            let back = parse_steps(&text, sport).map_err(|e| TestCaseError::fail(format!("{e}\n{text}")))?;
            prop_assert_eq!(back, items, "{}", text);
        }
    }
}
