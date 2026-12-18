//! Planned workouts on the calendar: placing, moving and editing them, and
//! how an edit reaches the library.
//!
//! A planned workout follows its library workout until edited. Editing it
//! for this day gives it its own copy; saving to the workout changes the
//! library workout, which every linked planned workout from today on
//! follows; earlier ones keep what they were.

use std::collections::HashMap;

use chrono::{Local, NaiveDate, NaiveTime};
use harrier_core::Profile;
use harrier_store::planned as repo;
use harrier_workout::library::LibraryWorkout;
use harrier_workout::{Context, Estimate, PlannedSource, PlannedStatus, PlannedWorkout, Workout};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::compliance::Compliance;
use crate::{Library, Result, ServiceError};

/// Where an edit to a planned workout goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum EditScope {
    /// This day keeps its own copy.
    ThisDay,
    /// The library workout changes, and linked planned workouts from today
    /// on follow it.
    Workout,
    /// A new library workout, which this day then follows.
    NewWorkout,
}

/// The library workout a planned workout came from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct LibraryRef {
    pub id: String,
    pub name: String,
    pub version: u32,
    pub builtin: bool,
}

/// A planned workout with what it comes to on its day.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PlannedView {
    pub planned: PlannedWorkout,
    /// What to do on the day.
    pub workout: Workout,
    pub library: Option<LibraryRef>,
    /// True while it follows its library workout.
    pub linked: bool,
    /// Its own copy is older than the library workout's current version.
    pub library_newer: bool,
    pub estimate: Estimate,
    /// How the activity that did it compared, once done.
    pub compliance: Option<Compliance>,
}

/// Library workouts looked up once per request.
struct Workouts<'a> {
    lib: &'a Library,
    cache: HashMap<String, Option<LibraryWorkout>>,
}

impl<'a> Workouts<'a> {
    fn new(lib: &'a Library) -> Self {
        Self {
            lib,
            cache: HashMap::new(),
        }
    }

    /// How the activity that did `v` compared.
    fn compliance(&self, v: &PlannedView) -> Option<Compliance> {
        let id = v.planned.activity_id?;
        let a = self.lib.activity(id).ok()?;
        let metrics = self.lib.activity_metrics(id).unwrap_or_default();
        let key = if v.workout.sport == harrier_core::Sport::Strength {
            "session_rpe_load"
        } else {
            "load"
        };
        Some(Compliance::new(v, &a, metrics.get(key).copied()))
    }

    fn get(&mut self, id: &str) -> Option<&LibraryWorkout> {
        self.cache
            .entry(id.to_string())
            .or_insert_with(|| self.lib.workout(id).ok())
            .as_ref()
    }
}

fn today() -> NaiveDate {
    Local::now().date_naive()
}

impl Library {
    /// Planned workouts dated `from` to `to`, by date and time.
    pub fn planned(&self, from: NaiveDate, to: NaiveDate) -> Result<Vec<PlannedView>> {
        let rows = repo::list(&self.conn(), self.athlete(), Some(from), Some(to))?;
        self.planned_views(rows)
    }

    /// What planned workouts, saved or not, come to on their days. Ones
    /// following a workout that is not in the library are left out.
    pub(crate) fn planned_views(&self, rows: Vec<PlannedWorkout>) -> Result<Vec<PlannedView>> {
        let profile = self.profile()?;
        let mut workouts = Workouts::new(self);
        Ok(rows
            .into_iter()
            .filter_map(|p| view(p, &profile, &mut workouts))
            .collect())
    }

    fn planned_one(&self, id: i64) -> Result<PlannedWorkout> {
        repo::get(&self.conn(), self.athlete(), id)?
            .ok_or_else(|| ServiceError::Invalid(format!("no planned workout {id}")))
    }

    pub(crate) fn save_planned(&self, p: &PlannedWorkout) -> Result<PlannedView> {
        let saved = repo::upsert(&self.conn(), self.athlete(), p)?;
        self.plan_changed();
        let profile = self.profile()?;
        view(saved, &profile, &mut Workouts::new(self))
            .ok_or_else(|| ServiceError::Invalid("the planned workout has no workout".into()))
    }

    /// Places library workout `workout_id` on `date`, following it.
    pub fn place_workout(
        &self,
        date: NaiveDate,
        time: Option<NaiveTime>,
        workout_id: &str,
    ) -> Result<PlannedView> {
        let w = self.workout(workout_id)?;
        let mut p = PlannedWorkout::linked(date, &w.id, w.version);
        p.time = time;
        self.save_planned_and_match(&p)
    }

    /// Saves `p` and, on a day already begun, matches it to that day's
    /// activities.
    fn save_planned_and_match(&self, p: &PlannedWorkout) -> Result<PlannedView> {
        let saved = self.save_planned(p)?;
        if saved.planned.date > today() || saved.planned.activity_id.is_some() {
            return Ok(saved);
        }
        self.match_planned_on(saved.planned.date)?;
        let id = saved.planned.id;
        Ok(self
            .planned(saved.planned.date, saved.planned.date)?
            .into_iter()
            .find(|v| v.planned.id == id)
            .unwrap_or(saved))
    }

    /// Places a workout that is not in the library on `date`.
    pub fn place_own_workout(
        &self,
        date: NaiveDate,
        time: Option<NaiveTime>,
        workout: &Workout,
    ) -> Result<PlannedView> {
        let mut p = PlannedWorkout::own(date, workout.clone());
        p.time = time;
        self.save_planned_and_match(&p)
    }

    /// Copies planned workout `id` to `date` and `time`: the same link or
    /// own copy, scales and notes, still to do.
    pub fn copy_planned(
        &self,
        id: i64,
        date: NaiveDate,
        time: Option<NaiveTime>,
    ) -> Result<PlannedView> {
        let p = self.planned_one(id)?;
        self.save_planned(&PlannedWorkout {
            id: None,
            date,
            time,
            status: PlannedStatus::Planned,
            activity_id: None,
            source: PlannedSource::Manual,
            plan_id: None,
            ..p
        })
    }

    /// Saves a planned workout's date, time, notes, status or scales.
    pub fn update_planned(&self, p: &PlannedWorkout) -> Result<PlannedView> {
        if p.id.is_none() {
            return Err(ServiceError::Invalid(
                "the planned workout is not saved".into(),
            ));
        }
        self.save_planned(p)
    }

    /// Applies an edited workout to planned workout `id` in `scope`.
    pub fn edit_planned_workout(
        &self,
        id: i64,
        workout: &Workout,
        scope: EditScope,
    ) -> Result<PlannedView> {
        let mut p = self.planned_one(id)?;
        match scope {
            EditScope::ThisDay => p.own = Some(workout.clone()),
            EditScope::Workout => {
                let link = p.workout_id.clone().ok_or_else(|| {
                    ServiceError::Invalid("this day is not from a library workout".into())
                })?;
                let mut lw = self.workout(&link)?;
                if lw.builtin {
                    return Err(ServiceError::Invalid(
                        "built-in workouts are read-only; save it as a new workout".into(),
                    ));
                }
                lw.workout = workout.clone();
                let saved = self.save_workout(&lw)?;
                p = self.planned_one(id)?;
                follow(&mut p, &saved);
            }
            EditScope::NewWorkout => {
                let saved = self.save_workout(&LibraryWorkout {
                    id: String::new(),
                    version: 0,
                    builtin: false,
                    derived_from: p.workout_id.clone(),
                    tags: Vec::new(),
                    variant_of: None,
                    variant: None,
                    workout: workout.clone(),
                })?;
                follow(&mut p, &saved);
            }
        }
        self.save_planned(&p)
    }

    /// Drops planned workout `id`'s own copy so it follows its library
    /// workout again, at its current version.
    pub fn relink_planned(&self, id: i64) -> Result<PlannedView> {
        let mut p = self.planned_one(id)?;
        let link = p
            .workout_id
            .clone()
            .ok_or_else(|| ServiceError::Invalid("this day has no library workout".into()))?;
        let w = self.workout(&link)?;
        p.own = None;
        p.workout_version = Some(w.version);
        self.save_planned(&p)
    }

    pub fn delete_planned(&self, id: i64) -> Result<()> {
        repo::delete(&self.conn(), self.athlete(), id)?;
        self.plan_changed();
        Ok(())
    }

    /// Before library workout `old` changes: linked planned workouts that
    /// are done or dated before today keep `old` as their own copy.
    pub(crate) fn freeze_planned_history(&self, old: &LibraryWorkout) -> Result<()> {
        let conn = self.conn();
        let today = today();
        for mut p in repo::linked_to(&conn, self.athlete(), &old.id)? {
            if p.date < today || p.activity_id.is_some() {
                p.own = p.effective(Some(&old.workout));
                repo::upsert(&conn, self.athlete(), &p)?;
            }
        }
        Ok(())
    }
}

/// Makes `p` follow library workout `w` unscaled: the edit is what this day
/// should be.
fn follow(p: &mut PlannedWorkout, w: &LibraryWorkout) {
    p.own = None;
    p.workout_id = Some(w.id.clone());
    p.workout_version = Some(w.version);
    p.volume_scale = 1.0;
    p.intensity_scale = 1.0;
}

fn view(p: PlannedWorkout, profile: &Profile, workouts: &mut Workouts) -> Option<PlannedView> {
    let lib = p
        .workout_id
        .as_deref()
        .and_then(|id| workouts.get(id))
        .cloned();
    let workout = p.effective(lib.as_ref().map(|l| &l.workout))?;
    let estimate = Context::new(profile, workout.sport, p.date).estimate(&workout);
    let mut v = PlannedView {
        linked: p.is_linked(),
        library_newer: !p.is_linked()
            && lib
                .as_ref()
                .is_some_and(|l| p.workout_version.is_some_and(|v| v < l.version)),
        library: lib.map(|l| LibraryRef {
            id: l.id,
            name: l.workout.name,
            version: l.version,
            builtin: l.builtin,
        }),
        workout,
        estimate,
        planned: p,
        compliance: None,
    };
    v.compliance = workouts.compliance(&v);
    Some(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Duration;
    use harrier_core::Sport;
    use harrier_workout::parse_steps;

    fn steps(text: &str) -> Vec<harrier_workout::WorkoutItem> {
        parse_steps(text, Sport::Run).unwrap()
    }

    #[test]
    fn edits_stay_on_the_day_or_reach_the_library() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let custom = lib.duplicate_workout("builtin:run-tempo-20").unwrap();
        let t = today();
        let past = lib
            .place_workout(t - Duration::days(3), None, &custom.id)
            .unwrap();
        let next = lib
            .place_workout(t + Duration::days(2), None, &custom.id)
            .unwrap();
        let later = lib
            .place_workout(t + Duration::days(9), None, &custom.id)
            .unwrap();
        assert!(next.linked);

        // This day only: it gets its own copy; the others still follow.
        let mut one_day = next.workout.clone();
        one_day.items = steps("- 30m Z2");
        let edited = lib
            .edit_planned_workout(next.planned.id.unwrap(), &one_day, EditScope::ThisDay)
            .unwrap();
        assert!(!edited.linked);
        assert_eq!(edited.workout.items, one_day.items);

        // To the workout: later linked days follow; the past keeps its copy.
        let mut all_days = later.workout.clone();
        all_days.items = steps("- 25m 90%");
        let saved = lib
            .edit_planned_workout(later.planned.id.unwrap(), &all_days, EditScope::Workout)
            .unwrap();
        assert!(saved.linked);
        assert_eq!(saved.planned.workout_version, Some(2));
        let range = lib
            .planned(t - Duration::days(10), t + Duration::days(10))
            .unwrap();
        let by_id = |id: Option<i64>| range.iter().find(|v| v.planned.id == id).unwrap();
        assert_eq!(by_id(past.planned.id).workout.items, past.workout.items);
        assert!(!by_id(past.planned.id).linked, "history was frozen");
        assert_eq!(by_id(later.planned.id).workout.items, all_days.items);
        assert_eq!(by_id(next.planned.id).workout.items, one_day.items);
        assert!(by_id(next.planned.id).library_newer);

        // Back to the library workout.
        let back = lib.relink_planned(next.planned.id.unwrap()).unwrap();
        assert!(back.linked && back.workout.items == all_days.items);

        // A copy keeps the link and is still to do.
        let copy = lib
            .copy_planned(past.planned.id.unwrap(), t + Duration::days(4), None)
            .unwrap();
        assert_ne!(copy.planned.id, past.planned.id);
        assert_eq!(copy.workout.items, past.workout.items);
        assert_eq!(copy.planned.date, t + Duration::days(4));
    }

    #[test]
    fn built_ins_change_only_through_a_new_workout() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let p = lib
            .place_workout(today(), None, "builtin:bike-vo2-5x4")
            .unwrap();
        let id = p.planned.id.unwrap();
        assert!(
            lib.edit_planned_workout(id, &p.workout, EditScope::Workout)
                .is_err()
        );
        let mut w = p.workout.clone();
        w.name = "My VO2".into();
        let v = lib
            .edit_planned_workout(id, &w, EditScope::NewWorkout)
            .unwrap();
        let link = v.library.unwrap();
        assert!(!link.builtin && link.name == "My VO2");
        assert_eq!(
            lib.workout(&link.id).unwrap().derived_from.as_deref(),
            Some("builtin:bike-vo2-5x4")
        );
    }
}
