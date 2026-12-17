//! The workout library: built-in and custom workouts, their text format,
//! and previews resolved against the athlete's thresholds.

use chrono::NaiveDate;
use harrier_core::Sport;
use harrier_store::workouts as repo;
use harrier_workout::library::{self, duplicate};
use harrier_workout::{
    Context, Estimate, LibraryWorkout, ParseError, PreviewStep, Workout, WorkoutItem, parse_steps,
    print_steps,
};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{Library, Result, ServiceError};

/// Workout text read into steps, or the first line that could not be.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ParsedSteps {
    pub items: Option<Vec<WorkoutItem>>,
    pub error: Option<ParseError>,
}

/// A workout resolved on a date: its estimate and its steps as done.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct WorkoutPreview {
    pub estimate: Estimate,
    pub steps: Vec<PreviewStep>,
}

/// Reads workout text for a sport.
pub fn parse_text(text: &str, sport: Sport) -> ParsedSteps {
    match parse_steps(text, sport) {
        Ok(items) => ParsedSteps {
            items: Some(items),
            error: None,
        },
        Err(e) => ParsedSteps {
            items: None,
            error: Some(e),
        },
    }
}

/// Writes steps as text for a sport.
pub fn print_text(items: &[WorkoutItem], sport: Sport) -> String {
    print_steps(items, sport)
}

fn custom_id(id: &str) -> Result<i64> {
    id.parse()
        .map_err(|_| ServiceError::Invalid(format!("no workout {id}")))
}

impl Library {
    /// The library: built-ins, then custom workouts by sport and name.
    pub fn workouts(&self) -> Result<Vec<LibraryWorkout>> {
        let mut all = library::builtin_workouts();
        all.extend(repo::list(&self.conn(), self.athlete(), false)?);
        Ok(all)
    }

    /// A workout by id, archived custom ones included.
    pub fn workout(&self, id: &str) -> Result<LibraryWorkout> {
        if LibraryWorkout::is_builtin_id(id) {
            return library::builtin_workout(id)
                .ok_or_else(|| ServiceError::Invalid(format!("no built-in workout {id}")));
        }
        repo::get(&self.conn(), self.athlete(), custom_id(id)?)?
            .ok_or_else(|| ServiceError::Invalid(format!("no workout {id}")))
    }

    /// Saves a custom workout: a new one when its id is empty, else a new
    /// version of it. Built-ins are read-only.
    pub fn save_workout(&self, w: &LibraryWorkout) -> Result<LibraryWorkout> {
        if w.workout.name.trim().is_empty() {
            return Err(ServiceError::Invalid("a workout needs a name".into()));
        }
        if w.builtin || LibraryWorkout::is_builtin_id(&w.id) {
            return Err(ServiceError::Invalid(
                "built-in workouts are read-only; duplicate it to change it".into(),
            ));
        }
        if w.id.is_empty() {
            return Ok(repo::insert(&self.conn(), self.athlete(), w)?);
        }
        let id = custom_id(&w.id)?;
        let old = repo::get(&self.conn(), self.athlete(), id)?;
        if let Some(old) = old {
            self.freeze_planned_history(&old)?;
        }
        let saved = repo::update(&self.conn(), self.athlete(), id, w)?;
        self.plan_changed();
        Ok(saved)
    }

    /// Saves a custom copy of a workout and returns it.
    pub fn duplicate_workout(&self, id: &str) -> Result<LibraryWorkout> {
        let source = self.workout(id)?;
        self.save_workout(&duplicate(&source))
    }

    /// Takes a custom workout out of the library. Planned workouts that
    /// link to it keep it.
    pub fn delete_workout(&self, id: &str) -> Result<()> {
        if LibraryWorkout::is_builtin_id(id) {
            return Err(ServiceError::Invalid(
                "built-in workouts cannot be deleted".into(),
            ));
        }
        Ok(repo::archive(&self.conn(), self.athlete(), custom_id(id)?)?)
    }

    /// A workout's estimate and steps with the thresholds in effect on
    /// `date`.
    pub fn preview_workout(&self, w: &Workout, date: NaiveDate) -> Result<WorkoutPreview> {
        let profile = self.profile()?;
        let (estimate, steps) = Context::new(&profile, w.sport, date).preview(w);
        Ok(WorkoutPreview { estimate, steps })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use harrier_core::{Threshold, ThresholdKind};

    #[test]
    fn built_ins_are_read_only_and_copies_are_editable() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let builtin = lib.workout("builtin:run-tempo-20").unwrap();
        assert!(lib.save_workout(&builtin).is_err());
        assert!(lib.delete_workout(&builtin.id).is_err());

        let copy = lib.duplicate_workout(&builtin.id).unwrap();
        assert_eq!(copy.derived_from.as_deref(), Some("builtin:run-tempo-20"));
        assert!(lib.workouts().unwrap().iter().any(|w| w.id == copy.id));

        let mut edited = copy.clone();
        edited.workout.items = parse_steps("- 30m 90%", Sport::Run).unwrap();
        let saved = lib.save_workout(&edited).unwrap();
        assert_eq!(saved.version, 2);

        lib.delete_workout(&saved.id).unwrap();
        assert!(!lib.workouts().unwrap().iter().any(|w| w.id == saved.id));
        assert_eq!(lib.workout(&saved.id).unwrap().version, 2);
    }

    #[test]
    fn previews_use_the_thresholds_in_effect() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        lib.upsert_threshold(&Threshold {
            id: None,
            sport: Some(Sport::Bike),
            sub_sport: None,
            kind: ThresholdKind::Ftp,
            value: 300.0,
            valid_from: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            source: "manual".into(),
        })
        .unwrap();
        let w = Workout {
            name: "t".into(),
            sport: Sport::Bike,
            sub_sport: None,
            description: String::new(),
            pool_length_m: None,
            items: parse_steps("- 1h 100%", Sport::Bike).unwrap(),
        };
        let p = lib
            .preview_workout(&w, NaiveDate::from_ymd_opt(2026, 2, 1).unwrap())
            .unwrap();
        assert_eq!(p.steps[0].target.unwrap().range.low, 300.0);
        assert!((p.estimate.tss - 100.0).abs() < 1e-9);
        let parsed = parse_text("- 10m nonsense", Sport::Bike);
        assert!(parsed.items.is_none() && parsed.error.unwrap().line == 1);
    }
}
