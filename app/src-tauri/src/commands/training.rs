//! Training plans: the workout library, its text format and previews.

use chrono::{NaiveDate, NaiveTime};
use harrier_core::Sport;
use harrier_service::planned::{EditScope, PlannedView};
use harrier_service::workouts::{self, ParsedSteps, WorkoutPreview};
use harrier_workout::{LibraryWorkout, PlannedWorkout, Workout, WorkoutItem};
use tauri::State;

use crate::error::AppResult;
use crate::state::AppState;

/// Built-in workouts, then custom ones.
#[tauri::command(async)]
#[specta::specta]
pub fn workouts_list(state: State<'_, AppState>) -> AppResult<Vec<LibraryWorkout>> {
    Ok(state.lib.workouts()?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn workouts_get(state: State<'_, AppState>, id: String) -> AppResult<LibraryWorkout> {
    Ok(state.lib.workout(&id)?)
}

/// Saves a custom workout (a new one when its id is empty).
#[tauri::command(async)]
#[specta::specta]
pub fn workouts_save(
    state: State<'_, AppState>,
    workout: LibraryWorkout,
) -> AppResult<LibraryWorkout> {
    Ok(state.lib.save_workout(&workout)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn workouts_duplicate(state: State<'_, AppState>, id: String) -> AppResult<LibraryWorkout> {
    Ok(state.lib.duplicate_workout(&id)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn workouts_delete(state: State<'_, AppState>, id: String) -> AppResult<()> {
    Ok(state.lib.delete_workout(&id)?)
}

/// Workout text read into steps, or the line that could not be read.
#[tauri::command]
#[specta::specta]
pub fn workout_text_parse(text: String, sport: Sport) -> ParsedSteps {
    workouts::parse_text(&text, sport)
}

#[tauri::command]
#[specta::specta]
pub fn workout_text_print(items: Vec<WorkoutItem>, sport: Sport) -> String {
    workouts::print_text(&items, sport)
}

/// The workout's estimate and steps with the thresholds in effect on
/// `date`.
#[tauri::command(async)]
#[specta::specta]
pub fn workout_preview(
    state: State<'_, AppState>,
    workout: Workout,
    date: NaiveDate,
) -> AppResult<WorkoutPreview> {
    Ok(state.lib.preview_workout(&workout, date)?)
}

/// Planned workouts dated `from` to `to`.
#[tauri::command(async)]
#[specta::specta]
pub fn planned_list(
    state: State<'_, AppState>,
    from: NaiveDate,
    to: NaiveDate,
) -> AppResult<Vec<PlannedView>> {
    Ok(state.lib.planned(from, to)?)
}

/// Places a library workout on a day, following it.
#[tauri::command(async)]
#[specta::specta]
pub fn planned_place(
    state: State<'_, AppState>,
    date: NaiveDate,
    time: Option<NaiveTime>,
    workout_id: String,
) -> AppResult<PlannedView> {
    Ok(state.lib.place_workout(date, time, &workout_id)?)
}

/// Places a workout that is not in the library on a day.
#[tauri::command(async)]
#[specta::specta]
pub fn planned_place_own(
    state: State<'_, AppState>,
    date: NaiveDate,
    time: Option<NaiveTime>,
    workout: Workout,
) -> AppResult<PlannedView> {
    Ok(state.lib.place_own_workout(date, time, &workout)?)
}

/// Copies a planned workout to another day and time.
#[tauri::command(async)]
#[specta::specta]
pub fn planned_copy(
    state: State<'_, AppState>,
    id: i64,
    date: NaiveDate,
    time: Option<NaiveTime>,
) -> AppResult<PlannedView> {
    Ok(state.lib.copy_planned(id, date, time)?)
}

/// Saves a planned workout's date, time, notes, status or scales.
#[tauri::command(async)]
#[specta::specta]
pub fn planned_update(
    state: State<'_, AppState>,
    planned: PlannedWorkout,
) -> AppResult<PlannedView> {
    Ok(state.lib.update_planned(&planned)?)
}

/// Applies an edited workout to a planned workout: this day only, the
/// library workout, or a new library workout.
#[tauri::command(async)]
#[specta::specta]
pub fn planned_edit(
    state: State<'_, AppState>,
    id: i64,
    workout: Workout,
    scope: EditScope,
) -> AppResult<PlannedView> {
    Ok(state.lib.edit_planned_workout(id, &workout, scope)?)
}

/// Follows the library workout again, dropping this day's own copy.
#[tauri::command(async)]
#[specta::specta]
pub fn planned_relink(state: State<'_, AppState>, id: i64) -> AppResult<PlannedView> {
    Ok(state.lib.relink_planned(id)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn planned_delete(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    Ok(state.lib.delete_planned(id)?)
}

/// Sets which activity did a planned workout, or none.
#[tauri::command(async)]
#[specta::specta]
pub fn planned_link_activity(
    state: State<'_, AppState>,
    id: i64,
    activity: Option<i64>,
) -> AppResult<PlannedView> {
    Ok(state.lib.link_planned_activity(id, activity)?)
}
