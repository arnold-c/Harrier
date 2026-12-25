//! Merging activities: suggest a plan, preview it, commit or discard it,
//! and undo it.

use harrier_core::ActivityId;
use harrier_service::jobs::Job;
use harrier_service::merge::{MergeMode, MergePlan, MergeSetup, MergeSources};

use crate::{AppResult, Session};

commands! {
    /// Suggests how to merge activities, in the order given: for Combine the
    /// first is the base, for Join they follow one another.
    fn merge_suggest(
        state: &Session,
        mode: MergeMode,
        ids: Vec<ActivityId>,
    ) -> AppResult<MergeSetup> {
        Ok(state.lib.suggest_merge(mode, &ids)?)
    }

    /// Builds a merge preview outside the library and returns its id. Edits
    /// made to the `previous` preview carry over, and it is discarded.
    fn merge_preview(
        state: &Session,
        plan: MergePlan,
        previous: Option<ActivityId>,
    ) -> AppResult<ActivityId> {
        Ok(state.lib.preview_merge(&plan, previous)?)
    }

    /// Moves a preview into the library and queues matching its segment
    /// efforts. The parts are hidden so the merge can be undone, or as `how`
    /// says, waiting ones dropped and library ones kept or deleted. Returns
    /// the job id.
    fn merge_commit(
        state: &Session,
        preview: ActivityId,
        sources: Vec<ActivityId>,
        how: MergeSources,
    ) -> AppResult<u32> {
        state.lib.commit_merge(preview, &sources, how)?;
        Ok(state.jobs.submit(Job::MatchSegments {
            activities: vec![preview],
        }) as u32)
    }

    fn merge_discard(state: &Session, preview: ActivityId) -> AppResult<()> {
        Ok(state.lib.discard_merge_preview(preview)?)
    }

    /// Undoes the merge that made an activity: the activities it was merged
    /// from go back to the library or the review list, and it is deleted.
    /// Returns them.
    fn merge_undo(state: &Session, id: ActivityId) -> AppResult<Vec<ActivityId>> {
        Ok(state.lib.undo_merge(id)?)
    }
}
