//! Plans from another app's strength routines: an openGym backup or plan
//! file becomes custom library workouts, one per routine, and an unsaved
//! plan template laying them out as openGym schedules them, for the plan
//! editor to show before it is saved. Importing the same routines again
//! updates their workouts rather than adding more.

use harrier_import::opengym::routines::{Routines, Schedule};
use harrier_workout::lifts::workout;
use harrier_workout::{LibraryWorkout, PhaseKind, PlanPhase, PlanSlot, PlanSpec, PlanTemplate};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{Library, Result, ServiceError};

/// How the imported plan lays out its routines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ImportSchedule {
    /// On fixed weekdays, every week.
    Weekly,
    /// Routines and rest days in turn, day after day, over the weeks it
    /// takes to come back round to Monday.
    Rotation,
}

impl From<Schedule> for ImportSchedule {
    fn from(s: Schedule) -> Self {
        match s {
            Schedule::Weekly => ImportSchedule::Weekly,
            Schedule::Rotation => ImportSchedule::Rotation,
        }
    }
}

impl From<ImportSchedule> for Schedule {
    fn from(s: ImportSchedule) -> Self {
        match s {
            ImportSchedule::Weekly => Schedule::Weekly,
            ImportSchedule::Rotation => Schedule::Rotation,
        }
    }
}

/// An imported plan template, not yet saved, and what came with it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PlanImport {
    pub template: PlanTemplate,
    /// The schedule laid out.
    pub schedule: ImportSchedule,
    /// Every schedule the file has, the one the app runs first.
    pub schedules: Vec<ImportSchedule>,
    /// Library workouts made or updated, one per routine.
    pub workouts: u32,
    /// What did not carry over, and how it was laid out.
    pub notes: Vec<String>,
}

/// Tag of a workout made from openGym routine `id`.
fn routine_tag(id: &str) -> String {
    format!("opengym:{id}")
}

/// Weeks a plan without a programme of its own starts with: at least
/// four, and whole rotations.
fn default_weeks(cycle: u32) -> u32 {
    cycle * 4u32.div_ceil(cycle.max(1))
}

impl Library {
    /// Reads an openGym backup or plan file into library workouts and an
    /// unsaved plan template laid out by `schedule`, else by the schedule
    /// openGym runs.
    pub fn import_opengym_plan(
        &self,
        bytes: &[u8],
        schedule: Option<ImportSchedule>,
    ) -> Result<PlanImport> {
        let r = harrier_import::opengym::parse_routines(bytes)?;
        let schedules: Vec<ImportSchedule> = r.schedules.iter().map(|s| (*s).into()).collect();
        let schedule = schedule
            .filter(|s| schedules.contains(s))
            .or(schedules.first().copied());
        let weeks = schedule.map(|s| r.weeks(s.into())).unwrap_or_default();
        let ids = self.save_routine_workouts(&r)?;
        let spec = plan_spec(&r, &weeks, &ids);
        let mut notes = r.notes.clone();
        notes.extend(schedule_notes(&r, schedule));
        Ok(PlanImport {
            template: PlanTemplate {
                id: String::new(),
                builtin: false,
                derived_from: None,
                replaces: None,
                spec,
            },
            schedule: schedule.unwrap_or(ImportSchedule::Weekly),
            schedules,
            workouts: ids.len() as u32,
            notes,
        })
    }

    /// [`Self::import_opengym_plan`] of the file at `path`.
    pub fn import_opengym_plan_file(
        &self,
        path: &std::path::Path,
        schedule: Option<ImportSchedule>,
    ) -> Result<PlanImport> {
        let bytes =
            std::fs::read(path).map_err(|e| ServiceError::Io(path.display().to_string(), e))?;
        self.import_opengym_plan(&bytes, schedule)
    }

    /// Saves each routine as a custom strength workout, over the one an
    /// earlier import made of it; returns (routine id, workout id).
    fn save_routine_workouts(&self, r: &Routines) -> Result<Vec<(String, String)>> {
        let existing = self.workouts()?;
        r.routines
            .iter()
            .map(|routine| {
                let tag = routine_tag(&routine.id);
                let s = &routine.session;
                let before = existing
                    .iter()
                    .find(|w| !w.builtin && w.tags.contains(&tag));
                let saved = self.save_workout(&LibraryWorkout {
                    id: before.map(|w| w.id.clone()).unwrap_or_default(),
                    version: before.map_or(0, |w| w.version),
                    builtin: false,
                    derived_from: None,
                    tags: vec!["openGym".into(), tag],
                    variant_of: None,
                    variant: None,
                    workout: workout(&s.name, "Imported from openGym.", &s.lifts),
                })?;
                Ok((routine.id.clone(), saved.id))
            })
            .collect()
    }
}

/// One phase of the routines on their days: each week of a rotation its own
/// week of the phase's rotation, a programme's length and deloads when one
/// came with them.
fn plan_spec(r: &Routines, weeks: &[Vec<(u8, String)>], ids: &[(String, String)]) -> PlanSpec {
    let cycle = weeks.len().max(1) as u32;
    let workout = |routine: &str| {
        ids.iter()
            .find(|(r, _)| r == routine)
            .map(|(_, w)| w.clone())
    };
    let slots = weeks
        .iter()
        .enumerate()
        .flat_map(|(w, days)| {
            days.iter().filter_map(move |(day, routine)| {
                Some(PlanSlot {
                    day: *day,
                    time: None,
                    workout_id: workout(routine)?,
                    progress: true,
                    week: (cycle > 1).then_some(w as u32 + 1),
                })
            })
        })
        .collect();
    let (length, pattern) = match &r.programme {
        Some(p) => (
            p.weeks,
            (0..p.weeks)
                .map(|w| if p.deloads.contains(&w) { 0.6 } else { 1.0 })
                .collect(),
        ),
        None => (default_weeks(cycle), vec![1.0]),
    };
    PlanSpec {
        name: r.name.clone(),
        description: "Imported from openGym.".into(),
        phases: vec![PlanPhase {
            name: "openGym".into(),
            kind: PhaseKind::Build,
            weeks: length,
            pattern,
            volume_pct: 0.0,
            intensity_pct: 0.0,
            cycle,
            slots,
        }],
    }
}

fn schedule_notes(r: &Routines, schedule: Option<ImportSchedule>) -> Vec<String> {
    let mut notes = Vec::new();
    match schedule {
        None => {
            notes.push("openGym has the routines on no days; add them to the plan's slots.".into())
        }
        Some(ImportSchedule::Rotation) => {
            notes.push(format!(
                "openGym's rotation of {} days runs from the plan's first day, so start the \
                 plan on a Monday to keep its order.",
                r.rotation.len()
            ));
            if r.rotation_cut() {
                notes.push(
                    "The rotation is laid out over its first 12 weeks, after which it repeats."
                        .into(),
                );
            }
        }
        Some(ImportSchedule::Weekly) => {}
    }
    if r.programme.is_none() {
        notes.push(
            "No openGym programme came with the routines, so the plan runs 4 weeks without \
             progression; set its length, week pattern and progression in the editor."
                .into(),
        );
    }
    notes
}

#[cfg(test)]
mod tests {
    use super::*;
    use harrier_core::Sport;
    use serde_json::json;

    fn lib() -> (tempfile::TempDir, Library) {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        (dir, lib)
    }

    fn backup() -> String {
        json!({
            "unit": "kg", "restSec": 120, "scheduleMode": "rotation",
            "customEx": [],
            "routines": [
                {"id": "a", "name": "Full Body A", "ex": [{"id": "0043", "sets": 3, "reps": 8, "weight": 60}]},
                {"id": "b", "name": "Full Body B", "ex": [{"id": "0025", "sets": 3, "reps": 8, "weight": 50}]},
            ],
            "week": {"1": ["a"], "5": ["b"]},
            "rotation": {"sequence": ["a", "rest", "b", "rest"]},
            "workouts": [],
        })
        .to_string()
    }

    #[test]
    fn routines_become_workouts_and_a_template() {
        let (_dir, lib) = lib();
        let got = lib.import_opengym_plan(backup().as_bytes(), None).unwrap();
        assert_eq!(
            got.schedules,
            [ImportSchedule::Rotation, ImportSchedule::Weekly]
        );
        assert_eq!(got.schedule, ImportSchedule::Rotation);
        assert_eq!(got.workouts, 2);
        assert!(got.template.id.is_empty(), "not saved yet");

        // A four-day rotation takes four weeks to come back round to Monday.
        let phase = &got.template.spec.phases[0];
        assert_eq!((phase.cycle, phase.weeks), (4, 4));
        assert!(phase.rotation_error().is_none());
        let week1: Vec<u8> = phase
            .slots
            .iter()
            .filter(|s| s.week == Some(1))
            .map(|s| s.day)
            .collect();
        assert_eq!(week1, [0, 2, 4, 6]);

        let w = lib.workout(&phase.slots[0].workout_id).unwrap();
        assert_eq!(
            (w.workout.name.as_str(), w.workout.sport),
            ("Full Body A", Sport::Strength)
        );
        let lifts = harrier_workout::lifts::lifts(&w.workout);
        assert_eq!(lifts[0].name, "Barbell Full Squat");
        assert_eq!(
            (lifts[0].sets.len(), lifts[0].sets[0].weight_kg),
            (3, Some(60.0))
        );

        // The template saves and lays out like any other.
        let start = harrier_workout::plan::monday_of(chrono::Local::now().date_naive());
        let views = lib.preview_plan(&got.template.spec, start).unwrap();
        assert_eq!(views.len(), 14, "4 weeks of a, rest, b, rest");
        lib.save_plan_template(&got.template).unwrap();

        // Again, laid out weekly: the same workouts, updated.
        let again = lib
            .import_opengym_plan(backup().as_bytes(), Some(ImportSchedule::Weekly))
            .unwrap();
        let phase = &again.template.spec.phases[0];
        assert_eq!((phase.cycle, phase.weeks), (1, 4));
        let days: Vec<u8> = phase.slots.iter().map(|s| s.day).collect();
        assert_eq!(days, [0, 4]);
        let customs = lib
            .workouts()
            .unwrap()
            .into_iter()
            .filter(|w| !w.builtin)
            .count();
        assert_eq!(customs, 2, "no duplicates");
        assert_eq!(
            again.template.spec.phases[0].slots[0].workout_id,
            got.template.spec.phases[0].slots[0].workout_id
        );
    }

    #[test]
    fn the_real_backup_imports_when_present() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../test-files/opengym-backup-2026-12-18.json");
        let Ok(bytes) = std::fs::read(&path) else {
            return;
        };
        let (_dir, lib) = lib();
        let got = lib.import_opengym_plan(&bytes, None).unwrap();
        assert_eq!(got.workouts, 3);
        assert_eq!(
            got.schedule,
            ImportSchedule::Rotation,
            "openGym runs the rotation"
        );
        let weekly = lib
            .import_opengym_plan(&bytes, Some(ImportSchedule::Weekly))
            .unwrap();
        let phase = &weekly.template.spec.phases[0];
        let days: Vec<u8> = phase.slots.iter().map(|s| s.day).collect();
        assert_eq!(days, [0, 2, 4], "Mon, Wed, Fri");
        let a = lib.workout(&phase.slots[0].workout_id).unwrap();
        assert_eq!(a.workout.name, "Full Body A");
        let lifts = harrier_workout::lifts::lifts(&a.workout);
        assert_eq!(lifts.len(), 6);
        assert_eq!(lifts[0].name, "Barbell Full Squat");
        // 135 lb, the last weight openGym has for it.
        assert!((lifts[0].sets[0].weight_kg.unwrap() - 61.235).abs() < 0.01);
        assert_eq!(lifts[0].rest_s, Some(150));
    }
}
