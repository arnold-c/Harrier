//! Chart scripts: JavaScript files in a watched folder, edited in the
//! user's own editor (see `harrier_service::chart_scripts`).

use std::path::PathBuf;

use harrier_service::chart_scripts::{ChartScript, ChartScriptError, RenamedChartScript};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, State};

use crate::error::AppResult;
use crate::state::AppState;

/// A new script, and whether it was opened in the editor.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct CreatedChartScript {
    pub script: ChartScript,
    pub opened: bool,
}

#[tauri::command(async)]
#[specta::specta]
pub fn charts_folder(state: State<'_, AppState>) -> AppResult<String> {
    Ok(state.lib.charts_folder()?.display().to_string())
}

/// Chooses the scripts folder (`null` for the library's `charts`) and
/// watches it. Returns the folder.
#[tauri::command(async)]
#[specta::specta]
pub fn set_charts_folder(
    app: AppHandle,
    state: State<'_, AppState>,
    folder: Option<PathBuf>,
) -> AppResult<String> {
    state.lib.set_charts_folder(folder.as_deref())?;
    Ok(state.watch_scripts(&app)?.display().to_string())
}

#[tauri::command(async)]
#[specta::specta]
pub fn chart_scripts_list(state: State<'_, AppState>) -> AppResult<Vec<ChartScript>> {
    Ok(state.lib.chart_scripts()?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn chart_scripts_source(state: State<'_, AppState>, name: String) -> AppResult<String> {
    Ok(state.lib.chart_script_source(&name)?)
}

/// A chart, a module it imports or `imports.json`, by its path relative
/// to the scripts folder.
#[tauri::command(async)]
#[specta::specta]
pub fn chart_scripts_file(state: State<'_, AppState>, path: String) -> AppResult<String> {
    Ok(state.lib.chart_script_file(&path)?)
}

/// Renames a chart: a copy under the new name, or with the rename setting
/// at "move", the file itself, with pages updated.
#[tauri::command(async)]
#[specta::specta]
pub fn chart_scripts_rename(
    state: State<'_, AppState>,
    name: String,
    title: String,
) -> AppResult<RenamedChartScript> {
    Ok(state.lib.rename_chart_script(&name, &title)?)
}

/// Writes a new script from the template and, if the setting says so,
/// opens it in the editor.
#[tauri::command(async)]
#[specta::specta]
pub fn chart_scripts_create(
    state: State<'_, AppState>,
    title: String,
) -> AppResult<CreatedChartScript> {
    let script = state.lib.create_chart_script(&title)?;
    let opened = state.lib.chart_open_on_create()?;
    if opened {
        state.lib.open_chart_script(&script.name, None)?;
    }
    Ok(CreatedChartScript { script, opened })
}

/// Opens a file of the scripts folder (`pace.js`, `lib/pace.js`) in the
/// user's editor, at `line` if the command takes one.
#[tauri::command(async)]
#[specta::specta]
pub fn chart_scripts_open(
    state: State<'_, AppState>,
    path: String,
    line: Option<u32>,
) -> AppResult<()> {
    Ok(state.lib.open_chart_script(&path, line)?)
}

/// Records a script's error for the editor's quickfix list, or clears it.
#[tauri::command(async)]
#[specta::specta]
pub fn chart_scripts_report_error(
    state: State<'_, AppState>,
    name: String,
    error: Option<ChartScriptError>,
) -> AppResult<()> {
    Ok(state.lib.report_chart_script_error(&name, error.as_ref())?)
}
