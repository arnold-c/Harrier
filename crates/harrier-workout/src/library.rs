//! The workout library's records, and the built-in workouts every sport
//! starts with. Built-ins are read-only; duplicating one makes a custom
//! workout that records where it came from.

use harrier_core::Sport;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::model::Workout;
use crate::text::parse_steps;

/// Prefix of built-in workout ids.
pub const BUILTIN_PREFIX: &str = "builtin:";

/// A workout in the library.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct LibraryWorkout {
    /// `builtin:<slug>` for built-ins, else the custom workout's id.
    pub id: String,
    /// Bumped on every save, so a planned workout knows which it used.
    pub version: u32,
    pub builtin: bool,
    /// The workout this one was duplicated from.
    #[serde(default)]
    pub derived_from: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    /// The workout this is a variant of (indoor, outdoor, treadmill).
    #[serde(default)]
    pub variant_of: Option<String>,
    /// The variant's label, such as "Indoor".
    #[serde(default)]
    pub variant: Option<String>,
    pub workout: Workout,
}

impl LibraryWorkout {
    pub fn is_builtin_id(id: &str) -> bool {
        id.starts_with(BUILTIN_PREFIX)
    }

    /// The id of the workout its family of variants is named after.
    pub fn family(&self) -> &str {
        self.variant_of.as_deref().unwrap_or(&self.id)
    }
}

/// (slug, sport, name, tags, description, steps)
type Def = (
    &'static str,
    Sport,
    &'static str,
    &'static [&'static str],
    &'static str,
    &'static str,
);

const DEFS: &[Def] = &[
    // ---- Bike ----
    (
        "bike-recovery",
        Sport::Bike,
        "Recovery spin",
        &["recovery"],
        "Easy spinning to recover.",
        "- 45m Z1 85-95rpm",
    ),
    (
        "bike-endurance-90",
        Sport::Bike,
        "Endurance 90 min",
        &["endurance"],
        "Steady aerobic riding.",
        "Warmup\n- 10m ramp 50-65%\n\n- 70m Z2\n\nCooldown\n- 10m Z1",
    ),
    (
        "bike-long-3h",
        Sport::Bike,
        "Long ride 3 h",
        &["endurance", "long"],
        "Long aerobic ride; fuel early.",
        "Warmup\n- 15m ramp 50-65%\n\n- 2h35m Z2\n\nCooldown\n- 10m Z1",
    ),
    (
        "bike-tempo-2x20",
        Sport::Bike,
        "Tempo 2×20",
        &["tempo"],
        "Two long tempo blocks.",
        "Warmup\n- 10m ramp 50-75%\n\nMain 2x\n- 20m 76-87%\n- Recover 5m Z1\n\nCooldown\n- 10m Z1",
    ),
    (
        "bike-sweetspot-3x12",
        Sport::Bike,
        "Sweet spot 3×12",
        &["sweet-spot"],
        "Sub-threshold blocks.",
        "Warmup\n- 10m ramp 50-75%\n\nMain 3x\n- 12m 88-94%\n- Recover 4m Z1\n\nCooldown\n- 10m Z1",
    ),
    (
        "bike-threshold-2x20",
        Sport::Bike,
        "Threshold 2×20",
        &["threshold"],
        "Classic FTP builder.",
        "Warmup\n- 15m ramp 50-80%\n\nMain 2x\n- 20m 95-100%\n- Recover 5m Z1\n\nCooldown\n- 10m Z1",
    ),
    (
        "bike-overunder-3x9",
        Sport::Bike,
        "Over-unders 3×9",
        &["threshold"],
        "Alternate just under and over FTP.",
        "Warmup\n- 15m ramp 50-80%\n\nMain 3x\n- 2m 95%\n- 1m 105%\n- 2m 95%\n- 1m 105%\n- 2m 95%\n- 1m 105%\n- Recover 5m Z1\n\nCooldown\n- 10m Z1",
    ),
    (
        "bike-vo2-5x4",
        Sport::Bike,
        "VO2max 5×4",
        &["vo2max"],
        "Hard four-minute intervals.",
        "Warmup\n- 15m ramp 50-80%\n\nMain 5x\n- 4m 110-120%\n- Recover 4m Z1\n\nCooldown\n- 10m Z1",
    ),
    (
        "bike-30-30",
        Sport::Bike,
        "30/30s 3×10",
        &["vo2max"],
        "Short on/off VO2 work.",
        "Warmup\n- 15m ramp 50-80%\n\nMain 3x\n  Set 10x\n    - 30s 130%\n    - Recover 30s 50%\n  - Recover 5m Z1\n\nCooldown\n- 10m Z1",
    ),
    (
        "bike-sprints",
        Sport::Bike,
        "Sprints 8×10 s",
        &["sprint", "neuromuscular"],
        "Maximal standing sprints.",
        "Warmup\n- 15m ramp 50-75%\n\nMain 8x\n- 10s RPE 10 #active \"all out\"\n- Recover 4m50s Z1\n\nCooldown\n- 10m Z1",
    ),
    (
        "bike-ftp-test-20",
        Sport::Bike,
        "20-minute FTP test",
        &["test"],
        "FTP ≈ 95 % of the 20-minute average.",
        "Warmup\n- 15m ramp 50-80%\n- 5m 110%\n- 10m Z1\n\n- 20m RPE 10 \"best sustainable effort\"\n\nCooldown\n- 10m Z1",
    ),
    (
        "bike-cp-test-3-12",
        Sport::Bike,
        "CP test 3 + 12 min",
        &["test"],
        "Two maximal efforts for CP and W′.",
        "Warmup\n- 15m ramp 50-80%\n  Openers 3x\n    - 30s 100% #active\n    - 30s Z1\n- 5m Z1\n\n- 3m RPE 10 \"all out\"\n- Recover 30m Z1\n- 12m RPE 10 \"all out\"\n\nCooldown\n- 10m Z1",
    ),
    // ---- Run ----
    (
        "run-recovery",
        Sport::Run,
        "Recovery run",
        &["recovery"],
        "Very easy, conversational.",
        "- 30m Z1",
    ),
    (
        "run-easy-45",
        Sport::Run,
        "Easy run 45 min",
        &["endurance"],
        "Aerobic base run.",
        "- 45m Z2",
    ),
    (
        "run-long-90",
        Sport::Run,
        "Long run 90 min",
        &["endurance", "long"],
        "Long aerobic run.",
        "- 1h30m Z2",
    ),
    (
        "run-strides",
        Sport::Run,
        "Easy run with strides",
        &["endurance", "neuromuscular"],
        "Easy running then relaxed fast strides.",
        "- 40m Z2\n\nStrides 6x\n- 20s 115% \"relaxed, fast\"\n- Recover 40s Z1\n\nCooldown\n- 5m Z1",
    ),
    (
        "run-tempo-20",
        Sport::Run,
        "Tempo 20 min",
        &["tempo"],
        "Comfortably hard.",
        "Warmup\n- 15m Z1-Z2\n\n- 20m 88-92%\n\nCooldown\n- 10m Z1",
    ),
    (
        "run-threshold-3x10",
        Sport::Run,
        "Threshold 3×10",
        &["threshold"],
        "Cruise intervals at threshold pace.",
        "Warmup\n- 15m Z1-Z2\n\nMain 3x\n- 10m 97-100%\n- Recover 2m Z1\n\nCooldown\n- 10m Z1",
    ),
    (
        "run-vo2-6x3",
        Sport::Run,
        "VO2max 6×3",
        &["vo2max"],
        "Hard three-minute repeats.",
        "Warmup\n- 15m Z1-Z2\n\nMain 6x\n- 3m 105-110%\n- Recover 2m Z1\n\nCooldown\n- 10m Z1",
    ),
    (
        "run-hills-8x60",
        Sport::Run,
        "Hill repeats 8×60 s",
        &["vo2max", "strength"],
        "Strong uphill, jog down.",
        "Warmup\n- 15m Z1-Z2\n\nHills 8x\n- 60s RPE 9 \"uphill\"\n- Recover 2m RPE 2 \"jog down\"\n\nCooldown\n- 10m Z1",
    ),
    (
        "run-5k-test",
        Sport::Run,
        "5 km time trial",
        &["test"],
        "Threshold pace ≈ 5 km pace × 0.93.",
        "Warmup\n- 15m Z1-Z2\n  Strides 4x\n    - 20s 110% #active\n    - 40s Z1\n\n- 5km RPE 10 \"time trial\"\n\nCooldown\n- 10m Z1",
    ),
    // ---- Swim ----
    (
        "swim-endurance",
        Sport::Swim,
        "Endurance swim",
        &["endurance"],
        "Steady aerobic sets.",
        "Warmup\n- 400mtr RPE 3\n\nMain 8x\n- 100mtr RPE 6\n- Rest 15s\n\nCooldown\n- 200mtr RPE 2",
    ),
    (
        "swim-threshold",
        Sport::Swim,
        "Threshold 10×100",
        &["threshold"],
        "At critical swim speed.",
        "Warmup\n- 400mtr RPE 3\n\nMain 10x\n- 100mtr 100%\n- Rest 10s\n\nCooldown\n- 200mtr RPE 2",
    ),
    (
        "swim-css-test",
        Sport::Swim,
        "CSS test 400 + 200",
        &["test"],
        "CSS from the 400 m and 200 m times.",
        "Warmup\n- 400mtr RPE 3\n\n- 400mtr RPE 10 \"time it\"\n- Rest 5m\n- 200mtr RPE 10 \"time it\"\n\nCooldown\n- 200mtr RPE 2",
    ),
    // ---- Walk, hike ----
    (
        "walk-brisk",
        Sport::Walk,
        "Brisk walk",
        &["recovery", "endurance"],
        "",
        "- 1h Z1-Z2",
    ),
    (
        "hike-long",
        Sport::Hike,
        "Long hike",
        &["endurance", "long"],
        "Steady climbing; keep it aerobic.",
        "- 3h Z2",
    ),
    // ---- Row ----
    (
        "row-steady-40",
        Sport::Row,
        "Steady row 40 min",
        &["endurance"],
        "",
        "Warmup\n- 5m Z1 20spm\n\n- 30m Z2 20-22spm\n\nCooldown\n- 5m Z1",
    ),
    (
        "row-threshold-4x8",
        Sport::Row,
        "Threshold 4×8",
        &["threshold"],
        "",
        "Warmup\n- 10m ramp 50-75%\n\nMain 4x\n- 8m 95-100% 26-28spm\n- Recover 3m Z1\n\nCooldown\n- 5m Z1",
    ),
    (
        "row-2k-test",
        Sport::Row,
        "2 km test",
        &["test"],
        "",
        "Warmup\n- 10m ramp 50-75%\n  Openers 3x\n    - 20s 110% #active\n    - 40s Z1\n\n- 2km RPE 10 \"all out\"\n\nCooldown\n- 10m Z1",
    ),
    // ---- Ski ----
    (
        "ski-endurance",
        Sport::Ski,
        "Endurance ski",
        &["endurance"],
        "",
        "- 1h30m Z2 HR",
    ),
    (
        "ski-intervals-5x5",
        Sport::Ski,
        "Intervals 5×5",
        &["threshold"],
        "",
        "Warmup\n- 15m Z1-Z2 HR\n\nMain 5x\n- 5m Z4 HR\n- Recover 3m Z1 HR\n\nCooldown\n- 10m Z1 HR",
    ),
    // ---- Strength ----
    (
        "strength-full-body",
        Sport::Strength,
        "Full body",
        &["strength"],
        "",
        "Squat 3x\n- Back squat 5reps RPE 8\n- Rest 2m\n\nBench 3x\n- Bench press 5reps RPE 8\n- Rest 2m\n\nRow 3x\n- Barbell row 8reps RPE 7\n- Rest 90s",
    ),
    (
        "strength-lower",
        Sport::Strength,
        "Lower body",
        &["strength"],
        "",
        "Squat 4x\n- Back squat 5reps RPE 8\n- Rest 3m\n\nDeadlift 3x\n- Romanian deadlift 8reps RPE 7\n- Rest 2m\n\nLunge 3x\n- Walking lunge 10reps RPE 7\n- Rest 90s",
    ),
    (
        "strength-upper",
        Sport::Strength,
        "Upper body",
        &["strength"],
        "",
        "Press 4x\n- Overhead press 6reps RPE 8\n- Rest 2m\n\nPull 4x\n- Pull-up 6reps RPE 8\n- Rest 2m\n\nPush 3x\n- Push-up 12reps RPE 7\n- Rest 90s",
    ),
    (
        "strength-core",
        Sport::Strength,
        "Core and mobility",
        &["strength", "recovery"],
        "",
        "Circuit 4x\n- Plank 45s RPE 6\n- Side plank 30s RPE 6\n- Dead bug 10reps RPE 5\n- Rest 1m",
    ),
    // ---- Other ----
    (
        "other-mobility",
        Sport::Other,
        "Mobility / yoga",
        &["recovery"],
        "",
        "- 30m RPE 3",
    ),
];

/// (slug, base slug, label, sub-sport, steps) of built-in variants.
type VariantDef = (
    &'static str,
    &'static str,
    &'static str,
    Option<&'static str>,
    Option<&'static str>,
);

const VARIANTS: &[VariantDef] = &[
    (
        "bike-endurance-90-indoor",
        "bike-endurance-90",
        "Indoor",
        Some("indoor_cycling"),
        Some("Warmup\n- 10m ramp 50-65%\n\n- 60m Z2 85-95rpm\n\nCooldown\n- 10m Z1"),
    ),
    (
        "bike-threshold-2x20-indoor",
        "bike-threshold-2x20",
        "Indoor",
        Some("indoor_cycling"),
        None,
    ),
    (
        "run-easy-45-treadmill",
        "run-easy-45",
        "Treadmill",
        Some("treadmill"),
        Some("- 45m 75-80%"),
    ),
    (
        "run-threshold-3x10-treadmill",
        "run-threshold-3x10",
        "Treadmill",
        Some("treadmill"),
        None,
    ),
    (
        "swim-threshold-lcm",
        "swim-threshold",
        "Long course (50 m)",
        Some("lap_swimming"),
        None,
    ),
];

/// Every built-in workout and variant, version 1.
pub fn builtin_workouts() -> Vec<LibraryWorkout> {
    let mut all: Vec<LibraryWorkout> = DEFS
        .iter()
        .map(
            |(slug, sport, name, tags, description, text)| LibraryWorkout {
                id: format!("{BUILTIN_PREFIX}{slug}"),
                version: 1,
                builtin: true,
                derived_from: None,
                tags: tags.iter().map(|t| t.to_string()).collect(),
                variant_of: None,
                variant: None,
                workout: Workout {
                    name: name.to_string(),
                    sport: *sport,
                    sub_sport: None,
                    description: description.to_string(),
                    pool_length_m: (*sport == Sport::Swim).then_some(25.0),
                    items: parse_steps(text, *sport)
                        .unwrap_or_else(|e| panic!("built-in workout {slug}: {e}")),
                },
            },
        )
        .collect();
    let variants: Vec<LibraryWorkout> = VARIANTS
        .iter()
        .map(|(slug, base, label, sub, text)| {
            let base_id = format!("{BUILTIN_PREFIX}{base}");
            let b = all
                .iter()
                .find(|w| w.id == base_id)
                .unwrap_or_else(|| panic!("variant {slug} of unknown {base}"));
            let mut w = b.workout.clone();
            w.name = format!("{} ({label})", w.name);
            w.sub_sport = sub.map(str::to_string);
            if w.sport == Sport::Swim && label.contains("50 m") {
                w.pool_length_m = Some(50.0);
            }
            if let Some(text) = text {
                w.items = parse_steps(text, w.sport)
                    .unwrap_or_else(|e| panic!("built-in variant {slug}: {e}"));
            }
            LibraryWorkout {
                id: format!("{BUILTIN_PREFIX}{slug}"),
                version: 1,
                builtin: true,
                derived_from: None,
                tags: b.tags.clone(),
                variant_of: Some(base_id),
                variant: Some(label.to_string()),
                workout: w,
            }
        })
        .collect();
    all.extend(variants);
    all
}

/// A built-in workout by id.
pub fn builtin_workout(id: &str) -> Option<LibraryWorkout> {
    builtin_workouts().into_iter().find(|w| w.id == id)
}

/// A custom copy of `w` named "<name> (copy)", not yet saved.
pub fn duplicate(w: &LibraryWorkout) -> LibraryWorkout {
    LibraryWorkout {
        id: String::new(),
        version: 0,
        builtin: false,
        derived_from: Some(w.id.clone()),
        tags: w.tags.clone(),
        variant_of: None,
        variant: None,
        workout: Workout {
            name: format!("{} (copy)", w.workout.name),
            ..w.workout.clone()
        },
    }
}

/// A custom variant of `w` labelled `label`, not yet saved. It joins `w`'s
/// family.
pub fn variant(w: &LibraryWorkout, label: &str) -> LibraryWorkout {
    LibraryWorkout {
        variant_of: Some(w.family().to_string()),
        variant: Some(label.to_string()),
        workout: Workout {
            name: format!("{} ({label})", w.workout.name),
            ..w.workout.clone()
        },
        ..duplicate(w)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resolve::Context;
    use crate::resolve::tests::{day, profile};
    use std::collections::HashSet;

    #[test]
    fn builtins_parse_and_have_unique_ids() {
        let all = builtin_workouts();
        let ids: HashSet<_> = all.iter().map(|w| w.id.clone()).collect();
        assert_eq!(ids.len(), all.len());
        for sport in Sport::ALL {
            assert!(
                all.iter().any(|w| w.workout.sport == *sport),
                "{sport} has workouts"
            );
        }
    }

    #[test]
    fn builtins_estimate_to_plausible_loads() {
        let p = profile();
        for w in builtin_workouts() {
            let e = Context::new(&p, w.workout.sport, day()).estimate(&w.workout);
            assert!(
                e.duration_s > 600.0 && e.duration_s < 4.0 * 3600.0,
                "{}: {}",
                w.id,
                e.duration_s
            );
            let load = e.load(harrier_metrics::pmc::LoadModel::Coggan, w.workout.sport);
            assert!(load > 5.0 && load < 400.0, "{}: {load}", w.id);
        }
    }

    #[test]
    fn variants_belong_to_their_base() {
        let all = builtin_workouts();
        let indoor = all
            .iter()
            .find(|w| w.id == "builtin:bike-endurance-90-indoor")
            .unwrap();
        assert_eq!(indoor.family(), "builtin:bike-endurance-90");
        assert_eq!(indoor.workout.sub_sport.as_deref(), Some("indoor_cycling"));
        let v = variant(indoor, "Rollers");
        assert_eq!(v.family(), "builtin:bike-endurance-90");
        assert_eq!(v.variant.as_deref(), Some("Rollers"));
    }

    #[test]
    fn duplicates_record_their_source() {
        let w = builtin_workout("builtin:bike-vo2-5x4").unwrap();
        let d = duplicate(&w);
        assert_eq!(d.derived_from.as_deref(), Some("builtin:bike-vo2-5x4"));
        assert!(!d.builtin);
        assert_eq!(d.workout.items, w.workout.items);
    }
}
