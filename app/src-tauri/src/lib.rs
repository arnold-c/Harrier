//! Harrier desktop app: wires the commands, events, menu and state into
//! Tauri. All domain logic lives in the `harrier-*` crates.

mod commands;
mod error;
mod menu;
mod state;

use tauri::Manager;
use tauri_specta::{Builder, collect_commands, collect_events};

use commands::garmin::GarminSignIn;
use commands::*;
use menu::MenuAction;
use state::{AppState, ChartScriptChanged, JobsProgress};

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
            activity::activity_search_index,
            library::import_files,
            library::import_gc_athlete,
            library::recompute_metrics,
            library::stale_count,
            library::settings_get,
            library::settings_set,
            library::auto_import_get,
            library::auto_import_set,
            library::auto_import_scan,
            library::food_tracker_get,
            library::food_tracker_set,
            library::food_tracker_users,
            library::food_tracker_sync,
            garmin::garmin_status,
            garmin::garmin_get,
            garmin::garmin_set,
            garmin::garmin_sync,
            garmin::garmin_fetch_again,
            garmin::garmin_use_tokens,
            garmin::garmin_sign_out,
            garmin::garmin_sign_in,
            library::match_options_get,
            library::match_options_set,
            library::library_location,
            library::set_library_location,
            library::export_library,
            library::restore_library,
            library::reset_library,
            calendar::get_calendar,
            calendar::upsert_day_note,
            calendar::seasons_list,
            calendar::seasons_upsert,
            calendar::seasons_delete,
            calendar::events_list,
            calendar::events_upsert,
            calendar::events_delete,
            review::staged_list,
            review::staged_accept,
            review::staged_skip,
            review::duplicates_scan,
            review::ignored_files_list,
            review::ignored_files_allow,
            review::ignored_files_review,
            review::originals_redundant,
            merge::merge_suggest,
            merge::merge_preview,
            merge::merge_commit,
            merge::merge_discard,
            groups::groups_list,
            groups::groups_suggest,
            groups::groups_create,
            groups::groups_update,
            groups::groups_delete,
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
            profile::cp_save_fit,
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
            segments::segments_create_route,
            segments::segments_rename,
            segments::segments_delete,
            segments::segments_efforts,
            segments::segments_rematch,
            segments::segments_confirm,
            segments::segments_set_sport,
            segments::segments_set_sub_sport,
            segments::segments_skip_route_proposal,
            segments::segments_discover_routes,
            segments::segments_route_segments,
            segments::segments_unconfirmed_activities,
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
            scripts::chart_scripts_file,
            scripts::chart_scripts_rename,
            scripts::chart_scripts_create,
            scripts::chart_scripts_open,
            scripts::chart_scripts_report_error,
            planner::plan_today,
            planner::plan_solve,
            planner::plan_swap_day,
            planner::availability_get,
            planner::availability_set_pattern,
            planner::availability_add_override,
            planner::availability_delete_override,
            planner::templates_list,
            planner::templates_upsert,
            planner::templates_set_enabled,
            planner::test_schedule_get,
            planner::test_schedule_set,
            planner::goals_list,
            planner::goals_upsert,
            planner::goals_delete,
            planner::capacities_list,
            planner::capacities_get,
            planner::capacities_for_plan,
            planner::model_refit,
            planner::backtest_run,
            planner::planner_settings_get,
            planner::planner_settings_set,
            planner::epoch_set_status,
            planner::forecast_models_list,
            training::workouts_list,
            training::workouts_get,
            training::workouts_save,
            training::workouts_duplicate,
            training::workouts_delete,
            training::workout_text_parse,
            training::workout_text_print,
            training::workout_preview,
            training::planned_list,
            training::planned_place,
            training::planned_place_own,
            training::planned_copy,
            training::planned_update,
            training::planned_edit,
            training::planned_relink,
            training::planned_delete,
            training::planned_link_activity,
            training::plan_templates_list,
            training::plan_templates_save,
            training::plan_templates_replace_builtin,
            training::plan_templates_delete,
            training::plan_templates_hidden,
            training::plan_templates_restore_builtins,
            training::plan_templates_import_opengym,
            training::plans_list,
            training::plans_save,
            training::plans_apply,
            training::plans_preview,
            training::plans_delete,
            training::plans_save_as_template,
            training::plan_text_parse,
            training::plan_text_print,
            training::plan_checks,
            training::planned_missed,
            training::planned_reschedule,
            training::plan_accept,
            training::plan_day_workouts,
            training::events_taper,
            training::workouts_variants,
            training::workouts_make_variant,
            training::planned_switch_variant,
            training::workout_export_fit,
            training::planned_export_fit,
            training::plan_export_lifting,
            training::calendar_feed_get,
            training::calendar_feed_set,
            menu::set_menu_shortcuts,
        ])
        .events(collect_events![
            JobsProgress,
            MenuAction,
            ChartScriptChanged,
            GarminSignIn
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
            menu::install(app.handle())?;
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
