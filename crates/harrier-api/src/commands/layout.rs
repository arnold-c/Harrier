//! Pages and plugins.

use std::path::PathBuf;

use harrier_service::pages::{BundlePreview, Page, PageBundle};
use harrier_service::plugins::{PluginManifest, PluginRecord};
use serde_json::Value;

use crate::{AppError, AppResult, Session};

fn read_bundle(path: &PathBuf) -> AppResult<PageBundle> {
    let bytes = std::fs::read(path)?;
    serde_json::from_slice(&bytes).map_err(|e| AppError {
        message: format!("not a page bundle: {e}"),
    })
}

commands! {
    fn pages_list(state: &Session, tab: String) -> AppResult<Vec<Page>> {
        Ok(state.lib.pages(&tab)?)
    }

    fn pages_save(
        state: &Session,
        id: Option<String>,
        ord: Option<i32>,
        spec: Value,
    ) -> AppResult<Page> {
        Ok(state.lib.save_page(id.as_deref(), ord, &spec)?)
    }

    /// Deletes a user page, or resets a customised built-in page.
    fn pages_delete(state: &Session, id: String) -> AppResult<()> {
        Ok(state.lib.delete_page(&id)?)
    }

    /// Writes a `.harrierpage` bundle, with the chart scripts its tiles
    /// show and `modules`, the files of the scripts folder they import.
    fn pages_export(
        state: &Session,
        id: String,
        path: PathBuf,
        modules: Option<Vec<String>>,
    ) -> AppResult<()> {
        let bundle = state.lib.export_page(&id, &modules.unwrap_or_default())?;
        std::fs::write(&path, serde_json::to_vec_pretty(&bundle)?)?;
        Ok(())
    }

    fn pages_import_preview(state: &Session, path: PathBuf) -> AppResult<BundlePreview> {
        Ok(state.lib.preview_page_bundle(&read_bundle(&path)?)?)
    }

    fn pages_import(state: &Session, path: PathBuf) -> AppResult<Page> {
        Ok(state.lib.import_page_bundle(&read_bundle(&path)?)?)
    }

    fn plugins_list(state: &Session) -> AppResult<Vec<PluginRecord>> {
        Ok(state.lib.plugins()?)
    }

    fn plugins_read_manifest(
        state: &Session,
        folder: PathBuf,
    ) -> AppResult<PluginManifest> {
        Ok(state.lib.read_plugin_manifest(&folder)?)
    }

    fn plugins_install(state: &Session, folder: PathBuf) -> AppResult<PluginRecord> {
        Ok(state.lib.install_plugin(&folder)?)
    }

    fn plugins_set_enabled(state: &Session, id: String, enabled: bool) -> AppResult<()> {
        Ok(state.lib.set_plugin_enabled(&id, enabled)?)
    }

    fn plugins_uninstall(state: &Session, id: String) -> AppResult<()> {
        Ok(state.lib.uninstall_plugin(&id)?)
    }

    /// The plugin's entry module source, loaded into its sandboxed iframe.
    fn plugins_source(state: &Session, id: String) -> AppResult<String> {
        Ok(state.lib.plugin_source(&id)?)
    }
}
