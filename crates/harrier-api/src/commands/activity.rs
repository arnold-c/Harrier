//! Activities: list, detail, edit, streams, ranges, test intervals, workout
//! codes, search.

use std::collections::BTreeMap;

use harrier_core::strength::StrengthSet;
use harrier_core::{Activity, ActivityId, Channel, Lap};
use harrier_metrics::anomalies::Anomaly;
use harrier_query::RangeStats;
use harrier_service::calendar::ManualActivity;
use harrier_service::edits::{EditOp, EditSummary, EditsView, PoolSwimView};
use harrier_service::processing::StreamView;
use harrier_store::activities::{ActivityFilter, ActivityPatch};
use harrier_store::calendar::SearchHit;
use harrier_store::cp::TestInterval;
use harrier_store::imports::MatchVerdict;
use harrier_store::segments::{ActivitySearchEntry, SegmentEffort};
use serde::Serialize;
use specta::Type;

use crate::{AppResult, Session};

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
    /// For a merged activity, the activities it was merged from, kept
    /// hidden so the merge can be undone, in plan order.
    #[serde(default)]
    pub merged_from: Vec<Activity>,
    /// For an activity hidden for a merge, the merged activity.
    #[serde(default)]
    pub merged_into: Option<ActivityId>,
    /// For a merge made on import, stacking a recording of the same
    /// session, what was measured and decided.
    #[serde(default)]
    pub merge_verdict: Option<MatchVerdict>,
}

commands! {
    fn list_activities(
        state: &Session,
        filter: ActivityFilter,
    ) -> AppResult<Vec<Activity>> {
        Ok(state.lib.list_activities(&filter)?)
    }

    fn get_activity(state: &Session, id: ActivityId) -> AppResult<ActivityDetail> {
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
            merged_from: lib.merged_from(id)?,
            merged_into: lib.merged_into(id)?,
            merge_verdict: lib.merge_verdict(id)?,
        })
    }

    fn update_activity(
        state: &Session,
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

    fn delete_activity(state: &Session, id: ActivityId) -> AppResult<()> {
        Ok(state.lib.delete_activity(id)?)
    }

    /// Reads activities again from their original files, replacing what was
    /// read before but keeping the details the user gave them; a merged
    /// activity that keeps its parts reads them again and is built again.
    /// Returns the job id.
    fn activities_reread(state: &Session, ids: Vec<ActivityId>) -> AppResult<u32> {
        Ok(state
            .jobs
            .submit(harrier_service::jobs::Job::Reread { activities: ids }) as u32)
    }

    fn create_manual_activity(
        state: &Session,
        activity: ManualActivity,
    ) -> AppResult<ActivityId> {
        Ok(state.lib.create_manual_activity(&activity)?)
    }

    /// The stretches of an activity's streams that look wrong, with the
    /// saved edits under the processing rules as set, or as `view` says.
    fn activity_anomalies(
        state: &Session,
        id: ActivityId,
        view: Option<StreamView>,
    ) -> AppResult<Vec<Anomaly>> {
        Ok(state.lib.anomalies(id, &view.unwrap_or_default())?)
    }

    /// Where an activity's edits by hand stand: a draft waiting, and the
    /// stretches edited.
    fn activity_edits(state: &Session, id: ActivityId) -> AppResult<EditSummary> {
        Ok(state.lib.edit_summary(id)?)
    }

    /// Applies edits to an activity's draft, starting one from its saved
    /// edits when there is none.
    fn activity_edits_draft(
        state: &Session,
        id: ActivityId,
        ops: Vec<EditOp>,
    ) -> AppResult<EditSummary> {
        Ok(state.lib.edit_draft(id, &ops)?)
    }

    /// Saves an activity's draft as its edits and computes its metrics
    /// again.
    fn activity_edits_save(state: &Session, id: ActivityId) -> AppResult<()> {
        state.lib.save_edits(id)?;
        state.jobs.submit(harrier_service::jobs::Job::Recompute);
        Ok(())
    }

    /// A pool swim's lengths, with the edits `edits` names (the saved ones
    /// by default), and those that look miscounted; `null` for an activity
    /// without lengths.
    fn activity_pool_swim(
        state: &Session,
        id: ActivityId,
        edits: Option<EditsView>,
    ) -> AppResult<Option<PoolSwimView>> {
        Ok(state.lib.pool_swim_view(id, edits.unwrap_or_default())?)
    }

    /// Drops an activity's draft, keeping its saved edits.
    fn activity_edits_discard(state: &Session, id: ActivityId) -> AppResult<()> {
        Ok(state.lib.discard_edits(id)?)
    }

    fn range_stats(
        state: &Session,
        id: ActivityId,
        start_s: f64,
        end_s: f64,
    ) -> AppResult<RangeStats> {
        Ok(harrier_query::range_stats(&state.lib, id, start_s, end_s)?)
    }

    fn test_interval_add_range(
        state: &Session,
        id: ActivityId,
        start_s: f64,
        end_s: f64,
    ) -> AppResult<TestInterval> {
        Ok(state.lib.add_test_interval(id, start_s, end_s)?)
    }

    fn test_interval_add_lap(
        state: &Session,
        id: ActivityId,
        lap: u32,
    ) -> AppResult<TestInterval> {
        Ok(state.lib.add_test_interval_from_lap(id, lap)?)
    }

    fn test_interval_delete(state: &Session, id: i64) -> AppResult<()> {
        Ok(state.lib.delete_test_interval(id)?)
    }

    /// The workout codes in use, the most used first.
    fn workout_codes(state: &Session) -> AppResult<Vec<String>> {
        Ok(state.lib.workout_codes()?)
    }

    fn search(state: &Session, text: String) -> AppResult<Vec<SearchHit>> {
        Ok(state.lib.search(&text, 50)?)
    }

    /// Stream availability and matched segment/route IDs for every library activity.
    fn activity_search_index(state: &Session) -> AppResult<Vec<ActivitySearchEntry>> {
        Ok(state.lib.activity_search_index()?)
    }

}
