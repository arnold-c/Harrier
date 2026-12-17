//! A planned workout: one dated use of a workout. It follows a library
//! workout (scaled by its plan) until edited, then keeps its own copy.

use chrono::{NaiveDate, NaiveTime};
use harrier_core::ActivityId;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::model::Workout;
use crate::scale::scale;

/// Whether a planned workout is still to do.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PlannedStatus {
    #[default]
    Planned,
    /// Dropped on purpose; not missed.
    Skipped,
}

/// What put a workout on the calendar.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PlannedSource {
    #[default]
    Manual,
    Plan,
    Solver,
}

/// One workout on one day.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PlannedWorkout {
    pub id: Option<i64>,
    pub date: NaiveDate,
    #[serde(default)]
    pub time: Option<NaiveTime>,
    /// The library workout it was placed from.
    #[serde(default)]
    pub workout_id: Option<String>,
    /// That workout's version when it was placed or last followed.
    #[serde(default)]
    pub workout_version: Option<u32>,
    /// Its own copy, once edited for this day alone (or when it has no
    /// library workout). `None` follows the library workout.
    #[serde(default)]
    pub own: Option<Workout>,
    #[serde(default = "one")]
    pub volume_scale: f64,
    #[serde(default = "one")]
    pub intensity_scale: f64,
    /// A taper before an event shortens the work by this factor.
    #[serde(default = "one")]
    pub taper_scale: f64,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub status: PlannedStatus,
    /// The activity that did it.
    #[serde(default)]
    pub activity_id: Option<ActivityId>,
    #[serde(default)]
    pub source: PlannedSource,
    /// The plan that placed it.
    #[serde(default)]
    pub plan_id: Option<i64>,
}

fn one() -> f64 {
    1.0
}

impl PlannedWorkout {
    /// A planned workout following library workout `id` at `version`.
    pub fn linked(date: NaiveDate, id: &str, version: u32) -> Self {
        Self {
            id: None,
            date,
            time: None,
            workout_id: Some(id.to_string()),
            workout_version: Some(version),
            own: None,
            volume_scale: 1.0,
            intensity_scale: 1.0,
            taper_scale: 1.0,
            notes: String::new(),
            status: PlannedStatus::Planned,
            activity_id: None,
            source: PlannedSource::Manual,
            plan_id: None,
        }
    }

    /// A planned workout with its own steps and no library workout.
    pub fn own(date: NaiveDate, workout: Workout) -> Self {
        Self {
            workout_id: None,
            workout_version: None,
            own: Some(workout),
            ..Self::linked(date, "", 0)
        }
    }

    /// True while it follows its library workout.
    pub fn is_linked(&self) -> bool {
        self.own.is_none() && self.workout_id.is_some()
    }

    /// What to do on the day: its own copy, or `library` scaled by its
    /// plan; either shortened by a taper. `None` when it follows a workout
    /// that is not given.
    pub fn effective(&self, library: Option<&Workout>) -> Option<Workout> {
        match &self.own {
            Some(w) => Some(scale(w, self.taper_scale, 1.0)),
            None => library.map(|w| {
                scale(
                    w,
                    self.volume_scale * self.taper_scale,
                    self.intensity_scale,
                )
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::builtin_workout;

    #[test]
    fn follows_its_workout_until_it_has_its_own() {
        let lib = builtin_workout("builtin:run-easy-45").unwrap();
        let d = NaiveDate::from_ymd_opt(2026, 5, 1).unwrap();
        let mut p = PlannedWorkout::linked(d, &lib.id, lib.version);
        assert!(p.is_linked());
        p.volume_scale = 2.0;
        let e = p.effective(Some(&lib.workout)).unwrap();
        assert_ne!(e.items, lib.workout.items, "scaled by the plan");
        p.own = Some(lib.workout.clone());
        assert!(!p.is_linked());
        assert_eq!(p.effective(None).unwrap(), lib.workout);
        assert!(
            PlannedWorkout::linked(d, &lib.id, 1)
                .effective(None)
                .is_none()
        );
        p.taper_scale = 0.5;
        assert_ne!(
            p.effective(None).unwrap(),
            lib.workout,
            "a taper shortens its own copy too"
        );
    }
}
