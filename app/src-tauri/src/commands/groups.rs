//! Activity groups: activities done as one session in parts, such as a
//! triathlon's legs and transitions.

use harrier_core::{ActivityGroup, ActivityId, GroupId};
use harrier_service::groups::GroupView;
use tauri::State;

use crate::error::AppResult;
use crate::state::AppState;

/// Every group, the latest first.
#[tauri::command(async)]
#[specta::specta]
pub fn groups_list(state: State<'_, AppState>) -> AppResult<Vec<GroupView>> {
    Ok(state.lib.activity_groups()?)
}

/// A group of the activities, in the order they started, with a
/// transition timed for each pause between legs. Not saved.
#[tauri::command(async)]
#[specta::specta]
pub fn groups_suggest(
    state: State<'_, AppState>,
    ids: Vec<ActivityId>,
) -> AppResult<ActivityGroup> {
    Ok(state.lib.suggest_group(&ids)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn groups_create(state: State<'_, AppState>, group: ActivityGroup) -> AppResult<GroupView> {
    Ok(state.lib.create_group(&group)?)
}

#[tauri::command(async)]
#[specta::specta]
pub fn groups_update(state: State<'_, AppState>, group: ActivityGroup) -> AppResult<GroupView> {
    Ok(state.lib.update_group(&group)?)
}

/// Deletes the group; its activities stay.
#[tauri::command(async)]
#[specta::specta]
pub fn groups_delete(state: State<'_, AppState>, id: GroupId) -> AppResult<()> {
    Ok(state.lib.delete_group(id)?)
}
