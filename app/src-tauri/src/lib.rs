//! Harrier desktop app: wires the commands, events, menu and state into
//! Tauri. All domain logic lives in the `harrier-*` crates.

mod commands;
mod error;
mod state;

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::Manager;
use tauri::menu::{Menu, MenuItemBuilder, SubmenuBuilder};
use tauri_specta::{Builder, Event, collect_commands, collect_events};

use commands::*;
use state::{AppState, ChartScriptChanged, JobsProgress};

/// A menu item was chosen; the UI acts on its id ("import-files",
/// "import-folder", "export-library", "search", "settings").
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
pub struct MenuAction(pub String);

/// Commands with typed bindings. `get_streams` and `resolve_requests_raw`
/// return raw bytes and are registered separately.
fn specta_builder() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new()
        .commands(collect_commands![
            activity::list_activities,
            activity::get_activity,
            activity::update_activity,
            activity::delete_activity,
            activity::create_manual_activity,
            activity::range_stats,
            activity::test_interval_add_range,
            activity::test_interval_add_lap,
            activity::test_interval_delete,
            activity::workout_codes,
            activity::search,
            library::import_files,
            library::recompute_metrics,
            library::stale_count,
            library::settings_get,
            library::settings_set,
            library::set_watch_folder,
            library::library_location,
            library::set_library_location,
            library::export_library,
            library::restore_library,
            calendar::get_calendar,
            calendar::upsert_day_note,
            calendar::seasons_list,
            calendar::seasons_upsert,
            calendar::seasons_delete,
            calendar::events_list,
            calendar::events_upsert,
            calendar::events_delete,
            profile::athlete_get,
            profile::athlete_update,
            profile::body_metrics_list,
            profile::body_metrics_upsert,
            profile::body_metrics_delete,
            profile::body_csv_preview,
            profile::body_csv_import,
            profile::thresholds_list,
            profile::thresholds_upsert,
            profile::thresholds_delete,
            profile::zone_sets_list,
            profile::zone_sets_upsert,
            profile::zone_sets_delete,
            profile::zone_templates,
            profile::zone_sets_propose,
            profile::cp_efforts,
            profile::fit_cp,
            profile::cp_fits,
            profile::cp_fits_delete,
            profile::cp_save_thresholds,
            metrics::metric_infos,
            metrics::custom_metrics_list,
            metrics::custom_metrics_validate,
            metrics::custom_metrics_save,
            metrics::custom_metrics_delete,
            metrics::exercises_list,
            metrics::exercises_upsert,
            metrics::resolve_requests,
            segments::get_route,
            segments::segments_list,
            segments::segments_create,
            segments::segments_rename,
            segments::segments_delete,
            segments::segments_efforts,
            segments::segments_rematch,
            layout::pages_list,
            layout::pages_save,
            layout::pages_delete,
            layout::pages_export,
            layout::pages_import_preview,
            layout::pages_import,
            layout::plugins_list,
            layout::plugins_read_manifest,
            layout::plugins_install,
            layout::plugins_set_enabled,
            layout::plugins_uninstall,
            layout::plugins_source,
            scripts::charts_folder,
            scripts::set_charts_folder,
            scripts::chart_scripts_list,
            scripts::chart_scripts_source,
            scripts::chart_scripts_create,
            scripts::chart_scripts_open,
            scripts::chart_scripts_report_error,
        ])
        .events(collect_events![
            JobsProgress,
            MenuAction,
            ChartScriptChanged
        ])
        .dangerously_cast_bigints_to_number()
        // One TypeScript type per Rust type, so names stay stable.
        .disable_serde_phases()
        // Floats as `number`, not `number | null`: JSON values are finite;
        // gaps travel in the binary envelope. Keep in step with
        // crates/harrier-query/tests/ipc_types.rs.
        .semantic_types(
            specta_typescript::semantic::Configuration::empty().enable_lossless_floats(),
        )
}

/// Writes `ui/src/api/bindings.ts`. Runs on every debug build start.
pub fn export_bindings() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/api/bindings.ts");
    specta_builder()
        .export(specta_typescript::Typescript::default(), &path)
        .expect("failed to export TypeScript bindings");
}

fn file_menu(app: &tauri::AppHandle) -> tauri::Result<()> {
    let item = |id: &str, text: &str, accel: Option<&str>| {
        let b = MenuItemBuilder::with_id(id, text);
        match accel {
            Some(a) => b.accelerator(a),
            None => b,
        }
        .build(app)
    };
    let file = SubmenuBuilder::new(app, "File")
        .item(&item("import-files", "Import Files…", Some("CmdOrCtrl+O"))?)
        .item(&item(
            "import-folder",
            "Import Folder…",
            Some("CmdOrCtrl+Shift+O"),
        )?)
        .separator()
        .item(&item("search", "Search…", Some("CmdOrCtrl+K"))?)
        .separator()
        .item(&item("export-library", "Export Library…", None)?)
        .build()?;
    let menu = Menu::default(app)?;
    // After the app menu, before Edit.
    menu.insert(&file, 1)?;
    app.set_menu(menu)?;
    app.on_menu_event(|app, event| {
        let _ = MenuAction(event.id().0.clone()).emit(app);
    });
    Ok(())
}

/// The raw-byte commands. The return type pins the closure's runtime, which
/// `generate_handler!` cannot infer on its own.
fn raw_handler() -> impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![activity::get_streams, metrics::resolve_requests_raw]
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = specta_builder();
    #[cfg(debug_assertions)]
    export_bindings();

    let typed = builder.invoke_handler();
    let raw = raw_handler();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(move |invoke| match invoke.message.command() {
            "get_streams" | "resolve_requests_raw" => raw(invoke),
            _ => typed(invoke),
        })
        .setup(move |app| {
            builder.mount_events(app);
            let state = AppState::open(app.handle())
                .map_err(|e| -> Box<dyn std::error::Error> { e.into() })?;
            app.manage(state);
            file_menu(app.handle())?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Harrier");
}

#[cfg(test)]
mod tests {
    /// `cargo test -p harrier-app` regenerates the bindings without
    /// launching the app, and fails if a type cannot be exported.
    #[test]
    fn export_bindings() {
        super::export_bindings();
    }
}
