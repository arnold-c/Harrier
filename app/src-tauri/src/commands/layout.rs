//! Pages and plugins.

use std::path::PathBuf;

use harrier_service::pages::{BundlePreview, Page, PageBundle};
use harrier_service::plugins::{PluginManifest, PluginRecord};
use serde_json::Value;
use tauri::State;

use crate::error::{AppError, AppResult};
use crate::state::AppState;

#[tauri::command(async)]
#[specta::specta]
pub fn pages_list(state: State<'_, AppState>, tab: String) -> AppResult<Vec<Page>> {
    Ok(state.lib.pages(&tab)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn pages_save(
    state: State<'_, AppState>,
    id: Option<String>,
    ord: Option<i32>,
    spec: Value,
) -> AppResult<Page> {
    Ok(state.lib.save_page(id.as_deref(), ord, &spec)?)
}

/// Deletes a user page, or resets a customised built-in page.
#[tauri::command(async)]
#[specta::specta]
pub fn pages_delete(state: State<'_, AppState>, id: String) -> AppResult<()> {
    Ok(state.lib.delete_page(&id)?)
}

/// Writes a `.harrierpage` bundle.
#[tauri::command(async)]
#[specta::specta]
pub fn pages_export(state: State<'_, AppState>, id: String, path: PathBuf) -> AppResult<()> {
    let bundle = state.lib.export_page(&id)?;
    std::fs::write(&path, serde_json::to_vec_pretty(&bundle)?)?;
    Ok(())
}

fn read_bundle(path: &PathBuf) -> AppResult<PageBundle> {
    let bytes = std::fs::read(path)?;
    serde_json::from_slice(&bytes).map_err(|e| AppError {
        message: format!("not a page bundle: {e}"),
    })
}

#[tauri::command(async)]
#[specta::specta]
pub fn pages_import_preview(state: State<'_, AppState>, path: PathBuf) -> AppResult<BundlePreview> {
    Ok(state.lib.preview_page_bundle(&read_bundle(&path)?)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn pages_import(state: State<'_, AppState>, path: PathBuf) -> AppResult<Page> {
    Ok(state.lib.import_page_bundle(&read_bundle(&path)?)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn plugins_list(state: State<'_, AppState>) -> AppResult<Vec<PluginRecord>> {
    Ok(state.lib.plugins()?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn plugins_read_manifest(
    state: State<'_, AppState>,
    folder: PathBuf,
) -> AppResult<PluginManifest> {
    Ok(state.lib.read_plugin_manifest(&folder)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn plugins_install(state: State<'_, AppState>, folder: PathBuf) -> AppResult<PluginRecord> {
    Ok(state.lib.install_plugin(&folder)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn plugins_set_enabled(state: State<'_, AppState>, id: String, enabled: bool) -> AppResult<()> {
    Ok(state.lib.set_plugin_enabled(&id, enabled)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn plugins_uninstall(state: State<'_, AppState>, id: String) -> AppResult<()> {
    Ok(state.lib.uninstall_plugin(&id)?)
}

/// The plugin's entry module source, loaded into its sandboxed iframe.
#[tauri::command(async)]
#[specta::specta]
pub fn plugins_source(state: State<'_, AppState>, id: String) -> AppResult<String> {
    Ok(state.lib.plugin_source(&id)?)
}
