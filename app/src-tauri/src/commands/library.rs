//! Imports, jobs, the auto-import options, settings and backups.

use std::path::PathBuf;

use harrier_service::DuplicatePolicy;
use harrier_service::auto_import::AutoImport;
use harrier_service::jobs::Job;
use harrier_service::matching::MatchOptions;
use serde_json::Value;
use tauri::{AppHandle, State};

use crate::error::AppResult;
use crate::state::{AppState, library_dir, set_library_dir};

/// Queues an import of files and folders; progress arrives as
/// `jobsProgress` events. Returns the job id.
#[tauri::command(async)]
#[specta::specta]
pub fn import_files(
    state: State<'_, AppState>,
    paths: Vec<PathBuf>,
    policy: DuplicatePolicy,
) -> AppResult<u32> {
    Ok(state.jobs.submit(Job::Import { paths, policy }) as u32)
}

/// Queues a full GoldenCheetah athlete-folder import (profile, measurements,
/// dated thresholds/zones, seasons, activities and unconfirmed segments).
#[tauri::command(async)]
#[specta::specta]
pub fn import_gc_athlete(
    state: State<'_, AppState>,
    folder: PathBuf,
    policy: DuplicatePolicy,
) -> AppResult<u32> {
    Ok(state.jobs.submit(Job::ImportGcAthlete { folder, policy }) as u32)
}

#[tauri::command(async)]
#[specta::specta]
pub fn recompute_metrics(state: State<'_, AppState>) -> AppResult<u32> {
    Ok(state.jobs.submit(Job::Recompute) as u32)
}

#[tauri::command(async)]
#[specta::specta]
pub fn stale_count(state: State<'_, AppState>) -> AppResult<u32> {
    Ok(state.lib.stale_count()? as u32)
}

#[tauri::command(async)]
#[specta::specta]
pub fn settings_get(state: State<'_, AppState>, key: String) -> AppResult<Option<Value>> {
    Ok(state.lib.setting(&key)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn settings_set(state: State<'_, AppState>, key: String, value: Value) -> AppResult<()> {
    Ok(state.lib.set_setting(&key, &value)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn auto_import_get(state: State<'_, AppState>) -> AppResult<AutoImport> {
    Ok(state.lib.auto_import()?)
}

/// Saves the auto-import options and watches their folders. With
/// `scan_on_start`, the folders are also read for files added while they
/// were not watched (with `scan_days`, those modified lately).
#[tauri::command(async)]
#[specta::specta]
pub fn auto_import_set(state: State<'_, AppState>, auto_import: AutoImport) -> AppResult<()> {
    state.lib.set_auto_import(&auto_import)?;
    state.watch(&auto_import)?;
    state.scan(&auto_import);
    Ok(())
}

/// How imported activities are matched to library activities.
#[tauri::command(async)]
#[specta::specta]
pub fn match_options_get(state: State<'_, AppState>) -> AppResult<MatchOptions> {
    Ok(state.lib.match_options()?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn match_options_set(state: State<'_, AppState>, match_options: MatchOptions) -> AppResult<()> {
    Ok(state.lib.set_match_options(&match_options)?)
}

/// Reads the watched folders now for files not yet seen, only those
/// modified within `days` (all when `null`). Returns the job id, or
/// `null` when the auto-import is off or has no folders.
#[tauri::command(async)]
#[specta::specta]
pub fn auto_import_scan(state: State<'_, AppState>, days: Option<u32>) -> AppResult<Option<u32>> {
    let options = state.lib.auto_import()?;
    Ok(state
        .lib
        .scan_folders_job(&options, days)
        .map(|job| state.jobs.submit(job) as u32))
}

#[tauri::command(async)]
#[specta::specta]
pub fn library_location(app: AppHandle) -> AppResult<String> {
    Ok(library_dir(&app).display().to_string())
}

/// Moves to another library folder (an existing one, or an empty folder for
/// a new library) and restarts.
#[tauri::command(async)]
#[specta::specta]
pub fn set_library_location(app: AppHandle, folder: PathBuf) -> AppResult<()> {
    set_library_dir(&app, &folder)?;
    app.restart();
}

/// Writes a backup folder: the database, original files, plugins and chart
/// scripts.
#[tauri::command(async)]
#[specta::specta]
pub fn export_library(state: State<'_, AppState>, folder: PathBuf) -> AppResult<()> {
    Ok(state.lib.export_library(&folder)?)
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
    harrier_service::backup::reset_library(state.lib.root())?;
    app.restart();
}
