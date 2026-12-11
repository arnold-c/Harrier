//! Activities: list, detail, edit, streams, ranges, test intervals, workout
//! codes, search.

use std::collections::BTreeMap;

use harrier_core::strength::StrengthSet;
use harrier_core::{Activity, ActivityId, Channel, Lap};
use harrier_query::RangeStats;
use harrier_service::calendar::ManualActivity;
use harrier_store::activities::{ActivityFilter, ActivityPatch};
use harrier_store::calendar::SearchHit;
use harrier_store::cp::TestInterval;
use harrier_store::segments::{ActivitySearchEntry, SegmentEffort};
use serde::Serialize;
use specta::Type;
use tauri::State;
use tauri::ipc::Response;

use crate::error::AppResult;
use crate::state::AppState;

/// Everything the activity pages show besides streams.
#[derive(Debug, Clone, Serialize, Type)]
pub struct ActivityDetail {
    pub activity: Activity,
    pub laps: Vec<Lap>,
    pub metrics: BTreeMap<String, f64>,
    pub sets: Vec<StrengthSet>,
    pub test_intervals: Vec<TestInterval>,
    pub efforts: Vec<SegmentEffort>,
    pub channels: Vec<Channel>,
    #[serde(default)]
    pub has_route_segment: bool,
    #[serde(default)]
    pub route_proposal_skipped: bool,
}

#[tauri::command(async)]
#[specta::specta]
pub fn list_activities(
    state: State<'_, AppState>,
    filter: ActivityFilter,
) -> AppResult<Vec<Activity>> {
    Ok(state.lib.list_activities(&filter)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn get_activity(state: State<'_, AppState>, id: ActivityId) -> AppResult<ActivityDetail> {
    let lib = &state.lib;
    Ok(ActivityDetail {
        activity: lib.activity(id)?,
        laps: lib.laps(id)?,
        metrics: lib.activity_metrics(id)?,
        sets: lib.strength_sets(id)?,
        test_intervals: lib.test_intervals(id)?,
        efforts: lib.activity_segment_efforts(id)?,
        channels: lib.available_channels(id)?,
        has_route_segment: lib.activity_has_route_segment(id)?,
        route_proposal_skipped: lib.is_route_proposal_skipped(id)?,
    })
}

#[tauri::command(async)]
#[specta::specta]
pub fn update_activity(
    state: State<'_, AppState>,
    id: ActivityId,
    patch: ActivityPatch,
) -> AppResult<Activity> {
    let a = state.lib.update_activity(id, &patch)?;
    // Sport, RPE and weight edits change metrics.
    if patch.sport.is_some()
        || patch.rpe.is_some()
        || patch.sub_sport.is_some()
        || patch.weight_kg.is_some()
    {
        harrier_store::metrics::mark_activity_stale(&state.lib.conn(), id)?;
        state.jobs.submit(harrier_service::jobs::Job::Recompute);
    }
    Ok(a)
}

#[tauri::command(async)]
#[specta::specta]
pub fn delete_activity(state: State<'_, AppState>, id: ActivityId) -> AppResult<()> {
    Ok(state.lib.delete_activity(id)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn create_manual_activity(
    state: State<'_, AppState>,
    activity: ManualActivity,
) -> AppResult<ActivityId> {
    Ok(state.lib.create_manual_activity(&activity)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn range_stats(
    state: State<'_, AppState>,
    id: ActivityId,
    start_s: f64,
    end_s: f64,
) -> AppResult<RangeStats> {
    Ok(harrier_query::range_stats(&state.lib, id, start_s, end_s)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn test_interval_add_range(
    state: State<'_, AppState>,
    id: ActivityId,
    start_s: f64,
    end_s: f64,
) -> AppResult<TestInterval> {
    Ok(state.lib.add_test_interval(id, start_s, end_s)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn test_interval_add_lap(
    state: State<'_, AppState>,
    id: ActivityId,
    lap: u32,
) -> AppResult<TestInterval> {
    Ok(state.lib.add_test_interval_from_lap(id, lap)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn test_interval_delete(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    Ok(state.lib.delete_test_interval(id)?)
}

/// The workout codes in use, the most used first.
#[tauri::command(async)]
#[specta::specta]
pub fn workout_codes(state: State<'_, AppState>) -> AppResult<Vec<String>> {
    Ok(state.lib.workout_codes()?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn search(state: State<'_, AppState>, text: String) -> AppResult<Vec<SearchHit>> {
    Ok(state.lib.search(&text, 50)?)
}

/// Stream availability and matched segment/route IDs for every library activity.
#[tauri::command(async)]
#[specta::specta]
pub fn activity_search_index(state: State<'_, AppState>) -> AppResult<Vec<ActivitySearchEntry>> {
    Ok(state.lib.activity_search_index()?)
}

/// Full-resolution channels as raw bytes: `u32` sample count, `u32` channel
/// count, then per channel a `u32` name length, the UTF-8 name, padding to
/// 4 bytes and `count` little-endian `f32`s. Not in the typed bindings; the
/// UI decodes it in `api/raw.ts`.
#[tauri::command(async)]
pub fn get_streams(
    state: State<'_, AppState>,
    id: ActivityId,
    channels: Vec<Channel>,
) -> AppResult<Response> {
    let s = state.lib.streams(id, &channels)?;
    let cols: Vec<(Channel, &[f32])> = s.channels().collect();
    let mut out = Vec::new();
    out.extend_from_slice(&(s.len() as u32).to_le_bytes());
    out.extend_from_slice(&(cols.len() as u32).to_le_bytes());
    for (c, v) in cols {
        let name = c.as_str().as_bytes();
        out.extend_from_slice(&(name.len() as u32).to_le_bytes());
        out.extend_from_slice(name);
        while out.len() % 4 != 0 {
            out.push(0);
        }
        for x in v {
            out.extend_from_slice(&x.to_le_bytes());
        }
    }
    Ok(Response::new(out))
}
