//! Reads a strength workout as lifts: the exercises it names, each with
//! its sets, warm-ups, rest and superset, the way gym apps prescribe them.
//!
//! A step names its exercise by its label; a work step without one takes
//! its block's label. A block repeated N times gives each exercise in it N
//! rounds of its sets, and a repeated block of several exercises is a
//! superset (or circuit) named by the block. A rest or recovery step after
//! a set is that exercise's rest. Warm-up steps are warm-up sets; unnamed
//! warm-ups (a jog, a row) and cool-downs are left out. Weights, RPE and
//! RIR targets carry over (RIR as RPE 10 − RIR); other targets do not.
//!
//! [`workout`] goes the other way, so lifts from a gym app become a
//! strength workout that reads back as the same lifts.

use harrier_core::Sport;
use harrier_core::routine::{Amount, Lift, LiftSet};
use harrier_core::strength::rpe_from_rir;

use crate::model::{
    StepIntensity, StepLength, StepTarget, TargetKind, ValueRange, Workout, WorkoutBlock,
    WorkoutItem, WorkoutStep,
};

/// The lifts of `w`, in order.
pub fn lifts(w: &Workout) -> Vec<Lift> {
    let mut b = Builder::default();
    for item in &w.items {
        match item {
            WorkoutItem::Block(block) if block.repeat > 1 => b.rounds(block),
            WorkoutItem::Block(block) => {
                b.sequence(&entries_of(&block.items, block.label.as_deref()))
            }
            WorkoutItem::Step(_) => b.sequence(&entries_of(std::slice::from_ref(item), None)),
        }
    }
    b.finish()
}

/// Lifts as a strength workout named `name`: an exercise's warm-ups as
/// warm-up steps, its sets as a block repeated once per set (or one step
/// each when they differ) with its rest after each, and a superset as one
/// block of its exercises repeated for its rounds. A set's target is its
/// weight, else its RPE.
pub fn workout(name: &str, description: &str, lifts: &[Lift]) -> Workout {
    let mut items = Vec::new();
    let mut i = 0;
    while i < lifts.len() {
        let group = &lifts[i].superset;
        let n = match group {
            Some(g) => lifts[i..]
                .iter()
                .take_while(|l| l.superset.as_ref() == Some(g))
                .count(),
            None => 1,
        };
        let these = &lifts[i..i + n];
        for l in these {
            items.extend(l.warmups.iter().map(|s| set_step(&l.name, s, true, None)));
        }
        items.push(match group {
            Some(g) => superset_block(g, these),
            None => lift_block(&these[0]),
        });
        i += n;
    }
    Workout {
        name: name.to_string(),
        sport: Sport::Strength,
        sub_sport: None,
        description: description.to_string(),
        pool_length_m: None,
        items,
    }
}

fn lift_block(l: &Lift) -> WorkoutItem {
    let note = Some(l.note.as_str()).filter(|n| !n.trim().is_empty());
    let alike = l.sets.windows(2).all(|w| w[0] == w[1]);
    let (repeat, sets): (u32, &[LiftSet]) = if alike && !l.sets.is_empty() {
        (l.sets.len() as u32, &l.sets[..1])
    } else {
        (1, &l.sets)
    };
    let mut items = Vec::new();
    for (k, s) in sets.iter().enumerate() {
        items.push(set_step(&l.name, s, false, note.filter(|_| k == 0)));
        items.extend(rest_step(l.rest_s));
    }
    WorkoutItem::Block(WorkoutBlock {
        label: Some(l.name.clone()),
        repeat,
        items,
    })
}

fn superset_block(group: &str, lifts: &[Lift]) -> WorkoutItem {
    let rounds = lifts.iter().map(|l| l.sets.len()).max().unwrap_or(1).max(1);
    let mut items = Vec::new();
    for l in lifts {
        if let Some(s) = l.sets.first() {
            let note = Some(l.note.as_str()).filter(|n| !n.trim().is_empty());
            items.push(set_step(&l.name, s, false, note));
        }
    }
    items.extend(rest_step(lifts.last().and_then(|l| l.rest_s)));
    WorkoutItem::Block(WorkoutBlock {
        label: Some(group.to_string()),
        repeat: rounds as u32,
        items,
    })
}

fn set_step(name: &str, s: &LiftSet, warmup: bool, note: Option<&str>) -> WorkoutItem {
    let length = match s.amount {
        Amount::Reps(r) => StepLength::Reps { reps: r },
        Amount::Seconds(sec) => StepLength::Time {
            seconds: sec as f64,
        },
        Amount::Metres(m) => StepLength::Distance { metres: m },
        Amount::Max => StepLength::Open,
    };
    let target = match (s.weight_kg, s.rpe) {
        (Some(kg), _) => Some((TargetKind::Weight, kg)),
        (None, Some(rpe)) => Some((TargetKind::Rpe, rpe)),
        _ => None,
    }
    .map(|(kind, v)| StepTarget {
        kind,
        range: ValueRange::single(v),
        ramp: false,
    });
    WorkoutItem::Step(WorkoutStep {
        label: Some(name.to_string()),
        length,
        intensity: if warmup {
            StepIntensity::Warmup
        } else {
            StepIntensity::Active
        },
        target,
        cadence: None,
        note: note.map(str::to_string),
    })
}

fn rest_step(rest_s: Option<u32>) -> Option<WorkoutItem> {
    let s = rest_s.filter(|s| *s > 0)?;
    Some(WorkoutItem::Step(WorkoutStep {
        label: Some("Rest".into()),
        length: StepLength::Time { seconds: s as f64 },
        intensity: StepIntensity::Rest,
        target: None,
        cadence: None,
        note: None,
    }))
}

/// A step read as part of a lift.
#[derive(Debug, Clone)]
enum Entry {
    Set {
        name: String,
        set: LiftSet,
        warmup: bool,
        note: Option<String>,
    },
    Rest(u32),
}

impl Entry {
    fn name(&self) -> Option<&str> {
        match self {
            Entry::Set { name, .. } => Some(name),
            Entry::Rest(_) => None,
        }
    }
}

/// `items` as entries, repeats expanded; `label` names unlabelled work.
fn entries_of(items: &[WorkoutItem], label: Option<&str>) -> Vec<Entry> {
    let mut out = Vec::new();
    for item in items {
        match item {
            WorkoutItem::Step(s) => out.extend(entry(s, label)),
            WorkoutItem::Block(b) => {
                let inner = entries_of(&b.items, b.label.as_deref().or(label));
                for _ in 0..b.repeat {
                    out.extend(inner.iter().cloned());
                }
            }
        }
    }
    out
}

fn entry(step: &WorkoutStep, label: Option<&str>) -> Option<Entry> {
    let warmup = match step.intensity {
        StepIntensity::Rest | StepIntensity::Recovery => {
            return match step.length {
                StepLength::Time { seconds } => Some(Entry::Rest(seconds.round() as u32)),
                _ => None,
            };
        }
        StepIntensity::Cooldown => return None,
        StepIntensity::Warmup => true,
        StepIntensity::Active => false,
    };
    let own = step
        .label
        .as_deref()
        .map(str::trim)
        .filter(|l| !l.is_empty());
    let name = match own {
        Some(n) => n,
        // An unnamed warm-up is general (a jog), not a lift's warm-up set.
        None if !warmup || matches!(step.length, StepLength::Reps { .. }) => label?.trim(),
        None => return None,
    };
    if name.is_empty() {
        return None;
    }
    Some(Entry::Set {
        name: name.to_string(),
        set: set_of(step),
        warmup,
        note: step.note.clone().filter(|n| !n.trim().is_empty()),
    })
}

fn set_of(step: &WorkoutStep) -> LiftSet {
    let amount = match step.length {
        StepLength::Reps { reps } => Amount::Reps(reps),
        StepLength::Time { seconds } => Amount::Seconds(seconds.round() as u32),
        StepLength::Distance { metres } => Amount::Metres(metres),
        StepLength::Open => Amount::Max,
    };
    let mut set = LiftSet {
        amount,
        weight_kg: None,
        rpe: None,
    };
    if let Some(t) = &step.target {
        let mid = t.range.mid();
        match t.kind {
            TargetKind::Weight => set.weight_kg = Some(mid),
            TargetKind::Rpe => set.rpe = Some(half(mid.clamp(1.0, 10.0))),
            TargetKind::Rir => set.rpe = Some(half(rpe_from_rir(mid))),
            _ => {}
        }
    }
    set
}

fn half(v: f64) -> f64 {
    (v * 2.0).round() / 2.0
}

#[derive(Default)]
struct Builder {
    lifts: Vec<Lift>,
    groups: usize,
}

impl Builder {
    /// Entries done once, in order: each set joins the lift before it when
    /// it is the same exercise.
    fn sequence(&mut self, entries: &[Entry]) {
        for e in entries {
            match e {
                Entry::Set {
                    name,
                    set,
                    warmup,
                    note,
                } => {
                    let mut lift = Lift {
                        name: name.clone(),
                        ..Lift::default()
                    };
                    add_set(&mut lift, *set, *warmup, note.as_deref());
                    self.push(lift);
                }
                Entry::Rest(s) => {
                    if let Some(l) = self.lifts.last_mut() {
                        l.rest_s.get_or_insert(*s);
                    }
                }
            }
        }
    }

    /// A block done in rounds: each exercise in it gets its sets of every
    /// round, and several exercises make a superset.
    fn rounds(&mut self, block: &WorkoutBlock) {
        let pass = entries_of(&block.items, block.label.as_deref());
        let mut names: Vec<&str> = Vec::new();
        for n in pass.iter().filter_map(Entry::name) {
            if !names.iter().any(|m| same_name(m, n)) {
                names.push(n);
            }
        }
        let superset = (names.len() > 1).then(|| {
            self.groups += 1;
            block
                .label
                .clone()
                .filter(|l| !l.trim().is_empty())
                .unwrap_or_else(|| group_letter(self.groups))
        });
        for name in names {
            let mut lift = Lift {
                name: name.to_string(),
                superset: superset.clone(),
                ..Lift::default()
            };
            for _ in 0..block.repeat {
                for (i, e) in pass.iter().enumerate() {
                    let Entry::Set {
                        name: n,
                        set,
                        warmup,
                        note,
                    } = e
                    else {
                        continue;
                    };
                    if !same_name(n, name) {
                        continue;
                    }
                    add_set(&mut lift, *set, *warmup, note.as_deref());
                    match pass.get(i + 1) {
                        Some(Entry::Rest(s)) => {
                            lift.rest_s.get_or_insert(*s);
                        }
                        Some(Entry::Set { .. }) if superset.is_some() => {
                            lift.rest_s.get_or_insert(0);
                        }
                        _ => {}
                    }
                }
            }
            self.push(lift);
        }
    }

    /// Adds `lift`, merged into the one before when both are the same
    /// exercise outside a superset.
    fn push(&mut self, lift: Lift) {
        if let Some(last) = self.lifts.last_mut() {
            if last.superset.is_none()
                && lift.superset.is_none()
                && same_name(&last.name, &lift.name)
            {
                last.warmups.extend(lift.warmups);
                last.sets.extend(lift.sets);
                if last.rest_s.is_none() {
                    last.rest_s = lift.rest_s;
                }
                add_note(last, &lift.note);
                return;
            }
        }
        self.lifts.push(lift);
    }

    /// The lifts, an exercise done only as warm-up counted as work.
    fn finish(self) -> Vec<Lift> {
        self.lifts
            .into_iter()
            .map(|mut l| {
                if l.sets.is_empty() {
                    l.sets = std::mem::take(&mut l.warmups);
                }
                l
            })
            .collect()
    }
}

fn add_set(lift: &mut Lift, set: LiftSet, warmup: bool, note: Option<&str>) {
    if warmup {
        lift.warmups.push(set);
    } else {
        lift.sets.push(set);
    }
    if let Some(n) = note {
        add_note(lift, n);
    }
}

fn add_note(lift: &mut Lift, note: &str) {
    let note = note.trim();
    if note.is_empty() || lift.note.split("; ").any(|n| n == note) {
        return;
    }
    if !lift.note.is_empty() {
        lift.note.push_str("; ");
    }
    lift.note.push_str(note);
}

fn same_name(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

fn group_letter(n: usize) -> String {
    let i = (n - 1) % 26;
    char::from(b'A' + i as u8).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::parse_steps;
    use harrier_core::Sport;

    fn lifts_of(text: &str) -> Vec<Lift> {
        lifts(&Workout {
            name: "w".into(),
            sport: Sport::Strength,
            sub_sport: None,
            description: String::new(),
            pool_length_m: None,
            items: parse_steps(text, Sport::Strength).unwrap(),
        })
    }

    fn reps(n: u32, kg: Option<f64>, rpe: Option<f64>) -> LiftSet {
        LiftSet {
            amount: Amount::Reps(n),
            weight_kg: kg,
            rpe,
        }
    }

    #[test]
    fn a_repeated_block_of_one_exercise_is_its_sets() {
        let l = lifts_of("Squat 3x\n- Back squat 5reps 100kg\n- Rest 2m");
        assert_eq!(l.len(), 1);
        assert_eq!(l[0].name, "Back squat");
        assert_eq!(l[0].sets, vec![reps(5, Some(100.0), None); 3]);
        assert_eq!(l[0].rest_s, Some(120));
        assert_eq!(l[0].superset, None);
    }

    #[test]
    fn rir_reads_as_rpe_and_the_block_names_unlabelled_work() {
        let l = lifts_of("Row 2x\n- 8reps RIR 2\n- Rest 90s");
        assert_eq!(l[0].name, "Row");
        assert_eq!(l[0].sets, vec![reps(8, None, Some(8.0)); 2]);
        assert_eq!(l[0].sets[0].rir(), Some(2.0));
    }

    #[test]
    fn a_repeated_block_of_several_exercises_is_a_superset() {
        let l = lifts_of("Circuit 3x\n- Plank 45s RPE 6\n- Dead bug 10reps\n- Rest 1m");
        assert_eq!(l.len(), 2);
        assert!(l.iter().all(|x| x.superset.as_deref() == Some("Circuit")));
        assert_eq!(l[0].sets.len(), 3);
        assert_eq!(l[0].sets[0].amount, Amount::Seconds(45));
        assert_eq!(l[0].rest_s, Some(0), "straight on to the next exercise");
        assert_eq!(l[1].rest_s, Some(60));
    }

    #[test]
    fn warmups_and_sets_of_one_exercise_join() {
        let l = lifts_of(
            "Warmup\n- 10m RPE 3\n- Bench press 5reps 40kg\n\n- Bench press 5reps 80kg\n- Rest 2m\n- Bench press 3reps 85kg\n- Bench press lap",
        );
        assert_eq!(l.len(), 1, "{l:?}");
        assert_eq!(l[0].warmups, vec![reps(5, Some(40.0), None)]);
        assert_eq!(l[0].sets.len(), 3);
        assert_eq!(l[0].sets[1], reps(3, Some(85.0), None));
        assert_eq!(l[0].sets[2].amount, Amount::Max);
        assert_eq!(l[0].rest_s, Some(120));
    }

    #[test]
    fn straight_exercises_stay_apart_and_cool_downs_are_left_out() {
        let l = lifts_of(
            "Main\n- Squat 5reps\n- Bench press 5reps \"pause\"\n\nCooldown\n- Stretch 10m",
        );
        let names: Vec<&str> = l.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, ["Squat", "Bench press"]);
        assert_eq!(l[1].note, "pause");
        assert!(l.iter().all(|x| x.superset.is_none()));
    }

    #[test]
    fn an_exercise_done_only_as_warm_up_counts_as_work() {
        let l = lifts_of("Warmup\n- Band pull-apart 15reps");
        assert_eq!(l[0].sets, vec![reps(15, None, None)]);
        assert!(l[0].warmups.is_empty());
    }

    #[test]
    fn lifts_become_a_workout_that_reads_back_as_them() {
        let lift = |name: &str, sets: Vec<LiftSet>, rest: u32| Lift {
            name: name.into(),
            sets,
            rest_s: Some(rest),
            ..Lift::default()
        };
        let mut squat = lift(
            "Barbell Full Squat",
            vec![reps(8, Some(61.2), None); 3],
            150,
        );
        squat.warmups = vec![reps(6, Some(20.4), None), reps(8, Some(43.1), None)];
        squat.note = "brace".into();
        let bench = lift(
            "Barbell Bench Press",
            vec![
                reps(8, Some(52.2), None),
                reps(6, Some(55.0), None),
                reps(5, None, Some(10.0)),
            ],
            120,
        );
        let mut curl = lift("Barbell Curl", vec![reps(10, Some(29.5), None); 2], 0);
        curl.superset = Some("Arms".into());
        let mut raise = lift(
            "Dumbbell Lateral Raise",
            vec![reps(12, Some(6.8), None); 2],
            90,
        );
        raise.superset = Some("Arms".into());
        let plank = lift(
            "Front Plank",
            vec![LiftSet {
                amount: Amount::Seconds(60),
                weight_kg: None,
                rpe: None,
            }],
            60,
        );
        let all = vec![squat, bench, curl, raise, plank];
        let w = workout("Full Body A", "From openGym", &all);
        assert_eq!((w.sport, w.name.as_str()), (Sport::Strength, "Full Body A"));
        assert_eq!(lifts(&w), all);
    }

    #[test]
    fn built_in_strength_workouts_read() {
        for w in crate::builtin_workouts()
            .into_iter()
            .filter(|w| w.workout.sport == Sport::Strength)
        {
            let l = lifts(&w.workout);
            assert!(!l.is_empty(), "{}", w.id);
            assert!(l.iter().all(|x| !x.sets.is_empty()), "{}", w.id);
        }
    }
}
