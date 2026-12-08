//! Merging activities: suggest a plan, preview it, commit or discard it.

use harrier_core::ActivityId;
use harrier_service::jobs::Job;
use harrier_service::merge::{MergeMode, MergePlan, MergeSetup};
use tauri::State;

use crate::error::AppResult;
use crate::state::AppState;

/// Suggests how to merge activities, in the order given: for Combine the
/// first is the base, for Join they follow one another.
#[tauri::command(async)]
#[specta::specta]
pub fn merge_suggest(
    state: State<'_, AppState>,
    mode: MergeMode,
    ids: Vec<ActivityId>,
) -> AppResult<MergeSetup> {
    Ok(state.lib.suggest_merge(mode, &ids)?)
}

/// Builds a merge preview outside the library and returns its id. Edits
/// made to the `previous` preview carry over, and it is discarded.
#[tauri::command(async)]
#[specta::specta]
pub fn merge_preview(
    state: State<'_, AppState>,
    plan: MergePlan,
    previous: Option<ActivityId>,
) -> AppResult<ActivityId> {
    Ok(state.lib.preview_merge(&plan, previous)?)
}

/// Moves a preview into the library and queues matching its segment
/// efforts. Staged parts are dropped; library parts are kept as copies, or
/// with `delete_sources`, deleted. Returns the job id.
#[tauri::command(async)]
#[specta::specta]
pub fn merge_commit(
    state: State<'_, AppState>,
    preview: ActivityId,
    sources: Vec<ActivityId>,
    delete_sources: bool,
) -> AppResult<u32> {
    state.lib.commit_merge(preview, &sources, delete_sources)?;
    Ok(state.jobs.submit(Job::MatchSegments {
        activities: vec![preview],
    }) as u32)
}

#[tauri::command(async)]
#[specta::specta]
pub fn merge_discard(state: State<'_, AppState>, preview: ActivityId) -> AppResult<()> {
    Ok(state.lib.discard_merge_preview(preview)?)
}
