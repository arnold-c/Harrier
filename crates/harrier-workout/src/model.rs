//! A workout: a sport and a tree of steps and repeat blocks. Targets are
//! kept relative (zones, percentages of thresholds) where the author made
//! them so, and resolve on the planned date.

use harrier_core::{Sport, ZoneKind, ZoneRef};
use serde::{Deserialize, Serialize};
use specta::Type;

/// A structured workout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Workout {
    pub name: String,
    pub sport: Sport,
    #[serde(default)]
    pub sub_sport: Option<String>,
    #[serde(default)]
    pub description: String,
    /// Pool length for swims, m.
    #[serde(default)]
    pub pool_length_m: Option<f64>,
    pub items: Vec<WorkoutItem>,
}

/// A step, or a block of items repeated some number of times.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum WorkoutItem {
    Step(WorkoutStep),
    Block(WorkoutBlock),
}

/// Items done `repeat` times in order. A block with `repeat` 1 is a
/// labelled section such as a warm-up.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct WorkoutBlock {
    #[serde(default)]
    pub label: Option<String>,
    pub repeat: u32,
    pub items: Vec<WorkoutItem>,
}

/// One step: how long, how hard, and what it is for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct WorkoutStep {
    #[serde(default)]
    pub label: Option<String>,
    pub length: StepLength,
    #[serde(default)]
    pub intensity: StepIntensity,
    #[serde(default)]
    pub target: Option<StepTarget>,
    /// Cadence, rpm (or spm for runs).
    #[serde(default)]
    pub cadence: Option<ValueRange>,
    #[serde(default)]
    pub note: Option<String>,
}

/// How long a step lasts.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StepLength {
    Time {
        seconds: f64,
    },
    Distance {
        metres: f64,
    },
    /// Repetitions of an exercise, for strength steps.
    Reps {
        reps: u32,
    },
    /// Until the lap button.
    Open,
}

/// What a step is for; devices and exports use it to colour and group.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum StepIntensity {
    #[default]
    Active,
    Warmup,
    Cooldown,
    Recovery,
    Rest,
}

impl StepIntensity {
    pub const ALL: [StepIntensity; 5] = [
        StepIntensity::Active,
        StepIntensity::Warmup,
        StepIntensity::Cooldown,
        StepIntensity::Recovery,
        StepIntensity::Rest,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            StepIntensity::Active => "active",
            StepIntensity::Warmup => "warmup",
            StepIntensity::Cooldown => "cooldown",
            StepIntensity::Recovery => "recovery",
            StepIntensity::Rest => "rest",
        }
    }

    /// True for the steps plans scale with volume: the work, not warm-up,
    /// cool-down or rest.
    pub fn is_work(self) -> bool {
        self == StepIntensity::Active
    }
}

/// A low and high value; equal for a single value.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
pub struct ValueRange {
    pub low: f64,
    pub high: f64,
}

impl ValueRange {
    pub fn single(v: f64) -> Self {
        Self { low: v, high: v }
    }

    pub fn mid(&self) -> f64 {
        0.5 * (self.low + self.high)
    }

    pub fn scaled(&self, k: f64) -> Self {
        Self {
            low: self.low * k,
            high: self.high * k,
        }
    }
}

/// A step's intensity target: a kind with a range in its unit, held
/// steady or ramped from low to high over the step.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
pub struct StepTarget {
    pub kind: TargetKind,
    pub range: ValueRange,
    #[serde(default)]
    pub ramp: bool,
}

/// What a target's range measures.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TargetKind {
    /// Zone numbers from 1, of the zone set of `zone_kind` in effect.
    Zone { zone_kind: ZoneKind },
    /// Percentages of a threshold or derived value in effect. A percentage
    /// of threshold pace is of its speed: 90 % is slower.
    Percent { of: ZoneRef },
    /// Watts.
    Power,
    /// Beats per minute.
    HeartRate,
    /// Metres per second.
    Speed,
    /// Perceived exertion, 1 to 10.
    Rpe,
    /// Reps in reserve: how many more reps the set leaves; 0 is failure.
    Rir,
    /// A strength load, kg.
    Weight,
}

impl Workout {
    /// Every step in the order it is done, repeats expanded.
    pub fn expanded(&self) -> Vec<&WorkoutStep> {
        self.expanded_with_paths()
            .into_iter()
            .map(|(_, s)| s)
            .collect()
    }

    /// Every step in the order it is done, repeats expanded, each with the
    /// index path from the top items down to the step it repeats.
    pub fn expanded_with_paths(&self) -> Vec<(Vec<u32>, &WorkoutStep)> {
        let mut out = Vec::new();
        expand(&self.items, &mut Vec::new(), &mut out);
        out
    }
}

fn expand<'a>(
    items: &'a [WorkoutItem],
    path: &mut Vec<u32>,
    out: &mut Vec<(Vec<u32>, &'a WorkoutStep)>,
) {
    for (i, item) in items.iter().enumerate() {
        path.push(i as u32);
        match item {
            WorkoutItem::Step(s) => out.push((path.clone(), s)),
            WorkoutItem::Block(b) => {
                for _ in 0..b.repeat {
                    expand(&b.items, path, out);
                }
            }
        }
        path.pop();
    }
}

/// Applies `f` to every step in place, depth first.
pub fn for_each_step_mut(items: &mut [WorkoutItem], f: &mut impl FnMut(&mut WorkoutStep)) {
    for item in items {
        match item {
            WorkoutItem::Step(s) => f(s),
            WorkoutItem::Block(b) => for_each_step_mut(&mut b.items, f),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(seconds: f64) -> WorkoutItem {
        WorkoutItem::Step(WorkoutStep {
            label: None,
            length: StepLength::Time { seconds },
            intensity: StepIntensity::Active,
            target: None,
            cadence: None,
            note: None,
        })
    }

    #[test]
    fn expands_nested_repeats() {
        let w = Workout {
            name: "w".into(),
            sport: Sport::Bike,
            sub_sport: None,
            description: String::new(),
            pool_length_m: None,
            items: vec![
                step(600.0),
                WorkoutItem::Block(WorkoutBlock {
                    label: None,
                    repeat: 2,
                    items: vec![
                        step(60.0),
                        WorkoutItem::Block(WorkoutBlock {
                            label: None,
                            repeat: 3,
                            items: vec![step(10.0)],
                        }),
                    ],
                }),
            ],
        };
        let lengths: Vec<_> = w
            .expanded()
            .iter()
            .map(|s| match s.length {
                StepLength::Time { seconds } => seconds,
                _ => 0.0,
            })
            .collect();
        assert_eq!(
            lengths,
            vec![600.0, 60.0, 10.0, 10.0, 10.0, 60.0, 10.0, 10.0, 10.0]
        );
    }

    #[test]
    fn serialises_with_tags() {
        let t = StepTarget {
            kind: TargetKind::Percent {
                of: ZoneRef::Threshold(harrier_core::ThresholdKind::Ftp),
            },
            range: ValueRange::single(90.0),
            ramp: false,
        };
        assert_eq!(
            serde_json::to_value(t).unwrap(),
            serde_json::json!({"kind": {"type": "percent", "of": "ftp"}, "range": {"low": 90.0, "high": 90.0}, "ramp": false})
        );
    }
}
