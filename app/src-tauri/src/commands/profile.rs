//! Athlete settings, body metrics, thresholds, zones and CP fitting.

use std::path::PathBuf;

use chrono::NaiveDate;
use harrier_core::{Athlete, BodyMetric, Sport, Threshold, ZoneSet};
use harrier_import::body_csv::BodyCsvMapping;
use harrier_metrics::cp::Effort;
use harrier_metrics::zones::ZoneTemplate;
use harrier_service::body_csv::{BodyCsvPreview, BodyCsvResult};
use harrier_service::jobs::Job;
use harrier_service::load::{CpFitRequest, SavedCpFit};
use tauri::State;

use crate::error::AppResult;
use crate::state::AppState;

/// Profile edits mark metrics stale; recompute in the background.
fn recompute(state: &AppState) {
    state.jobs.submit(Job::Recompute);
}

#[tauri::command(async)]
#[specta::specta]
pub fn athlete_get(state: State<'_, AppState>) -> AppResult<Athlete> {
    Ok(state.lib.athlete_settings()?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn athlete_update(state: State<'_, AppState>, athlete: Athlete) -> AppResult<Athlete> {
    let a = state.lib.update_athlete_settings(&athlete)?;
    recompute(&state);
    Ok(a)
}

#[tauri::command(async)]
#[specta::specta]
pub fn body_metrics_list(
    state: State<'_, AppState>,
    kinds: Vec<String>,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
) -> AppResult<Vec<BodyMetric>> {
    Ok(state.lib.body_metrics(&kinds, from, to)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn body_metrics_upsert(
    state: State<'_, AppState>,
    metric: BodyMetric,
) -> AppResult<BodyMetric> {
    let m = state.lib.upsert_body_metric(&metric)?;
    recompute(&state);
    Ok(m)
}

#[tauri::command(async)]
#[specta::specta]
pub fn body_metrics_delete(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    state.lib.delete_body_metric(id)?;
    recompute(&state);
    Ok(())
}

#[tauri::command(async)]
#[specta::specta]
pub fn body_csv_preview(state: State<'_, AppState>, path: PathBuf) -> AppResult<BodyCsvPreview> {
    Ok(state.lib.body_csv_preview(&path)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn body_csv_import(
    state: State<'_, AppState>,
    path: PathBuf,
    mapping: BodyCsvMapping,
    overwrite: bool,
) -> AppResult<BodyCsvResult> {
    let r = state.lib.body_csv_import(&path, &mapping, overwrite)?;
    recompute(&state);
    Ok(r)
}

#[tauri::command(async)]
#[specta::specta]
pub fn thresholds_list(state: State<'_, AppState>) -> AppResult<Vec<Threshold>> {
    Ok(state.lib.thresholds()?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn thresholds_upsert(state: State<'_, AppState>, threshold: Threshold) -> AppResult<Threshold> {
    let t = state.lib.upsert_threshold(&threshold)?;
    recompute(&state);
    Ok(t)
}

#[tauri::command(async)]
#[specta::specta]
pub fn thresholds_delete(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    state.lib.delete_threshold(id)?;
    recompute(&state);
    Ok(())
}

#[tauri::command(async)]
#[specta::specta]
pub fn zone_sets_list(state: State<'_, AppState>) -> AppResult<Vec<ZoneSet>> {
    Ok(state.lib.zone_sets()?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn zone_sets_upsert(state: State<'_, AppState>, zone_set: ZoneSet) -> AppResult<ZoneSet> {
    let z = state.lib.upsert_zone_set(&zone_set)?;
    recompute(&state);
    Ok(z)
}

#[tauri::command(async)]
#[specta::specta]
pub fn zone_sets_delete(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    state.lib.delete_zone_set(id)?;
    recompute(&state);
    Ok(())
}

#[tauri::command(async)]
#[specta::specta]
pub fn zone_templates(state: State<'_, AppState>) -> AppResult<Vec<ZoneTemplate>> {
    Ok(state.lib.zone_templates())
}

#[tauri::command(async)]
#[specta::specta]
pub fn zone_sets_propose(
    state: State<'_, AppState>,
    template: String,
    fit: Option<i64>,
    valid_from: NaiveDate,
) -> AppResult<ZoneSet> {
    Ok(state.lib.propose_zones(&template, fit, valid_from)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn cp_efforts(state: State<'_, AppState>, request: CpFitRequest) -> AppResult<Vec<Effort>> {
    Ok(state.lib.cp_efforts(&request)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn fit_cp(state: State<'_, AppState>, request: CpFitRequest) -> AppResult<SavedCpFit> {
    Ok(state.lib.fit_cp(&request)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn cp_fits(state: State<'_, AppState>, sport: Option<Sport>) -> AppResult<Vec<SavedCpFit>> {
    Ok(state.lib.cp_fits(sport)?)
}

/// Deletes a saved fit; thresholds saved from it are kept.
#[tauri::command(async)]
#[specta::specta]
pub fn cp_fits_delete(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    Ok(state.lib.delete_cp_fit(id)?)
}

/// Promotes a cached draft fit so it stays in "Previous fits".
#[tauri::command(async)]
#[specta::specta]
pub fn cp_save_fit(state: State<'_, AppState>, fit: i64) -> AppResult<()> {
    Ok(state.lib.save_cp_fit(fit)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn cp_save_thresholds(
    state: State<'_, AppState>,
    fit: i64,
    valid_from: Option<NaiveDate>,
) -> AppResult<Vec<Threshold>> {
    let t = state.lib.save_cp_thresholds(fit, valid_from)?;
    recompute(&state);
    Ok(t)
}
