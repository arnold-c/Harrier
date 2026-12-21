//! Activity groups: activities done as one session in parts, such as a
//! triathlon's legs and transitions.

use harrier_core::{ActivityGroup, ActivityId, GroupId};
use harrier_service::groups::GroupView;

use crate::{AppResult, Host};

commands! {
    /// Every group, the latest first.
    fn groups_list(state: &Host) -> AppResult<Vec<GroupView>> {
        Ok(state.lib.activity_groups()?)
    }

    /// A group of the activities, in the order they started, with a
    /// transition timed for each pause between legs. Not saved.
    fn groups_suggest(
        state: &Host,
        ids: Vec<ActivityId>,
    ) -> AppResult<ActivityGroup> {
        Ok(state.lib.suggest_group(&ids)?)
    }

    fn groups_create(state: &Host, group: ActivityGroup) -> AppResult<GroupView> {
        Ok(state.lib.create_group(&group)?)
    }

    fn groups_update(state: &Host, group: ActivityGroup) -> AppResult<GroupView> {
        Ok(state.lib.update_group(&group)?)
    }

    /// Deletes the group; its activities stay.
    fn groups_delete(state: &Host, id: GroupId) -> AppResult<()> {
        Ok(state.lib.delete_group(id)?)
    }
}
