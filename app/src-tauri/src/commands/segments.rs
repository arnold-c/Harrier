//! Routes and segments.

use harrier_core::ActivityId;
use harrier_geo::Route;
use harrier_service::jobs::Job;
use harrier_service::segments::SegmentInfo;
use harrier_store::segments::SegmentEffort;
use serde::Serialize;
use specta::Type;
use tauri::State;

use crate::error::AppResult;
use crate::state::AppState;

#[derive(Debug, Clone, Serialize, Type)]
pub struct CreatedSegment {
    pub segment: SegmentInfo,
    /// The background job matching it against history.
    pub job: u32,
}

#[tauri::command(async)]
#[specta::specta]
pub fn get_route(state: State<'_, AppState>, id: ActivityId, tolerance_m: f64) -> AppResult<Route> {
    Ok(state.lib.route(id, tolerance_m)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn segments_list(state: State<'_, AppState>) -> AppResult<Vec<SegmentInfo>> {
    Ok(state.lib.segments()?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn segments_create(
    state: State<'_, AppState>,
    activity: ActivityId,
    start_s: f64,
    end_s: f64,
    name: String,
) -> AppResult<CreatedSegment> {
    let segment = state.lib.create_segment(activity, start_s, end_s, &name)?;
    let job = state.jobs.submit(Job::RematchSegment {
        segment: segment.id,
    }) as u32;
    Ok(CreatedSegment { segment, job })
}

#[tauri::command(async)]
#[specta::specta]
pub fn segments_rename(state: State<'_, AppState>, id: i64, name: String) -> AppResult<()> {
    Ok(state.lib.rename_segment(id, &name)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn segments_delete(state: State<'_, AppState>, id: i64) -> AppResult<()> {
    Ok(state.lib.delete_segment(id)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn segments_efforts(state: State<'_, AppState>, id: i64) -> AppResult<Vec<SegmentEffort>> {
    Ok(state.lib.segment_efforts(id)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn segments_rematch(state: State<'_, AppState>, id: i64) -> AppResult<u32> {
    Ok(state.jobs.submit(Job::RematchSegment { segment: id }) as u32)
}
