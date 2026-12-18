//! Plan templates in the library, and the built-in ones. Built-ins are
//! read-only; a plan made from one keeps its own copy and a link to it.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::library::builtin_workouts;
use crate::plan::PlanSpec;
use crate::plan_text::parse_phases;

/// A plan template in the library.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PlanTemplate {
    /// `builtin:<slug>` for built-ins, else the custom template's id.
    pub id: String,
    pub builtin: bool,
    /// The template (or plan's template) it was saved from.
    #[serde(default)]
    pub derived_from: Option<String>,
    /// The built-in template this custom one is saved over: listed in its
    /// place until deleted, which brings the built-in back.
    #[serde(default)]
    pub replaces: Option<String>,
    pub spec: PlanSpec,
}

/// (slug, name, description, phases as plan text)
type Def = (&'static str, &'static str, &'static str, &'static str);

const DEFS: &[Def] = &[
    (
        "bike-base-8",
        "Bike base, 8 weeks",
        "Aerobic base: endurance and tempo rides, three load weeks then one easier.",
        "Phase \"Base\" 8w kind=base pattern=1,1,1,0.6 volume=+6% intensity=+0%\n  Tue #builtin:bike-endurance-90\n  Wed #builtin:bike-tempo-2x20\n  Thu #builtin:bike-recovery fixed\n  Sat #builtin:bike-long-3h\n  Sun #builtin:bike-endurance-90",
    ),
    (
        "bike-event-12",
        "Bike event build, 12 weeks",
        "Base, build and peak towards an A race, then a taper and race week. End it on the event.",
        "Phase \"Base\" 4w kind=base pattern=1,1,1,0.6 volume=+6% intensity=+0%\n  Tue #builtin:bike-endurance-90\n  Wed #builtin:bike-sweetspot-3x12\n  Thu #builtin:bike-recovery fixed\n  Sat #builtin:bike-long-3h\n  Sun #builtin:bike-endurance-90\nPhase \"Build\" 4w kind=build pattern=1,1,1,0.6 volume=+4% intensity=+1%\n  Tue #builtin:bike-vo2-5x4\n  Wed #builtin:bike-recovery fixed\n  Thu #builtin:bike-threshold-2x20\n  Sat #builtin:bike-long-3h\n  Sun #builtin:bike-endurance-90\nPhase \"Peak\" 2w kind=peak pattern=1,0.8 volume=+0% intensity=+1%\n  Tue #builtin:bike-30-30\n  Thu #builtin:bike-overunder-3x9\n  Sat #builtin:bike-long-3h\nPhase \"Taper\" 1w kind=taper pattern=0.6 volume=+0% intensity=+0%\n  Tue #builtin:bike-vo2-5x4\n  Thu #builtin:bike-endurance-90\n  Sat #builtin:bike-sprints fixed\nPhase \"Race week\" 1w kind=race pattern=0.5 volume=+0% intensity=+0%\n  Tue #builtin:bike-sprints fixed\n  Thu #builtin:bike-recovery fixed",
    ),
    (
        "run-10k-10",
        "10 km build, 10 weeks",
        "Easy volume with strides, then threshold and VO2max work, and a two-week taper.",
        "Phase \"Base\" 4w kind=base pattern=1,1,1,0.7 volume=+8% intensity=+0%\n  Tue #builtin:run-easy-45\n  Thu #builtin:run-strides\n  Sat #builtin:run-recovery fixed\n  Sun #builtin:run-long-90\nPhase \"Build\" 4w kind=build pattern=1,1,1,0.7 volume=+5% intensity=+1%\n  Tue #builtin:run-threshold-3x10\n  Thu #builtin:run-vo2-6x3\n  Sat #builtin:run-easy-45\n  Sun #builtin:run-long-90\nPhase \"Taper\" 2w kind=taper pattern=0.7,0.5 volume=+0% intensity=+0%\n  Tue #builtin:run-vo2-6x3\n  Thu #builtin:run-strides fixed\n  Sun #builtin:run-easy-45",
    ),
    (
        "run-polarised-6",
        "Polarised running, 6 weeks",
        "About 80 % easy and 20 % hard: one hard session and one hill session a week.",
        "Phase \"Polarised\" 6w kind=build pattern=1,1,0.7 volume=+5% intensity=+0%\n  Mon #builtin:run-recovery fixed\n  Tue #builtin:run-vo2-6x3\n  Wed #builtin:run-easy-45\n  Fri #builtin:run-hills-8x60\n  Sat #builtin:run-easy-45\n  Sun #builtin:run-long-90",
    ),
    (
        "strength-maintenance-4",
        "Strength maintenance, 4 weeks",
        "Two sessions a week to keep strength alongside endurance training.",
        "Phase \"Maintenance\" 4w kind=base pattern=1,1,1,0.6 volume=+0% intensity=+2%\n  Mon #builtin:strength-full-body\n  Thu #builtin:strength-lower",
    ),
];

/// Every built-in plan template.
pub fn builtin_templates() -> Vec<PlanTemplate> {
    let names: Vec<(String, String)> = builtin_workouts()
        .into_iter()
        .map(|w| (w.id, w.workout.name))
        .collect();
    DEFS.iter()
        .map(|(slug, name, description, text)| PlanTemplate {
            id: format!("builtin:{slug}"),
            builtin: true,
            derived_from: None,
            replaces: None,
            spec: PlanSpec {
                name: name.to_string(),
                description: description.to_string(),
                phases: parse_phases(text, &names)
                    .unwrap_or_else(|e| panic!("built-in plan {slug}: {e}")),
            },
        })
        .collect()
}

pub fn builtin_template(id: &str) -> Option<PlanTemplate> {
    builtin_templates().into_iter().find(|t| t.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_templates_parse() {
        let all = builtin_templates();
        assert_eq!(all.len(), DEFS.len());
        let event = builtin_template("builtin:bike-event-12").unwrap();
        assert_eq!(event.spec.total_weeks(), 12);
        assert!(all.iter().all(|t| !t.spec.workout_ids().is_empty()));
    }
}
