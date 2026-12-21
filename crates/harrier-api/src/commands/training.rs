//! Training plans: the workout library, its text format and previews.

use chrono::{NaiveDate, NaiveTime};
use harrier_core::Sport;
use harrier_service::checks::{PlanCheck, Reschedule};
use harrier_service::export::{LiftingApp, LiftingExport};
use harrier_service::ics::{CalendarFeed, CalendarFeedStatus};
use harrier_service::plan_import::{ImportSchedule, PlanImport};
use harrier_service::planned::{EditScope, PlannedView};
use harrier_service::plans::{ParsedPhases, PlanView};
use harrier_service::workouts::{self, ParsedSteps, WorkoutPreview};
use harrier_workout::plan::TrainingPlan;
use harrier_workout::{
    LibraryWorkout, PlanPhase, PlanSpec, PlanTemplate, PlannedWorkout, Workout, WorkoutItem,
};

use crate::{AppResult, Host};

commands! {
    /// Built-in workouts, then custom ones.
    fn workouts_list(state: &Host) -> AppResult<Vec<LibraryWorkout>> {
        Ok(state.lib.workouts()?)
    }

    fn workouts_get(state: &Host, id: String) -> AppResult<LibraryWorkout> {
        Ok(state.lib.workout(&id)?)
    }

    /// Saves a custom workout (a new one when its id is empty).
    fn workouts_save(
        state: &Host,
        workout: LibraryWorkout,
    ) -> AppResult<LibraryWorkout> {
        Ok(state.lib.save_workout(&workout)?)
    }

    fn workouts_duplicate(state: &Host, id: String) -> AppResult<LibraryWorkout> {
        Ok(state.lib.duplicate_workout(&id)?)
    }

    fn workouts_delete(state: &Host, id: String) -> AppResult<()> {
        Ok(state.lib.delete_workout(&id)?)
    }

    /// Workout text read into steps, or the line that could not be read.
    fn workout_text_parse(_state: &Host, text: String, sport: Sport) -> AppResult<ParsedSteps> {
        Ok(workouts::parse_text(&text, sport))
    }

    fn workout_text_print(
        _state: &Host,
        items: Vec<WorkoutItem>,
        sport: Sport,
    ) -> AppResult<String> {
        Ok(workouts::print_text(&items, sport))
    }

    /// The workout's estimate and steps with the thresholds in effect on
    /// `date`.
    fn workout_preview(
        state: &Host,
        workout: Workout,
        date: NaiveDate,
    ) -> AppResult<WorkoutPreview> {
        Ok(state.lib.preview_workout(&workout, date)?)
    }

    /// Planned workouts dated `from` to `to`.
    fn planned_list(
        state: &Host,
        from: NaiveDate,
        to: NaiveDate,
    ) -> AppResult<Vec<PlannedView>> {
        Ok(state.lib.planned(from, to)?)
    }

    /// Places a library workout on a day, following it.
    fn planned_place(
        state: &Host,
        date: NaiveDate,
        time: Option<NaiveTime>,
        workout_id: String,
    ) -> AppResult<PlannedView> {
        Ok(state.lib.place_workout(date, time, &workout_id)?)
    }

    /// Places a workout that is not in the library on a day.
    fn planned_place_own(
        state: &Host,
        date: NaiveDate,
        time: Option<NaiveTime>,
        workout: Workout,
    ) -> AppResult<PlannedView> {
        Ok(state.lib.place_own_workout(date, time, &workout)?)
    }

    /// Copies a planned workout to another day and time.
    fn planned_copy(
        state: &Host,
        id: i64,
        date: NaiveDate,
        time: Option<NaiveTime>,
    ) -> AppResult<PlannedView> {
        Ok(state.lib.copy_planned(id, date, time)?)
    }

    /// Saves a planned workout's date, time, notes, status or scales.
    fn planned_update(
        state: &Host,
        planned: PlannedWorkout,
    ) -> AppResult<PlannedView> {
        Ok(state.lib.update_planned(&planned)?)
    }

    /// Applies an edited workout to a planned workout: this day only, the
    /// library workout, or a new library workout.
    fn planned_edit(
        state: &Host,
        id: i64,
        workout: Workout,
        scope: EditScope,
    ) -> AppResult<PlannedView> {
        Ok(state.lib.edit_planned_workout(id, &workout, scope)?)
    }

    /// Follows the library workout again, dropping this day's own copy.
    fn planned_relink(state: &Host, id: i64) -> AppResult<PlannedView> {
        Ok(state.lib.relink_planned(id)?)
    }

    fn planned_delete(state: &Host, id: i64) -> AppResult<()> {
        Ok(state.lib.delete_planned(id)?)
    }

    /// Sets which activity did a planned workout, or none.
    fn planned_link_activity(
        state: &Host,
        id: i64,
        activity: Option<i64>,
    ) -> AppResult<PlannedView> {
        Ok(state.lib.link_planned_activity(id, activity)?)
    }

    /// Built-in plan templates, then custom ones.
    fn plan_templates_list(state: &Host) -> AppResult<Vec<PlanTemplate>> {
        Ok(state.lib.plan_templates()?)
    }

    /// Saves a custom plan template (a new one when its id is empty).
    fn plan_templates_save(
        state: &Host,
        template: PlanTemplate,
    ) -> AppResult<PlanTemplate> {
        Ok(state.lib.save_plan_template(&template)?)
    }

    /// Saves phases over a built-in template, which stays as it was; the
    /// saved one is listed in its place until deleted.
    fn plan_templates_replace_builtin(
        state: &Host,
        id: String,
        spec: PlanSpec,
    ) -> AppResult<PlanTemplate> {
        Ok(state.lib.replace_builtin_template(&id, &spec)?)
    }

    /// Built-in templates deleted from the list.
    fn plan_templates_hidden(state: &Host) -> AppResult<Vec<String>> {
        Ok(state.lib.hidden_plan_templates()?)
    }

    /// Lists every deleted built-in template again.
    fn plan_templates_restore_builtins(state: &Host) -> AppResult<()> {
        Ok(state.lib.restore_builtin_templates()?)
    }

    /// Reads an openGym backup or plan file into library workouts and an
    /// unsaved plan template, laid out by `schedule` or as openGym runs it.
    fn plan_templates_import_opengym(
        state: &Host,
        path: String,
        schedule: Option<ImportSchedule>,
    ) -> AppResult<PlanImport> {
        Ok(state
            .lib
            .import_opengym_plan_file(std::path::Path::new(&path), schedule)?)
    }

    /// Deletes a custom template, or leaves a built-in one out of the list.
    fn plan_templates_delete(state: &Host, id: String) -> AppResult<()> {
        Ok(state.lib.delete_plan_template(&id)?)
    }

    fn plans_list(state: &Host) -> AppResult<Vec<PlanView>> {
        Ok(state.lib.plans()?)
    }

    /// Saves a plan and lays its workouts out from today on.
    fn plans_save(state: &Host, plan: TrainingPlan) -> AppResult<PlanView> {
        Ok(state.lib.save_plan(&plan)?)
    }

    /// Makes a plan from a template, starting on `start` or ending on an
    /// event.
    fn plans_apply(
        state: &Host,
        template_id: String,
        name: Option<String>,
        start: Option<NaiveDate>,
        event_id: Option<i64>,
    ) -> AppResult<PlanView> {
        Ok(state
            .lib
            .apply_plan_template(&template_id, name, start, event_id)?)
    }

    /// The workouts a plan or template lays out from `start`, without saving.
    fn plans_preview(
        state: &Host,
        spec: PlanSpec,
        start: NaiveDate,
    ) -> AppResult<Vec<PlannedView>> {
        Ok(state.lib.preview_plan(&spec, start)?)
    }

    /// Removes a plan and its workouts still to do.
    fn plans_delete(state: &Host, id: i64) -> AppResult<()> {
        Ok(state.lib.delete_plan(id)?)
    }

    /// Saves a plan's phases as a new template, or over its own custom one.
    fn plans_save_as_template(
        state: &Host,
        id: i64,
        name: Option<String>,
        overwrite: bool,
    ) -> AppResult<PlanTemplate> {
        Ok(state.lib.save_plan_as_template(id, name, overwrite)?)
    }

    /// Plan text read into phases, or the line that could not be read.
    fn plan_text_parse(state: &Host, text: String) -> AppResult<ParsedPhases> {
        Ok(state.lib.parse_plan_text(&text)?)
    }

    fn plan_text_print(state: &Host, phases: Vec<PlanPhase>) -> AppResult<String> {
        Ok(state.lib.print_plan_text(&phases)?)
    }

    /// Findings about the plan from today to `to`.
    fn plan_checks(state: &Host, to: NaiveDate) -> AppResult<Vec<PlanCheck>> {
        Ok(state.lib.plan_checks(to)?)
    }

    /// Planned workouts before today, from `from`, that nothing did.
    fn planned_missed(state: &Host, from: NaiveDate) -> AppResult<Vec<PlannedView>> {
        Ok(state.lib.missed_planned(from)?)
    }

    /// Skips, moves or shifts a planned workout; returns what moved.
    fn planned_reschedule(
        state: &Host,
        id: i64,
        how: Reschedule,
    ) -> AppResult<Vec<PlannedView>> {
        Ok(state.lib.reschedule_planned(id, how)?)
    }

    /// Puts the adaptive planner's suggestions from `from` to `to` on the
    /// calendar as planned workouts.
    fn plan_accept(
        state: &Host,
        from: NaiveDate,
        to: NaiveDate,
    ) -> AppResult<Vec<PlannedView>> {
        Ok(state.lib.accept_suggestions(from, to)?)
    }

    /// What the adaptive plan has on `date` as workouts: the planned ones a
    /// fixed day stands for, or its suggestions, unsaved.
    fn plan_day_workouts(
        state: &Host,
        date: NaiveDate,
    ) -> AppResult<Vec<PlannedView>> {
        Ok(state.lib.plan_day_workouts(date)?)
    }

    /// Tapers the planned workouts before an event by its priority, or takes
    /// the taper off; returns those changed.
    fn events_taper(
        state: &Host,
        event_id: i64,
        apply: bool,
    ) -> AppResult<Vec<PlannedView>> {
        Ok(state.lib.set_taper(event_id, apply)?)
    }

    /// A workout and every variant in its family, base first.
    fn workouts_variants(state: &Host, id: String) -> AppResult<Vec<LibraryWorkout>> {
        Ok(state.lib.workout_variants(&id)?)
    }

    /// Saves a custom variant of a workout.
    fn workouts_make_variant(
        state: &Host,
        id: String,
        label: String,
    ) -> AppResult<LibraryWorkout> {
        Ok(state.lib.make_variant(&id, &label)?)
    }

    /// Makes a planned workout follow another variant of its workout.
    fn planned_switch_variant(
        state: &Host,
        id: i64,
        workout_id: String,
    ) -> AppResult<PlannedView> {
        Ok(state.lib.switch_planned_variant(id, &workout_id)?)
    }

    /// Writes a workout as a FIT file, targets resolved on `date`.
    fn workout_export_fit(
        state: &Host,
        workout: Workout,
        date: NaiveDate,
        path: String,
    ) -> AppResult<()> {
        Ok(state
            .lib
            .export_workout_fit(&workout, date, std::path::Path::new(&path))?)
    }

    /// Writes the planned workouts still to do from `from` to `to` as FIT
    /// files in a folder; returns their paths.
    fn planned_export_fit(
        state: &Host,
        from: NaiveDate,
        to: NaiveDate,
        folder: String,
    ) -> AppResult<Vec<String>> {
        Ok(state
            .lib
            .export_planned_fit(from, to, std::path::Path::new(&folder))?
            .into_iter()
            .map(|p| p.display().to_string())
            .collect())
    }

    /// Writes plan `id`'s strength sessions from the week of `from` on as a
    /// file `app` imports: an openGym plan file or a Liftosaur program.
    fn plan_export_lifting(
        state: &Host,
        id: i64,
        app: LiftingApp,
        from: NaiveDate,
        path: String,
    ) -> AppResult<LiftingExport> {
        Ok(state
            .lib
            .export_plan_lifting(id, app, from, std::path::Path::new(&path))?)
    }

    /// The calendar feed options, its file and its URL while served.
    fn calendar_feed_get(state: &Host) -> AppResult<CalendarFeedStatus> {
        let feed = state.lib.calendar_feed()?;
        Ok(state.feed_status(feed, None))
    }

    /// Saves the calendar feed options, writes the feed and serves it if asked.
    fn calendar_feed_set(
        state: &Host,
        feed: CalendarFeed,
    ) -> AppResult<CalendarFeedStatus> {
        let feed = state.lib.set_calendar_feed(&feed)?;
        let error = state.serve_feed(&feed).err().map(|e| e.to_string());
        Ok(state.feed_status(feed, error))
    }
}
