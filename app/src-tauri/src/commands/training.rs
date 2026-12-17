//! Training plans: the workout library, its text format and previews.

use chrono::NaiveDate;
use harrier_core::Sport;
use harrier_service::workouts::{self, ParsedSteps, WorkoutPreview};
use harrier_workout::{LibraryWorkout, Workout, WorkoutItem};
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
