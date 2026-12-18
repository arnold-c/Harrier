//! Writes a lifting programme as a Liftosaur program file, the JSON that
//! Settings → "Import program from JSON file" reads: `{"type": "v2",
//! "version", "id", "program": {"vtype": "planner", "name", "weeks": [{"name",
//! "days": [{"name", "exerciseText"}]}]}, "settings": {"exercises",
//! "timer"}}` (`IExportedPlannerProgram` in Liftosaur's
//! `src/pages/planner/models/types.ts`).
//!
//! Each day is Liftoscript, one exercise a line: `Squat / 3x5 100kg @8 120s
//! / warmup: 1x5 60kg / superset: A`. Every week is written out, so the
//! program needs no progression of its own. An exercise Liftosaur does not
//! know is added as a custom exercise. Importing the same programme again
//! replaces it, since its id comes from its name.

use harrier_core::routine::{Amount, Lift, LiftSet, Programme, Session, WEEKDAYS};
use harrier_core::strength::slug;
use serde_json::{Map, Value, json};

use super::exercises::liftoscript_name;
use crate::ExportFile;

/// The Liftosaur data version the file says it was written in: the latest
/// migration in `src/migrations/migrations.ts` when this was written.
/// Liftosaur runs the migrations after it on import.
pub const VERSION: &str = "20261101120000";

/// Rest timer Liftosaur uses where a set gives none, s.
const DEFAULT_TIMER_S: u32 = 180;

/// `p` as a Liftosaur program file.
pub fn program(p: &Programme) -> ExportFile {
    let mut customs = Customs::default();
    let weeks: Vec<Value> = p
        .weeks
        .iter()
        .enumerate()
        .map(|(i, w)| {
            let name = if w.deload {
                format!("Week {} (deload)", i + 1)
            } else {
                format!("Week {}", i + 1)
            };
            let days: Vec<Value> = w
                .sessions
                .iter()
                .map(|s| {
                    json!({
                        "name": day_name(s),
                        "exerciseText": day_text(s, &mut customs),
                    })
                })
                .collect();
            json!({ "name": name, "days": days })
        })
        .collect();
    let mut notes = Vec::new();
    if !customs.names.is_empty() {
        notes.push(format!(
            "Liftosaur has no {}; they are added as custom exercises.",
            customs.names.join(", ")
        ));
    }
    let json = json!({
        "type": "v2",
        "version": VERSION,
        "id": format!("harrier-{}", slug(&p.name)),
        "program": { "vtype": "planner", "name": p.name, "weeks": weeks },
        "settings": { "exercises": Value::Object(customs.json), "timer": DEFAULT_TIMER_S },
    });
    ExportFile { json, notes }
}

fn day_name(s: &Session) -> String {
    let day = WEEKDAYS[s.weekday.min(6) as usize];
    if s.name.trim().is_empty() {
        day.to_string()
    } else {
        format!("{day} · {}", s.name.trim())
    }
}

/// Custom exercises the program needs, by id.
#[derive(Default)]
struct Customs {
    json: Map<String, Value>,
    names: Vec<String>,
}

impl Customs {
    /// The name the program text uses for `name`: Liftosaur's own, else a
    /// custom exercise's, which is added.
    fn name(&mut self, name: &str) -> String {
        if let Some(n) = liftoscript_name(name) {
            return n;
        }
        let clean = plain(name);
        let id = format!("harrier-{}", slug(&clean));
        if !self.json.contains_key(&id) {
            self.names.push(clean.clone());
            self.json.insert(
                id.clone(),
                json!({
                    "vtype": "custom_exercise",
                    "id": id,
                    "name": clean,
                    "isDeleted": false,
                    "meta": {
                        "bodyParts": [],
                        "targetMuscles": [],
                        "synergistMuscles": [],
                        "sortedEquipment": [],
                    },
                }),
            );
        }
        clean
    }
}

/// Letters, digits and single spaces only: Liftoscript gives `/`, `:`,
/// `,`, `|`, `[` and others meanings of their own.
fn plain(s: &str) -> String {
    let words: Vec<&str> = s
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .filter(|w| !w.is_empty())
        .collect();
    if words.is_empty() {
        "Exercise".to_string()
    } else {
        words.join(" ")
    }
}

fn day_text(s: &Session, customs: &mut Customs) -> String {
    let mut lines = Vec::new();
    if !s.note.trim().is_empty() {
        lines.extend(s.note.lines().map(|l| format!("/// {}", l.trim())));
    }
    let mut groups: Vec<&str> = Vec::new();
    let mut used: Vec<String> = Vec::new();
    for lift in &s.lifts {
        let mut name = customs.name(&lift.name);
        // The same exercise twice in a day needs a label to tell them apart.
        let seen = used.iter().filter(|u| **u == name).count();
        used.push(name.clone());
        if seen > 0 {
            name = format!("{}: {name}", label(seen));
        }
        lines.extend(description(lift).into_iter().map(|l| format!("// {l}")));
        let mut parts = vec![name, sets_text(&lift.sets, lift.rest_s)];
        if !lift.warmups.is_empty() {
            parts.push(format!("warmup: {}", sets_text(&lift.warmups, None)));
        }
        if let Some(g) = &lift.superset {
            let i = groups.iter().position(|x| x == g).unwrap_or_else(|| {
                groups.push(g);
                groups.len() - 1
            });
            parts.push(format!("superset: {}", label(i)));
        }
        lines.push(parts.join(" / "));
    }
    lines.join("\n")
}

/// "A" for 0, "B" for 1, …, "AA" after "Z".
fn label(i: usize) -> String {
    let letter = char::from(b'A' + (i % 26) as u8);
    letter.to_string().repeat(i / 26 + 1)
}

/// The lift's note, and what the sets cannot say: a distance.
fn description(lift: &Lift) -> Vec<String> {
    let mut out: Vec<String> = lift
        .note
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect();
    if let Some(Amount::Metres(m)) = lift.sets.first().map(|s| s.amount) {
        out.push(format!("{} m each set", number(m)));
    }
    out
}

/// Sets as Liftoscript, runs of equal sets together: "3x5 100kg @8 120s,
/// 1x5+ 100kg 120s".
fn sets_text(sets: &[LiftSet], rest_s: Option<u32>) -> String {
    let mut runs: Vec<(usize, LiftSet)> = Vec::new();
    for s in sets {
        match runs.last_mut() {
            Some((n, last)) if last == s => *n += 1,
            _ => runs.push((1, *s)),
        }
    }
    runs.iter()
        .map(|(n, s)| set_text(*n, s, rest_s))
        .collect::<Vec<_>>()
        .join(", ")
}

fn set_text(n: usize, s: &LiftSet, rest_s: Option<u32>) -> String {
    let mut out = match s.amount {
        Amount::Reps(r) => format!("{n}x{r}"),
        Amount::Max => format!("{n}x1+"),
        Amount::Seconds(_) | Amount::Metres(_) => format!("{n}x1"),
    };
    if let Some(w) = s.weight_kg {
        out.push_str(&format!(" {}kg", number(w)));
    }
    if let Some(r) = s.rpe {
        out.push_str(&format!(" @{}", number(r)));
    }
    match (s.amount, rest_s) {
        (Amount::Seconds(t), Some(r)) => out.push_str(&format!(" {t}s|{r}s")),
        (Amount::Seconds(t), None) => out.push_str(&format!(" {t}s|?")),
        (_, Some(r)) => out.push_str(&format!(" {r}s")),
        (_, None) => {}
    }
    out
}

/// Up to two decimals, no trailing zeros.
fn number(v: f64) -> String {
    let s = format!("{:.2}", v);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use harrier_core::routine::ProgrammeWeek;

    fn set(amount: Amount, kg: Option<f64>, rpe: Option<f64>) -> LiftSet {
        LiftSet {
            amount,
            weight_kg: kg,
            rpe,
        }
    }

    fn lift(name: &str, sets: Vec<LiftSet>) -> Lift {
        Lift {
            name: name.into(),
            sets,
            ..Lift::default()
        }
    }

    fn programme() -> Programme {
        let mut squat = lift(
            "Back squat",
            vec![set(Amount::Reps(5), Some(100.0), Some(8.0)); 3],
        );
        squat.rest_s = Some(120);
        squat.warmups = vec![set(Amount::Reps(5), Some(60.0), None)];
        squat.note = "Pause at the bottom".into();
        let mut plank = lift("Plank", vec![set(Amount::Seconds(45), None, None); 3]);
        plank.superset = Some("Core".into());
        plank.rest_s = Some(0);
        let mut flip = lift(
            "Zottman flip/curl",
            vec![
                set(Amount::Reps(10), Some(12.5), None),
                set(Amount::Max, Some(12.5), None),
            ],
        );
        flip.superset = Some("Core".into());
        flip.rest_s = Some(60);
        let session = Session {
            weekday: 0,
            name: "Full body".into(),
            note: String::new(),
            lifts: vec![squat, plank, flip, lift("Squat", vec![LiftSet::reps(8)])],
        };
        Programme {
            name: "Spring block".into(),
            weeks: vec![
                ProgrammeWeek {
                    deload: false,
                    sessions: vec![session.clone()],
                },
                ProgrammeWeek {
                    deload: true,
                    sessions: vec![session],
                },
            ],
        }
    }

    #[test]
    fn writes_liftoscript_days_for_every_week() {
        let f = program(&programme());
        let j = &f.json;
        assert_eq!(j["type"], "v2");
        assert_eq!(j["version"], VERSION);
        assert_eq!(j["id"], "harrier-spring-block");
        assert_eq!(j["program"]["vtype"], "planner");
        let weeks = j["program"]["weeks"].as_array().unwrap();
        assert_eq!(weeks.len(), 2);
        assert_eq!(weeks[1]["name"], "Week 2 (deload)");
        let day = &weeks[0]["days"][0];
        assert_eq!(day["name"], "Mon · Full body");
        assert_eq!(
            day["exerciseText"],
            "// Pause at the bottom\n\
             Squat / 3x5 100kg @8 120s / warmup: 1x5 60kg\n\
             Plank / 3x1 45s|0s / superset: A\n\
             Zottman flip curl / 1x10 12.5kg 60s, 1x1+ 12.5kg 60s / superset: A\n\
             B: Squat / 1x8"
        );
    }

    #[test]
    fn adds_exercises_liftosaur_lacks_as_custom_ones() {
        let f = program(&programme());
        let ex = &f.json["settings"]["exercises"]["harrier-zottman-flip-curl"];
        assert_eq!(ex["vtype"], "custom_exercise");
        assert_eq!(ex["name"], "Zottman flip curl");
        assert_eq!(ex["isDeleted"], false);
        assert_eq!(
            f.json["settings"]["exercises"].as_object().unwrap().len(),
            1
        );
        assert_eq!(f.notes.len(), 1);
        assert!(f.notes[0].contains("Zottman flip curl"));
    }

    #[test]
    fn numbers_and_labels() {
        assert_eq!(number(102.5), "102.5");
        assert_eq!(number(100.0), "100");
        assert_eq!(number(8.25), "8.25");
        assert_eq!(label(0), "A");
        assert_eq!(label(26), "AA");
    }
}
