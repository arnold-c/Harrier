//! Routes and segments.

use harrier_core::{ActivityId, Sport};
use harrier_geo::Route;
use harrier_service::jobs::Job;
use harrier_service::segments::{RouteCandidate, SegmentInfo};
use harrier_store::segments::{RouteSegmentLink, SegmentEffort};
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
    sub_sport: Option<String>,
) -> AppResult<CreatedSegment> {
    let segment = state
        .lib
        .create_segment_with_options(activity, start_s, end_s, &name, sub_sport, false)?;
    let job = state.jobs.submit(Job::RematchSegment {
        segment: segment.id,
    }) as u32;
    Ok(CreatedSegment { segment, job })
}

/// Creates a full-route segment spanning an activity's entire GPS track.
#[tauri::command(async)]
#[specta::specta]
pub fn segments_create_route(
    state: State<'_, AppState>,
    activity: ActivityId,
    name: String,
    sub_sport: Option<String>,
) -> AppResult<CreatedSegment> {
    let segment = state.lib.create_route_segment(activity, &name, sub_sport)?;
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

/// Confirms an imported segment (optionally changing its sport, which rematches
/// its efforts against activities of the chosen sport).
#[tauri::command(async)]
#[specta::specta]
pub fn segments_confirm(
    state: State<'_, AppState>,
    id: i64,
    sport: Option<Sport>,
) -> AppResult<SegmentInfo> {
    Ok(state.lib.confirm_segment(id, sport)?)
}

/// Changes a segment's sport and rematches its efforts.
#[tauri::command(async)]
#[specta::specta]
pub fn segments_set_sport(
    state: State<'_, AppState>,
    id: i64,
    sport: Sport,
) -> AppResult<SegmentInfo> {
    Ok(state.lib.set_segment_sport(id, sport)?)
}

/// Updates a segment's explicit sub-sport link (`None` clears it).
#[tauri::command(async)]
#[specta::specta]
pub fn segments_set_sub_sport(
    state: State<'_, AppState>,
    id: i64,
    sub_sport: Option<String>,
) -> AppResult<SegmentInfo> {
    Ok(state.lib.set_segment_sub_sport(id, sub_sport)?)
}

/// Permanently skips (or un-skips) full-route segment proposals for an activity.
#[tauri::command(async)]
#[specta::specta]
pub fn segments_skip_route_proposal(
    state: State<'_, AppState>,
    activity: ActivityId,
    skipped: bool,
) -> AppResult<()> {
    Ok(state.lib.set_route_proposal_skipped(activity, skipped)?)
}

/// Scans unrouted GPS activities and proposes clustered full-route candidates.
#[tauri::command(async)]
#[specta::specta]
pub fn segments_discover_routes(
    state: State<'_, AppState>,
    max_candidates: u32,
) -> AppResult<Vec<RouteCandidate>> {
    Ok(state
        .lib
        .discover_route_candidates(max_candidates as usize)?)
}

/// The partial segments ridden inside a route's efforts, in order along it.
#[tauri::command(async)]
#[specta::specta]
pub fn segments_route_segments(
    state: State<'_, AppState>,
    id: i64,
) -> AppResult<Vec<RouteSegmentLink>> {
    Ok(state.lib.route_segments(id)?)
}

/// Activity IDs that match at least one unconfirmed segment.
#[tauri::command(async)]
#[specta::specta]
pub fn segments_unconfirmed_activities(state: State<'_, AppState>) -> AppResult<Vec<ActivityId>> {
    Ok(state.lib.unconfirmed_segment_activities()?)
}
