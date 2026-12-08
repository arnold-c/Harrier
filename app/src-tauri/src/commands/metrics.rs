//! Metric catalogue, custom metrics, exercises and the chart data path.

use harrier_core::ActivityId;
use harrier_core::strength::Exercise;
use harrier_metrics::MetricInfo;
use harrier_metrics::custom::{CustomMetricDef, Diagnostics};
use harrier_query::{RequestEnvelope, ResultEnvelope};
use harrier_service::jobs::Job;
use tauri::State;
use tauri::ipc::Response;

use crate::error::AppResult;
use crate::state::AppState;

#[tauri::command(async)]
#[specta::specta]
pub fn metric_infos(state: State<'_, AppState>) -> AppResult<Vec<MetricInfo>> {
    Ok(state.lib.metric_infos())
}

#[tauri::command(async)]
#[specta::specta]
pub fn custom_metrics_list(state: State<'_, AppState>) -> AppResult<Vec<CustomMetricDef>> {
    Ok(state.lib.custom_metrics()?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn custom_metrics_validate(
    state: State<'_, AppState>,
    metric: CustomMetricDef,
    sample: Option<ActivityId>,
) -> AppResult<Diagnostics> {
    Ok(state.lib.validate_custom_metric(&metric, sample)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn custom_metrics_save(
    state: State<'_, AppState>,
    metric: CustomMetricDef,
) -> AppResult<CustomMetricDef> {
    let m = state.lib.save_custom_metric(&metric)?;
    state.jobs.submit(Job::Recompute);
    Ok(m)
}

#[tauri::command(async)]
#[specta::specta]
pub fn custom_metrics_delete(state: State<'_, AppState>, key: String) -> AppResult<()> {
    state.lib.delete_custom_metric(&key)?;
    state.jobs.submit(Job::Recompute);
    Ok(())
}

#[tauri::command(async)]
#[specta::specta]
pub fn exercises_list(state: State<'_, AppState>) -> AppResult<Vec<Exercise>> {
    Ok(state.lib.exercises()?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn exercises_upsert(state: State<'_, AppState>, exercise: Exercise) -> AppResult<Exercise> {
    Ok(state.lib.upsert_exercise(&exercise)?)
}

/// Resolves chart data requests as JSON.
#[tauri::command(async)]
#[specta::specta]
pub fn resolve_requests(
    state: State<'_, AppState>,
    requests: Vec<RequestEnvelope>,
) -> AppResult<Vec<ResultEnvelope>> {
    Ok(harrier_query::resolve_all(&state.lib, &requests))
}

/// Resolves chart data requests in the binary envelope (stream arrays as raw
/// `f32`). Not in the typed bindings; decoded by `api/raw.ts`.
#[tauri::command(async)]
pub fn resolve_requests_raw(
    state: State<'_, AppState>,
    requests: Vec<RequestEnvelope>,
) -> AppResult<Response> {
    Ok(Response::new(harrier_query::binary::encode(
        harrier_query::resolve_all(&state.lib, &requests),
    )))
}
