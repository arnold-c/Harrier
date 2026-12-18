//! Plan templates and plans in use. Applying a template makes a plan with
//! its own copy of the template and a link to it, and lays its workouts
//! out from today on. Editing a plan lays it out again, keeping planned
//! workouts that were done, skipped, edited for their day or are past.
//! Saving a plan as a template adds a new one unless an overwrite of its
//! own template is asked for. Built-in templates never change: saving
//! over one stores a custom template listed in its place, and deleting
//! that brings the built-in back. Deleting a built-in leaves it out of
//! the list until the deleted built-ins are restored.

use std::collections::HashSet;

use chrono::{Local, NaiveDate};
use harrier_store::planned as planned_repo;
use harrier_store::plans as repo;
use harrier_workout::plan::{PlannedSlot, TrainingPlan};
use harrier_workout::plan_text::{self, WorkoutNames};
use harrier_workout::{
    LibraryWorkout, ParseError, PlanPhase, PlanSpec, PlanTemplate, PlannedSource, PlannedStatus,
    PlannedWorkout, builtin_template, builtin_templates,
};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::planned::PlannedView;
use crate::{Library, Result, ServiceError};

/// A plan with its dates and progress.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PlanView {
    pub plan: TrainingPlan,
    pub end: NaiveDate,
    pub planned: u32,
    pub done: u32,
}

/// Plan text read into phases, or the first line that could not be.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ParsedPhases {
    pub phases: Option<Vec<PlanPhase>>,
    pub error: Option<ParseError>,
}

fn names(workouts: &[LibraryWorkout]) -> Vec<(String, String)> {
    workouts
        .iter()
        .map(|w| (w.id.clone(), w.workout.name.clone()))
        .collect()
}

fn custom_id(id: &str) -> Result<i64> {
    id.parse()
        .map_err(|_| ServiceError::Invalid(format!("no plan template {id}")))
}

fn today() -> NaiveDate {
    Local::now().date_naive()
}

impl Library {
    /// Built-in templates not deleted, each in place of the custom one
    /// saved over it, then the other custom ones.
    pub fn plan_templates(&self) -> Result<Vec<PlanTemplate>> {
        let hidden = self.hidden_plan_templates()?;
        let (mut over, custom): (Vec<_>, Vec<_>) = repo::templates(&self.conn(), self.athlete())?
            .into_iter()
            .partition(|t| t.replaces.is_some());
        let mut all: Vec<PlanTemplate> = builtin_templates()
            .into_iter()
            .filter(|b| !hidden.contains(&b.id))
            .map(
                |b| match over.iter().position(|t| t.replaces == Some(b.id.clone())) {
                    Some(i) => over.swap_remove(i),
                    None => b,
                },
            )
            .collect();
        all.extend(custom);
        Ok(all)
    }

    pub fn plan_template(&self, id: &str) -> Result<PlanTemplate> {
        if id.starts_with("builtin:") {
            return builtin_template(id)
                .ok_or_else(|| ServiceError::Invalid(format!("no built-in plan {id}")));
        }
        repo::template(&self.conn(), self.athlete(), custom_id(id)?)?
            .ok_or_else(|| ServiceError::Invalid(format!("no plan template {id}")))
    }

    /// Saves a custom template: new when its id is empty, else in place.
    /// Built-ins are read-only.
    pub fn save_plan_template(&self, t: &PlanTemplate) -> Result<PlanTemplate> {
        if t.builtin || t.id.starts_with("builtin:") {
            return Err(ServiceError::Invalid(
                "built-in plans are read-only; save it as a new template".into(),
            ));
        }
        self.check_spec(&t.spec)?;
        let id = if t.id.is_empty() {
            None
        } else {
            Some(custom_id(&t.id)?)
        };
        let id = repo::save_template(
            &self.conn(),
            self.athlete(),
            id,
            t.derived_from.as_deref(),
            None,
            &t.spec,
        )?;
        self.plan_template(&id.to_string())
    }

    /// Saves `spec` over built-in template `builtin`: the custom template
    /// already saved over it, or a new one listed in its place.
    pub fn replace_builtin_template(&self, builtin: &str, spec: &PlanSpec) -> Result<PlanTemplate> {
        if builtin_template(builtin).is_none() {
            return Err(ServiceError::Invalid(format!("no built-in plan {builtin}")));
        }
        self.check_spec(spec)?;
        let conn = self.conn();
        let existing = repo::replacement(&conn, self.athlete(), builtin)?;
        let id = repo::save_template(
            &conn,
            self.athlete(),
            existing,
            Some(builtin),
            Some(builtin),
            spec,
        )?;
        drop(conn);
        self.plan_template(&id.to_string())
    }

    /// Built-in templates deleted from the list.
    pub fn hidden_plan_templates(&self) -> Result<Vec<String>> {
        Ok(repo::hidden_templates(&self.conn(), self.athlete())?)
    }

    /// Lists every deleted built-in template again.
    pub fn restore_builtin_templates(&self) -> Result<()> {
        Ok(repo::unhide_templates(&self.conn(), self.athlete())?)
    }

    /// Deletes a custom template, or leaves a built-in one out of the list
    /// (with any custom template saved over it). Deleting a custom template
    /// saved over a built-in brings the built-in back.
    pub fn delete_plan_template(&self, id: &str) -> Result<()> {
        if id.starts_with("builtin:") {
            if builtin_template(id).is_none() {
                return Err(ServiceError::Invalid(format!("no built-in plan {id}")));
            }
            let conn = self.conn();
            if let Some(over) = repo::replacement(&conn, self.athlete(), id)? {
                repo::archive_template(&conn, self.athlete(), over)?;
            }
            return Ok(repo::hide_template(&conn, self.athlete(), id)?);
        }
        Ok(repo::archive_template(
            &self.conn(),
            self.athlete(),
            custom_id(id)?,
        )?)
    }

    fn check_spec(&self, spec: &PlanSpec) -> Result<()> {
        if spec.name.trim().is_empty() {
            return Err(ServiceError::Invalid("a plan needs a name".into()));
        }
        if spec.phases.iter().any(|p| p.weeks == 0) {
            return Err(ServiceError::Invalid(
                "every phase needs at least a week".into(),
            ));
        }
        if let Some(e) = spec.phases.iter().find_map(|p| p.rotation_error()) {
            return Err(ServiceError::Invalid(e));
        }
        for id in spec.workout_ids() {
            self.workout(id)?;
        }
        Ok(())
    }

    /// Reads plan text against the workout library.
    pub fn parse_plan_text(&self, text: &str) -> Result<ParsedPhases> {
        let names = names(&self.workouts()?);
        Ok(match plan_text::parse_phases(text, &names) {
            Ok(phases) => ParsedPhases {
                phases: Some(phases),
                error: None,
            },
            Err(e) => ParsedPhases {
                phases: None,
                error: Some(e),
            },
        })
    }

    pub fn print_plan_text(&self, phases: &[PlanPhase]) -> Result<String> {
        let mut workouts = self.workouts()?;
        // Archived workouts a plan still uses print by id.
        for p in phases {
            for s in &p.slots {
                if !workouts.iter().any(|w| w.id == s.workout_id) {
                    if let Ok(w) = self.workout(&s.workout_id) {
                        workouts.push(w);
                    }
                }
            }
        }
        let names = names(&workouts);
        Ok(plan_text::print_phases(phases, &names as &dyn WorkoutNames))
    }

    pub fn plans(&self) -> Result<Vec<PlanView>> {
        // Its own statement, so the connection is free again for plan_view.
        let plans = repo::plans(&self.conn(), self.athlete())?;
        plans.into_iter().map(|p| self.plan_view(p)).collect()
    }

    fn plan_view(&self, plan: TrainingPlan) -> Result<PlanView> {
        let rows = planned_repo::for_plan(&self.conn(), self.athlete(), plan.id.unwrap_or(0))?;
        Ok(PlanView {
            end: plan.spec.end_for_start(plan.start),
            planned: rows.len() as u32,
            done: rows.iter().filter(|p| p.activity_id.is_some()).count() as u32,
            plan,
        })
    }

    pub(crate) fn plan_one(&self, id: i64) -> Result<TrainingPlan> {
        repo::plan(&self.conn(), self.athlete(), id)?
            .ok_or_else(|| ServiceError::Invalid(format!("no plan {id}")))
    }

    /// Saves a plan (new when it has no id) and lays out its workouts from
    /// today on. With an event and no start, the plan ends on the event.
    pub fn save_plan(&self, plan: &TrainingPlan) -> Result<PlanView> {
        self.check_spec(&plan.spec)?;
        let id = repo::save_plan(&self.conn(), self.athlete(), plan)?;
        let saved = self.plan_one(id)?;
        self.lay_out(&saved)?;
        self.plan_changed();
        self.plan_view(saved)
    }

    /// Makes a plan from template `template_id`, starting on `start` or
    /// ending on event `event_id`'s date.
    pub fn apply_plan_template(
        &self,
        template_id: &str,
        name: Option<String>,
        start: Option<NaiveDate>,
        event_id: Option<i64>,
    ) -> Result<PlanView> {
        let t = self.plan_template(template_id)?;
        let start = match (start, event_id) {
            (Some(s), _) => s,
            (None, Some(e)) => {
                let event = self
                    .events(None, None)?
                    .into_iter()
                    .find(|x| x.id == Some(e))
                    .ok_or_else(|| ServiceError::Invalid(format!("no event {e}")))?;
                t.spec.start_for_end(event.date)
            }
            (None, None) => today(),
        };
        self.save_plan(&TrainingPlan {
            id: None,
            name: name
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| t.spec.name.clone()),
            template_id: Some(t.id),
            spec: t.spec,
            start,
            event_id,
        })
    }

    /// Removes a plan and its workouts still to do from today on; done,
    /// past, skipped and edited ones stay on the calendar.
    pub fn delete_plan(&self, id: i64) -> Result<()> {
        let conn = self.conn();
        let today = today();
        for p in planned_repo::for_plan(&conn, self.athlete(), id)? {
            if replaceable(&p, today) {
                planned_repo::delete(&conn, self.athlete(), p.id.expect("stored"))?;
            }
        }
        repo::delete_plan(&conn, self.athlete(), id)?;
        drop(conn);
        self.plan_changed();
        Ok(())
    }

    /// Saves plan `id`'s phases as a template: a new one derived from the
    /// plan's template, or with `overwrite`, over that template (a built-in
    /// one keeps its original, see [`Self::replace_builtin_template`]).
    pub fn save_plan_as_template(
        &self,
        id: i64,
        name: Option<String>,
        overwrite: bool,
    ) -> Result<PlanTemplate> {
        let plan = self.plan_one(id)?;
        let mut spec = plan.spec.clone();
        if let Some(n) = name.filter(|n| !n.trim().is_empty()) {
            spec.name = n;
        }
        let target = match (&plan.template_id, overwrite) {
            (Some(t), true) if t.starts_with("builtin:") => {
                return self.replace_builtin_template(t, &spec);
            }
            (Some(t), true) => t.clone(),
            (None, true) => {
                return Err(ServiceError::Invalid(
                    "this plan has no template to overwrite; save a new one".into(),
                ));
            }
            (_, false) => String::new(),
        };
        self.save_plan_template(&PlanTemplate {
            id: target,
            builtin: false,
            derived_from: plan.template_id.clone(),
            replaces: None,
            spec,
        })
    }

    /// The planned workouts plan `spec` lays out from `start`, unsaved and
    /// including past days, to see a plan or template before saving it.
    /// Slots whose workout is not in the library are left out.
    pub fn preview_plan(&self, spec: &PlanSpec, start: NaiveDate) -> Result<Vec<PlannedView>> {
        let rows = spec
            .generate(start)
            .iter()
            .map(|slot| slot_workout(slot, 0))
            .collect();
        self.planned_views(rows)
    }

    /// Lays plan `plan` out from today on: replaces its replaceable planned
    /// workouts and adds every slot from today that a kept one does not
    /// already cover.
    fn lay_out(&self, plan: &TrainingPlan) -> Result<()> {
        let id = plan.id.expect("saved");
        let today = today();
        // Read before locking: custom workouts come from the database.
        let versions: Vec<(String, u32)> = plan
            .spec
            .workout_ids()
            .into_iter()
            .map(|w| Ok((w.to_string(), self.workout(w)?.version)))
            .collect::<Result<_>>()?;
        let conn = self.conn();
        let mut kept: HashSet<(NaiveDate, String)> = HashSet::new();
        for p in planned_repo::for_plan(&conn, self.athlete(), id)? {
            if replaceable(&p, today) {
                planned_repo::delete(&conn, self.athlete(), p.id.expect("stored"))?;
            } else if let Some(w) = &p.workout_id {
                kept.insert((p.date, w.clone()));
            }
        }
        for slot in plan.spec.generate(plan.start) {
            if slot.date < today || kept.contains(&(slot.date, slot.workout_id.clone())) {
                continue;
            }
            let version = versions
                .iter()
                .find(|(w, _)| *w == slot.workout_id)
                .map_or(1, |(_, v)| *v);
            let mut p = slot_workout(&slot, version);
            p.plan_id = Some(id);
            planned_repo::upsert(&conn, self.athlete(), &p)?;
        }
        Ok(())
    }
}

/// A plan slot as the planned workout laying the plan out makes of it.
fn slot_workout(slot: &PlannedSlot, version: u32) -> PlannedWorkout {
    let mut p = PlannedWorkout::linked(slot.date, &slot.workout_id, version);
    p.time = slot.time;
    p.volume_scale = slot.volume_scale;
    p.intensity_scale = slot.intensity_scale;
    p.source = PlannedSource::Plan;
    p
}

/// A plan's planned workout that laying it out again may replace: still
/// following its library workout, not done or skipped, today or later.
fn replaceable(p: &PlannedWorkout, today: NaiveDate) -> bool {
    p.date >= today
        && p.own.is_none()
        && p.activity_id.is_none()
        && p.status == PlannedStatus::Planned
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::planned::EditScope;
    use chrono::Duration;
    use harrier_core::calendar::{Event, EventKind, Priority};
    use harrier_core::{Sport, Threshold, ThresholdKind};

    fn lib() -> (tempfile::TempDir, Library) {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        (dir, lib)
    }

    #[test]
    fn applying_a_template_ends_on_the_event_and_links_back() {
        let (_dir, lib) = lib();
        let race = today() + Duration::weeks(14);
        let event = lib
            .upsert_event(&Event {
                id: None,
                date: race,
                name: "Gran fondo".into(),
                kind: EventKind::Race,
                priority: Some(Priority::A),
                sport: Some(Sport::Bike),
                activity_id: None,
                group_id: None,
                notes: String::new(),
            })
            .unwrap();
        let v = lib
            .apply_plan_template("builtin:bike-event-12", None, None, event.id)
            .unwrap();
        assert_eq!(v.plan.template_id.as_deref(), Some("builtin:bike-event-12"));
        assert!(v.end >= race && v.end - race < Duration::days(7));
        let template = lib.plan_template("builtin:bike-event-12").unwrap();
        let slots = template.spec.generate(v.plan.start).len() as u32;
        assert_eq!(v.planned, slots, "all in the future");
        let planned = lib.planned(v.plan.start, v.end).unwrap();
        assert!(planned.iter().all(|p| p.planned.plan_id == v.plan.id));
        assert!(planned.iter().any(|p| p.planned.volume_scale > 1.0));
    }

    #[test]
    fn editing_a_plan_keeps_edited_days_and_saves_new_templates() {
        let (_dir, lib) = lib();
        let start = harrier_workout::plan::monday_of(today() + Duration::days(7));
        let v = lib
            .apply_plan_template(
                "builtin:strength-maintenance-4",
                Some("Gym".into()),
                Some(start),
                None,
            )
            .unwrap();
        assert_eq!(v.planned, 8);
        let rows = lib.planned(start, v.end).unwrap();
        // Edit one day for itself.
        let first = &rows[0];
        let mut w = first.workout.clone();
        w.name = "Heavier".into();
        lib.edit_planned_workout(first.planned.id.unwrap(), &w, EditScope::ThisDay)
            .unwrap();

        // Drop the Thursday slot and lay the plan out again.
        let mut plan = v.plan.clone();
        plan.spec.phases[0].slots.retain(|s| s.day == 0);
        let again = lib.save_plan(&plan).unwrap();
        assert_eq!(again.planned, 4, "Mondays only, the edited one kept once");
        let rows = lib.planned(start, again.end).unwrap();
        assert!(rows.iter().any(|r| r.workout.name == "Heavier"));

        // Saving as a template adds one derived from the built-in.
        let t = lib
            .save_plan_as_template(again.plan.id.unwrap(), Some("Mondays".into()), false)
            .unwrap();
        assert_eq!(
            t.derived_from.as_deref(),
            Some("builtin:strength-maintenance-4")
        );
        assert_eq!(t.spec.phases[0].slots.len(), 1);

        lib.delete_plan(again.plan.id.unwrap()).unwrap();
        let rows = lib.planned(start, again.end).unwrap();
        assert_eq!(rows.len(), 1, "the edited day stays");
        assert!(lib.plans().unwrap().is_empty());
    }

    /// Runs `f` on its own thread, failing rather than hanging when it
    /// does not finish, as when it locks the connection it already holds.
    fn within_seconds<T: Send + 'static>(secs: u64, f: impl FnOnce() -> T + Send + 'static) -> T {
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(f()).unwrap());
        rx.recv_timeout(std::time::Duration::from_secs(secs))
            .expect("deadlocked on the library connection")
    }

    #[test]
    fn listing_and_laying_out_plans_release_the_connection() {
        let (dir, lib) = lib();
        let views = within_seconds(10, move || {
            let start = harrier_workout::plan::monday_of(today() + Duration::days(7));
            let v = lib
                .apply_plan_template("builtin:strength-maintenance-4", None, Some(start), None)
                .unwrap();
            // A custom workout, so laying out reads it from the database.
            let mut plan = v.plan.clone();
            let slot = &mut plan.spec.phases[0].slots[0];
            slot.workout_id = lib.duplicate_workout(&slot.workout_id).unwrap().id;
            lib.save_plan(&plan).unwrap();
            lib.plans().unwrap()
        });
        assert_eq!(views.len(), 1);
        drop(dir);
    }

    #[test]
    fn saving_over_a_built_in_lists_it_in_its_place_until_deleted() {
        let (_dir, lib) = lib();
        let id = "builtin:run-10k-10";
        let builtin = lib.plan_template(id).unwrap();
        let count = lib.plan_templates().unwrap().len();
        let position = |lib: &Library, f: &dyn Fn(&PlanTemplate) -> bool| {
            lib.plan_templates().unwrap().iter().position(f)
        };
        let at = position(&lib, &|t| t.id == id).unwrap();

        let mut spec = builtin.spec.clone();
        spec.description = "Mine".into();
        let over = lib.replace_builtin_template(id, &spec).unwrap();
        assert_eq!(over.replaces.as_deref(), Some(id));
        assert!(!over.builtin);
        assert_eq!(lib.plan_templates().unwrap().len(), count);
        assert_eq!(
            position(&lib, &|t| t.id == over.id),
            Some(at),
            "in its place"
        );
        assert_eq!(position(&lib, &|t| t.id == id), None);
        assert_eq!(
            lib.plan_template(id).unwrap(),
            builtin,
            "the built-in itself never changes"
        );

        // Saving over it again, from a plan too, changes the same one.
        spec.description = "Mine again".into();
        let again = lib.replace_builtin_template(id, &spec).unwrap();
        assert_eq!(again.id, over.id);
        let v = lib.apply_plan_template(id, None, None, None).unwrap();
        let from_plan = lib
            .save_plan_as_template(v.plan.id.unwrap(), None, true)
            .unwrap();
        assert_eq!(from_plan.id, over.id);
        assert_eq!(from_plan.spec.description, builtin.spec.description);

        // A named copy is a template of its own.
        let copy = lib
            .save_plan_as_template(v.plan.id.unwrap(), Some("Copy".into()), false)
            .unwrap();
        assert_eq!((copy.replaces, copy.spec.name.as_str()), (None, "Copy"));

        lib.delete_plan_template(&over.id).unwrap();
        assert_eq!(
            position(&lib, &|t| t.id == id),
            Some(at),
            "the built-in is back"
        );
        assert!(lib.replace_builtin_template("builtin:nope", &spec).is_err());
    }

    #[test]
    fn templates_rotate_workouts_week_by_week() {
        let (_dir, lib) = lib();
        let mut t = lib.plan_template("builtin:strength-maintenance-4").unwrap();
        // Monday's session in week 1, Thursday's in week 2, of 2.
        let phase = &mut t.spec.phases[0];
        phase.cycle = 2;
        phase.slots[0].week = Some(1);
        phase.slots[1].week = Some(2);
        let start = harrier_workout::plan::monday_of(today() + Duration::days(7));
        let v = lib.preview_plan(&t.spec, start).unwrap();
        let weekdays: Vec<i64> = v
            .iter()
            .map(|v| (v.planned.date - start).num_days())
            .collect();
        assert_eq!(
            weekdays,
            [0, 10, 14, 24],
            "Mon, Thu, Mon, Thu of alternate weeks"
        );

        let saved = lib
            .save_plan_template(&PlanTemplate {
                id: String::new(),
                builtin: false,
                derived_from: None,
                replaces: None,
                spec: t.spec.clone(),
            })
            .unwrap();
        assert_eq!(saved.spec.phases[0].cycle, 2);
        t.spec.phases[0].slots[0].week = Some(3);
        assert!(lib.preview_plan(&t.spec, start).is_ok());
        assert!(
            lib.save_plan_template(&PlanTemplate {
                id: saved.id,
                spec: t.spec,
                ..saved
            })
            .is_err(),
            "no week 3 in a 2-week rotation"
        );
    }

    #[test]
    fn plans_start_on_the_day_chosen() {
        let (_dir, lib) = lib();
        // Mondays and Thursdays, from a Wednesday.
        let start =
            harrier_workout::plan::monday_of(today() + Duration::days(7)) + Duration::days(2);
        let v = lib
            .apply_plan_template("builtin:strength-maintenance-4", None, Some(start), None)
            .unwrap();
        assert_eq!((v.plan.start, v.end), (start, start + Duration::days(27)));
        let rows = lib.planned(start - Duration::days(7), v.end).unwrap();
        assert_eq!(rows.len(), 8);
        assert_eq!(
            rows[0].planned.date,
            start + Duration::days(1),
            "the Thursday after"
        );
        assert!(
            rows.iter()
                .all(|r| r.planned.date >= start && r.planned.date <= v.end)
        );
    }

    #[test]
    fn deleted_built_ins_leave_the_list_until_restored() {
        let (_dir, lib) = lib();
        let id = "builtin:run-10k-10";
        let count = lib.plan_templates().unwrap().len();
        let listed = |lib: &Library| lib.plan_templates().unwrap().iter().any(|t| t.id == id);

        lib.delete_plan_template(id).unwrap();
        assert!(!listed(&lib));
        assert_eq!(lib.plan_templates().unwrap().len(), count - 1);
        assert_eq!(lib.hidden_plan_templates().unwrap(), vec![id.to_string()]);
        assert!(
            lib.plan_template(id).is_ok(),
            "plans made from it still find it"
        );

        lib.restore_builtin_templates().unwrap();
        assert!(listed(&lib));

        // Deleting an edited built-in deletes the edit with it.
        let spec = lib.plan_template(id).unwrap().spec;
        let over = lib.replace_builtin_template(id, &spec).unwrap();
        lib.delete_plan_template(id).unwrap();
        assert!(
            !lib.plan_templates()
                .unwrap()
                .iter()
                .any(|t| t.id == over.id || t.id == id)
        );
        lib.restore_builtin_templates().unwrap();
        assert!(listed(&lib), "restored as the original");
        assert!(lib.delete_plan_template("builtin:nope").is_err());
    }

    #[test]
    fn previewing_a_plan_saves_nothing() {
        let (_dir, lib) = lib();
        let t = lib.plan_template("builtin:strength-maintenance-4").unwrap();
        let start = harrier_workout::plan::monday_of(today() - Duration::weeks(1));
        let views = lib.preview_plan(&t.spec, start).unwrap();
        assert_eq!(views.len(), t.spec.generate(start).len());
        assert!(views.iter().all(|v| v.planned.id.is_none() && v.linked));
        assert!(
            views.iter().any(|v| v.planned.date < today()),
            "past days too"
        );
        assert!(
            views.iter().any(|v| v.planned.volume_scale != 1.0),
            "scaled by the plan"
        );
        let end = t.spec.end_for_start(start);
        assert!(lib.planned(start, end).unwrap().is_empty());
    }

    /// Forecast points of bike CP under the calendar with `spec` from `start`.
    fn forecast(
        lib: &Library,
        spec: Option<&PlanSpec>,
        start: NaiveDate,
        replacing: Option<i64>,
    ) -> Vec<crate::planner::CapacityPoint> {
        lib.capacities_with_plan("bike_cp_curve", spec, Some(start), replacing)
            .unwrap()
            .points
            .into_iter()
            .filter(|p| p.is_forecast)
            .collect()
    }

    #[test]
    fn a_draft_plan_forecasts_capacity_as_if_saved() {
        let (_dir, lib) = lib();
        lib.upsert_threshold(&Threshold {
            id: None,
            sport: Some(Sport::Bike),
            sub_sport: None,
            kind: ThresholdKind::Ftp,
            value: 250.0,
            valid_from: today() - Duration::days(30),
            source: "manual".into(),
        })
        .unwrap();
        let t = lib.plan_template("builtin:bike-event-12").unwrap();
        let start = harrier_workout::plan::monday_of(today() + Duration::days(7));

        let calendar = forecast(&lib, None, start, None);
        assert_eq!(calendar.len(), 28, "four weeks of an empty calendar");
        assert_eq!(calendar[0].date, today() + Duration::days(1));

        let draft = forecast(&lib, Some(&t.spec), start, None);
        let last = draft.last().unwrap().date;
        assert!(last > start + Duration::weeks(10) && last <= t.spec.end_for_start(start));
        assert!(
            (draft[27].mean - calendar[27].mean).abs() > 1e-6,
            "the plan's workouts move the forecast"
        );

        // Once saved, editing it forecasts in place of its own workouts.
        let v = lib
            .apply_plan_template(&t.id, None, Some(start), None)
            .unwrap();
        assert_eq!(forecast(&lib, Some(&t.spec), start, v.plan.id), draft);
        assert_eq!(forecast(&lib, None, start, None)[..28], draft[..28]);
    }

    #[test]
    fn plan_text_round_trips_through_the_library() {
        let (_dir, lib) = lib();
        let t = lib.plan_template("builtin:run-10k-10").unwrap();
        let text = lib.print_plan_text(&t.spec.phases).unwrap();
        assert!(text.contains("\"Easy run 45 min\""));
        let parsed = lib.parse_plan_text(&text).unwrap();
        assert_eq!(parsed.phases.unwrap(), t.spec.phases);
        let bad = lib
            .parse_plan_text("Phase \"x\" 1w\n  Mon \"Nope\"")
            .unwrap();
        assert_eq!(bad.error.unwrap().line, 2);
    }
}
