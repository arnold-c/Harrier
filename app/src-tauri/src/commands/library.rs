//! Moving, restoring and resetting the library, each followed by a
//! restart.

use std::path::PathBuf;

use tauri::{AppHandle, State};

use crate::error::AppResult;
use crate::state::{AppState, library_dir, set_library_dir};

/// Moves to another library folder (an existing one, or an empty folder for
/// a new library) and restarts.
#[tauri::command(async)]
#[specta::specta]
pub fn set_library_location(app: AppHandle, folder: PathBuf) -> AppResult<()> {
    set_library_dir(&app, &folder)?;
    app.restart();
}

/// Restores a backup into the current library folder and restarts.
#[tauri::command(async)]
#[specta::specta]
pub fn restore_library(app: AppHandle, folder: PathBuf) -> AppResult<()> {
    let root = library_dir(&app);
    // The open connection keeps WAL files; restoring over them is safe
    // because the app restarts straight after.
    harrier_service::backup::restore_library(&folder, &root)?;
    app.restart();
}

/// Deletes everything in the library, settings included, and restarts with
/// an empty one in the same folder.
#[tauri::command(async)]
#[specta::specta]
pub fn reset_library(app: AppHandle, state: State<'_, AppState>) -> AppResult<()> {
    // As with a restore, the open connection is left behind by the restart.
    harrier_service::backup::reset_library(state.host.lib.root())?;
    app.restart();
}
