//! Races and variants: tapering the planned workouts before an event by
//! its priority, and switching a planned workout between variants of a
//! library workout (indoor, outdoor, treadmill).

use chrono::Duration;
use harrier_store::planned as planned_repo;
use harrier_workout::PlannedStatus;
use harrier_workout::library::{LibraryWorkout, variant};
use harrier_workout::taper::{taper_days, taper_factor};

use crate::planned::PlannedView;
use crate::{Library, Result, ServiceError};

impl Library {
    /// Sets the taper of event `event_id` on the planned workouts still to
    /// do in the days before it (`apply`), or takes it off. Returns the
    /// planned workouts changed.
    pub fn set_taper(&self, event_id: i64, apply: bool) -> Result<Vec<PlannedView>> {
        let event = self
            .events(None, None)?
            .into_iter()
            .find(|e| e.id == Some(event_id))
            .ok_or_else(|| ServiceError::Invalid(format!("no event {event_id}")))?;
        let priority = event.priority.ok_or_else(|| {
            ServiceError::Invalid("give the event a priority (A, B or C) to taper for it".into())
        })?;
        let from = event.date - Duration::days(taper_days(priority));
        let to = event.date - Duration::days(1);
        let conn = self.conn();
        let mut changed = Vec::new();
        for mut p in planned_repo::list(&conn, self.athlete(), Some(from), Some(to))? {
            if p.activity_id.is_some() || p.status == PlannedStatus::Skipped {
                continue;
            }
            p.taper_scale = if apply {
                taper_factor(priority, (event.date - p.date).num_days())
            } else {
                1.0
            };
            changed.push(planned_repo::upsert(&conn, self.athlete(), &p)?.id);
        }
        drop(conn);
        self.plan_changed();
        Ok(self
            .planned(from, to)?
            .into_iter()
            .filter(|v| changed.contains(&v.planned.id))
            .collect())
    }

    /// Workout `id` and every variant in its family, base first.
    pub fn workout_variants(&self, id: &str) -> Result<Vec<LibraryWorkout>> {
        let w = self.workout(id)?;
        let family = w.family().to_string();
        let mut all: Vec<LibraryWorkout> = self
            .workouts()?
            .into_iter()
            .filter(|x| x.family() == family)
            .collect();
        if !all.iter().any(|x| x.id == w.id) {
            all.push(w);
        }
        all.sort_by_key(|x| x.variant_of.is_some());
        Ok(all)
    }

    /// Saves a custom variant of workout `id` labelled `label`.
    pub fn make_variant(&self, id: &str, label: &str) -> Result<LibraryWorkout> {
        if label.trim().is_empty() {
            return Err(ServiceError::Invalid("a variant needs a label".into()));
        }
        let w = self.workout(id)?;
        self.save_workout(&variant(&w, label.trim()))
    }

    /// Makes planned workout `id` follow `workout_id`, a variant in the
    /// family of the workout it follows now; its scales stay.
    pub fn switch_planned_variant(&self, id: i64, workout_id: &str) -> Result<PlannedView> {
        let mut p = planned_repo::get(&self.conn(), self.athlete(), id)?
            .ok_or_else(|| ServiceError::Invalid(format!("no planned workout {id}")))?;
        let current = p
            .workout_id
            .clone()
            .ok_or_else(|| ServiceError::Invalid("this day has no library workout".into()))?;
        let target = self
            .workout_variants(&current)?
            .into_iter()
            .find(|w| w.id == workout_id)
            .ok_or_else(|| {
                ServiceError::Invalid(format!("{workout_id} is not a variant of {current}"))
            })?;
        p.workout_id = Some(target.id);
        p.workout_version = Some(target.version);
        p.own = None;
        self.save_planned(&p)
    }
}

#[cfg(test)]
mod tests {
    use chrono::{Local, NaiveDate};
    use harrier_core::Sport;
    use harrier_core::calendar::{Event, EventKind, Priority};

    use super::*;

    fn race(lib: &Library, date: NaiveDate, priority: Option<Priority>) -> i64 {
        lib.upsert_event(&Event {
            id: None,
            date,
            name: "Race".into(),
            kind: EventKind::Race,
            priority,
            sport: Some(Sport::Run),
            activity_id: None,
            group_id: None,
            notes: String::new(),
        })
        .unwrap()
        .id
        .unwrap()
    }

    #[test]
    fn tapers_shorten_the_days_before_and_come_off() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let day = Local::now().date_naive() + Duration::days(20);
        for back in [1, 3, 5] {
            lib.place_workout(day - Duration::days(back), None, "builtin:run-easy-45")
                .unwrap();
        }
        let b = race(&lib, day, Some(Priority::B));
        let changed = lib.set_taper(b, true).unwrap();
        assert_eq!(changed.len(), 2, "a B taper reaches three days");
        let dur = |d: i64| {
            lib.planned(day - Duration::days(d), day - Duration::days(d))
                .unwrap()[0]
                .estimate
                .duration_s
        };
        assert!((dur(1) - 45.0 * 30.0).abs() < 10.0);
        assert_eq!(dur(5), 45.0 * 60.0);
        lib.set_taper(b, true).unwrap();
        assert!(
            (dur(1) - 45.0 * 30.0).abs() < 10.0,
            "applying twice sets, not compounds"
        );
        lib.set_taper(b, false).unwrap();
        assert_eq!(dur(1), 45.0 * 60.0);
        assert!(lib.set_taper(race(&lib, day, None), true).is_err());
    }

    #[test]
    fn planned_workouts_switch_between_variants() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let fam = lib.workout_variants("builtin:run-easy-45").unwrap();
        assert_eq!(fam[0].id, "builtin:run-easy-45");
        assert!(fam.iter().any(|w| w.id == "builtin:run-easy-45-treadmill"));
        let mine = lib
            .make_variant("builtin:run-easy-45-treadmill", "Trail")
            .unwrap();
        assert_eq!(mine.variant_of.as_deref(), Some("builtin:run-easy-45"));
        assert_eq!(
            lib.workout_variants("builtin:run-easy-45").unwrap().len(),
            fam.len() + 1
        );

        let p = lib
            .place_workout(
                Local::now().date_naive() + Duration::days(3),
                None,
                "builtin:run-easy-45",
            )
            .unwrap();
        let v = lib
            .switch_planned_variant(p.planned.id.unwrap(), "builtin:run-easy-45-treadmill")
            .unwrap();
        assert_eq!(v.workout.sub_sport.as_deref(), Some("treadmill"));
        assert!(
            lib.switch_planned_variant(p.planned.id.unwrap(), "builtin:bike-vo2-5x4")
                .is_err()
        );
    }
}
