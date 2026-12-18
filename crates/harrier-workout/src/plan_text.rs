//! Plans as text, for writing a plan without the editor:
//!
//! ```text
//! Phase "Base" 6w kind=base pattern=1,1,1,0.6 volume=+8% intensity=+0% cycle=2
//!   Tue 06:30 "Threshold 2×20" week=1
//!   Tue 06:30 "VO2max 5×4" week=2
//!   Thu "Endurance 90 min"
//!   Sat "Long ride 3 h" fixed
//! Phase "Taper" 2w kind=taper pattern=0.7,0.5
//!   Tue "VO2max 5×4"
//! ```
//!
//! A phase line gives a quoted name and its length in weeks, then any of
//! `kind=`, `pattern=` (week volume factors), `volume=` and `intensity=`
//! (change per load week), and `cycle=` (weeks in its rotation of slots).
//! Each slot line gives a weekday, an optional time, a workout by quoted
//! name or by `#id`, `week=` for the week of the rotation it falls in
//! (every week without it), and `fixed` to leave it out of the
//! progression. Names resolve through the library; a name that is not
//! unique prints as its id.

use chrono::NaiveTime;

use crate::plan::{DAYS, PhaseKind, PlanPhase, PlanSlot};
use crate::text::ParseError;

/// Looks up library workouts by name and id for plan text.
pub trait WorkoutNames {
    /// The id of the one workout with this name, if exactly one has it.
    fn id_of(&self, name: &str) -> Option<String>;
    /// A workout's name, if it exists.
    fn name_of(&self, id: &str) -> Option<String>;
}

impl WorkoutNames for Vec<(String, String)> {
    fn id_of(&self, name: &str) -> Option<String> {
        let mut hits = self.iter().filter(|(_, n)| n == name);
        let first = hits.next()?;
        hits.next().is_none().then(|| first.0.clone())
    }

    fn name_of(&self, id: &str) -> Option<String> {
        self.iter().find(|(i, _)| i == id).map(|(_, n)| n.clone())
    }
}

fn err(line: usize, message: impl Into<String>) -> ParseError {
    ParseError {
        line,
        message: message.into(),
    }
}

/// Splits on whitespace, keeping quoted text (with `\"` escapes) whole.
fn words(s: &str) -> Result<Vec<(String, bool)>, String> {
    let mut out = Vec::new();
    let mut chars = s.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() {
            chars.next();
        } else if c == '"' {
            chars.next();
            let mut w = String::new();
            loop {
                match chars.next() {
                    Some('\\') => w.extend(chars.next()),
                    Some('"') => break,
                    Some(ch) => w.push(ch),
                    None => return Err("a name is missing its closing quote".into()),
                }
            }
            out.push((w, true));
        } else {
            let mut w = String::new();
            while let Some(&ch) = chars.peek() {
                if ch.is_whitespace() {
                    break;
                }
                w.push(ch);
                chars.next();
            }
            out.push((w, false));
        }
    }
    Ok(out)
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

fn percent(s: &str) -> Option<f64> {
    s.strip_suffix('%')?.trim_start_matches('+').parse().ok()
}

/// Reads plan text into phases.
pub fn parse_phases(text: &str, names: &dyn WorkoutNames) -> Result<Vec<PlanPhase>, ParseError> {
    let mut phases: Vec<PlanPhase> = Vec::new();
    for (n, raw) in text.lines().enumerate() {
        let line = n + 1;
        if raw.trim().is_empty() {
            continue;
        }
        let ws = words(raw).map_err(|m| err(line, m))?;
        let (first, _) = &ws[0];
        if first.eq_ignore_ascii_case("phase") {
            phases.push(parse_phase(&ws[1..], line)?);
        } else {
            let phase = phases
                .last_mut()
                .ok_or_else(|| err(line, "start with a Phase line"))?;
            let slot = parse_slot(&ws, line, names)?;
            if let Some(w) = slot.week.filter(|w| *w > phase.cycle) {
                return Err(err(
                    line,
                    format!("week={w} is past the phase's cycle={}", phase.cycle),
                ));
            }
            phase.slots.push(slot);
        }
    }
    Ok(phases)
}

fn parse_phase(ws: &[(String, bool)], line: usize) -> Result<PlanPhase, ParseError> {
    let mut it = ws.iter();
    let name = match it.next() {
        Some((n, true)) => n.clone(),
        _ => return Err(err(line, "a phase needs a quoted name: Phase \"Base\" 6w")),
    };
    let weeks = it
        .next()
        .and_then(|(w, _)| w.strip_suffix(['w', 'W'])?.parse().ok())
        .ok_or_else(|| err(line, "a phase needs its length in weeks, such as 6w"))?;
    let mut phase = PlanPhase {
        name,
        kind: PhaseKind::Base,
        weeks,
        pattern: vec![1.0],
        volume_pct: 0.0,
        intensity_pct: 0.0,
        cycle: 1,
        slots: Vec::new(),
    };
    for (w, _) in it {
        let (key, value) = w
            .split_once('=')
            .ok_or_else(|| err(line, format!("unknown \"{w}\"")))?;
        match key.to_ascii_lowercase().as_str() {
            "kind" => {
                phase.kind = PhaseKind::ALL
                    .into_iter()
                    .find(|k| k.as_str().eq_ignore_ascii_case(value))
                    .ok_or_else(|| err(line, format!("unknown phase kind {value}")))?
            }
            "pattern" => {
                phase.pattern = value
                    .split(',')
                    .map(|f| f.parse::<f64>().ok().filter(|v| *v >= 0.0))
                    .collect::<Option<Vec<_>>>()
                    .filter(|p| !p.is_empty())
                    .ok_or_else(|| err(line, "a pattern is factors such as 1,1,1,0.6"))?
            }
            "volume" => {
                phase.volume_pct = percent(value)
                    .ok_or_else(|| err(line, "volume is a percentage, such as +8%"))?
            }
            "intensity" => {
                phase.intensity_pct = percent(value)
                    .ok_or_else(|| err(line, "intensity is a percentage, such as +1%"))?
            }
            "cycle" => {
                phase.cycle = value
                    .parse()
                    .ok()
                    .filter(|c| *c >= 1)
                    .ok_or_else(|| err(line, "cycle is a number of weeks, such as 2"))?
            }
            _ => return Err(err(line, format!("unknown \"{key}\""))),
        }
    }
    Ok(phase)
}

fn parse_slot(
    ws: &[(String, bool)],
    line: usize,
    names: &dyn WorkoutNames,
) -> Result<PlanSlot, ParseError> {
    let mut it = ws.iter().peekable();
    let (day_word, _) = it.next().expect("a non-empty line has a word");
    let day = DAYS
        .iter()
        .position(|(_, d)| d.eq_ignore_ascii_case(day_word))
        .ok_or_else(|| {
            err(
                line,
                format!("a slot starts with a weekday, not \"{day_word}\""),
            )
        })? as u8;
    let mut time = None;
    if let Some((w, false)) = it.peek() {
        if let Ok(t) = NaiveTime::parse_from_str(w, "%H:%M") {
            time = Some(t);
            it.next();
        }
    }
    let workout_id = match it.next() {
        Some((name, true)) => names
            .id_of(name)
            .ok_or_else(|| err(line, format!("no single workout named \"{name}\"; use #id")))?,
        Some((w, false)) if w.starts_with('#') => {
            let id = &w[1..];
            names
                .name_of(id)
                .ok_or_else(|| err(line, format!("no workout {id}")))?;
            id.to_string()
        }
        _ => return Err(err(line, "a slot needs a workout: a quoted name or #id")),
    };
    let mut progress = true;
    let mut week = None;
    for (w, _) in it {
        if w.eq_ignore_ascii_case("fixed") {
            progress = false;
        } else if let Some(n) = w.to_ascii_lowercase().strip_prefix("week=") {
            week = Some(
                n.parse()
                    .ok()
                    .filter(|n| *n >= 1)
                    .ok_or_else(|| err(line, "week is a week of the rotation, such as 2"))?,
            );
        } else {
            return Err(err(line, format!("unknown \"{w}\"")));
        }
    }
    Ok(PlanSlot {
        day,
        time,
        workout_id,
        progress,
        week,
    })
}

/// Writes phases as text; [`parse_phases`] reads it back.
pub fn print_phases(phases: &[PlanPhase], names: &dyn WorkoutNames) -> String {
    let mut lines = Vec::new();
    for p in phases {
        let pattern: Vec<String> = p.pattern.iter().map(|f| format!("{f}")).collect();
        lines.push(format!(
            "Phase {} {}w kind={} pattern={} volume={}{}% intensity={}{}%",
            quote(&p.name),
            p.weeks,
            p.kind.as_str(),
            pattern.join(","),
            if p.volume_pct >= 0.0 { "+" } else { "" },
            p.volume_pct,
            if p.intensity_pct >= 0.0 { "+" } else { "" },
            p.intensity_pct,
        ));
        if p.cycle > 1 {
            let last = lines.last_mut().expect("just pushed");
            last.push_str(&format!(" cycle={}", p.cycle));
        }
        for s in &p.slots {
            let mut parts = vec![format!("  {}", DAYS[s.day.min(6) as usize].1)];
            if let Some(t) = s.time {
                parts.push(t.format("%H:%M").to_string());
            }
            let by_name = names
                .name_of(&s.workout_id)
                .filter(|n| names.id_of(n).as_deref() == Some(s.workout_id.as_str()));
            parts.push(match by_name {
                Some(n) => quote(&n),
                None => format!("#{}", s.workout_id),
            });
            if let Some(w) = s.week.filter(|_| p.cycle > 1) {
                parts.push(format!("week={w}"));
            }
            if !s.progress {
                parts.push("fixed".into());
            }
            lines.push(parts.join(" "));
        }
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> Vec<(String, String)> {
        vec![
            ("builtin:a".into(), "Threshold 2×20".into()),
            ("builtin:b".into(), "Endurance \"90\"".into()),
            ("7".into(), "Twin".into()),
            ("8".into(), "Twin".into()),
        ]
    }

    #[test]
    fn reads_and_prints_plans() {
        let text = "Phase \"Base\" 6w kind=base pattern=1,1,1,0.6 volume=+8% intensity=+0%\n  Tue 06:30 \"Threshold 2×20\"\n  Thu \"Endurance \\\"90\\\"\" fixed\n  Sat #7\nPhase \"Taper\" 2w kind=taper pattern=0.7,0.5 volume=+0% intensity=-1.5%";
        let n = names();
        let phases = parse_phases(text, &n).unwrap();
        assert_eq!(phases.len(), 2);
        assert_eq!(phases[0].weeks, 6);
        assert_eq!(phases[0].pattern, vec![1.0, 1.0, 1.0, 0.6]);
        assert_eq!(phases[0].volume_pct, 8.0);
        assert_eq!(phases[0].slots[0].time, NaiveTime::from_hms_opt(6, 30, 0));
        assert_eq!(phases[0].slots[0].workout_id, "builtin:a");
        assert!(!phases[0].slots[1].progress);
        assert_eq!(phases[0].slots[2].workout_id, "7");
        assert_eq!(phases[1].intensity_pct, -1.5);
        assert_eq!(print_phases(&phases, &n), text);
    }

    #[test]
    fn reads_and_prints_rotations() {
        let text = "Phase \"Base\" 4w kind=base pattern=1 volume=+0% intensity=+0% cycle=2\n  Tue \"Threshold 2×20\" week=1\n  Tue #7 week=2 fixed\n  Sat #8";
        let n = names();
        let phases = parse_phases(text, &n).unwrap();
        assert_eq!(phases[0].cycle, 2);
        let weeks: Vec<Option<u32>> = phases[0].slots.iter().map(|s| s.week).collect();
        assert_eq!(weeks, [Some(1), Some(2), None]);
        assert!(!phases[0].slots[1].progress);
        assert_eq!(print_phases(&phases, &n), text);

        let e = parse_phases("Phase \"B\" 2w cycle=2\n  Mon #7 week=3", &n).unwrap_err();
        assert_eq!(e.line, 2);
        assert!(parse_phases("Phase \"B\" 2w cycle=0", &n).is_err());
        assert!(parse_phases("Phase \"B\" 2w\n  Mon #7 week=x", &n).is_err());
    }

    #[test]
    fn reports_unknown_and_ambiguous_workouts() {
        let n = names();
        let e = parse_phases("Phase \"B\" 1w\n  Mon \"Twin\"", &n).unwrap_err();
        assert_eq!(e.line, 2);
        assert!(e.message.contains("#id"));
        assert!(parse_phases("  Mon #7", &n).is_err(), "needs a phase first");
        assert!(parse_phases("Phase \"B\" 1w\n  Funday #7", &n).is_err());
        assert!(parse_phases("Phase B 1w", &n).is_err());
    }
}
