//! Routes and segments.

use harrier_core::{ActivityId, Sport};
use harrier_geo::Route;
use harrier_service::jobs::Job;
use harrier_service::segments::{RouteCandidate, SegmentInfo};
use harrier_store::segments::{RouteSegmentLink, SegmentEffort};
use serde::Serialize;
use specta::Type;

use crate::{AppResult, Session};

#[derive(Debug, Clone, Serialize, Type)]
pub struct CreatedSegment {
    pub segment: SegmentInfo,
    /// The background job matching it against history.
    pub job: u32,
}

commands! {
    fn get_route(state: &Session, id: ActivityId, tolerance_m: f64) -> AppResult<Route> {
        Ok(state.lib.route(id, tolerance_m)?)
    }

    fn segments_list(state: &Session) -> AppResult<Vec<SegmentInfo>> {
        Ok(state.lib.segments()?)
    }

    fn segments_create(
        state: &Session,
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
    fn segments_create_route(
        state: &Session,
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

    fn segments_rename(state: &Session, id: i64, name: String) -> AppResult<()> {
        Ok(state.lib.rename_segment(id, &name)?)
    }

    fn segments_delete(state: &Session, id: i64) -> AppResult<()> {
        Ok(state.lib.delete_segment(id)?)
    }

    fn segments_efforts(state: &Session, id: i64) -> AppResult<Vec<SegmentEffort>> {
        Ok(state.lib.segment_efforts(id)?)
    }

    fn segments_rematch(state: &Session, id: i64) -> AppResult<u32> {
        Ok(state.jobs.submit(Job::RematchSegment { segment: id }) as u32)
    }

    /// Confirms an imported segment (optionally changing its sport, which rematches
    /// its efforts against activities of the chosen sport).
    fn segments_confirm(
        state: &Session,
        id: i64,
        sport: Option<Sport>,
    ) -> AppResult<SegmentInfo> {
        Ok(state.lib.confirm_segment(id, sport)?)
    }

    /// Changes a segment's sport and rematches its efforts.
    fn segments_set_sport(
        state: &Session,
        id: i64,
        sport: Sport,
    ) -> AppResult<SegmentInfo> {
        Ok(state.lib.set_segment_sport(id, sport)?)
    }

    /// Updates a segment's explicit sub-sport link (`None` clears it).
    fn segments_set_sub_sport(
        state: &Session,
        id: i64,
        sub_sport: Option<String>,
    ) -> AppResult<SegmentInfo> {
        Ok(state.lib.set_segment_sub_sport(id, sub_sport)?)
    }

    /// Permanently skips (or un-skips) full-route segment proposals for an activity.
    fn segments_skip_route_proposal(
        state: &Session,
        activity: ActivityId,
        skipped: bool,
    ) -> AppResult<()> {
        Ok(state.lib.set_route_proposal_skipped(activity, skipped)?)
    }

    /// Scans unrouted GPS activities and proposes clustered full-route candidates.
    fn segments_discover_routes(
        state: &Session,
        max_candidates: u32,
    ) -> AppResult<Vec<RouteCandidate>> {
        Ok(state
            .lib
            .discover_route_candidates(max_candidates as usize)?)
    }

    /// The partial segments ridden inside a route's efforts, in order along it.
    fn segments_route_segments(
        state: &Session,
        id: i64,
    ) -> AppResult<Vec<RouteSegmentLink>> {
        Ok(state.lib.route_segments(id)?)
    }

    /// Activity IDs that match at least one unconfirmed segment.
    fn segments_unconfirmed_activities(state: &Session) -> AppResult<Vec<ActivityId>> {
        Ok(state.lib.unconfirmed_segment_activities()?)
    }
}
