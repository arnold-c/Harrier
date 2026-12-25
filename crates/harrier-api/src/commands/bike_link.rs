//! The bike maintenance link; see `harrier_service::bike_link`.

use harrier_core::ActivityId;
use harrier_service::bike_link::{BikeConflict, BikeLinkOptions, BikeLinkStatus, HttpLink, Keep};

use crate::{AppResult, Session};

commands! {
    /// The bike maintenance link: its options (without the token), both
    /// directions, and how the last sync went.
    fn bike_link_status(state: &Session) -> AppResult<BikeLinkStatus> {
        Ok(state.lib.bike_link_status()?)
    }

    /// Saves the link's options (a blank token keeps the kept one) and
    /// syncs soon.
    fn bike_link_set(state: &Session, link: BikeLinkOptions) -> AppResult<BikeLinkStatus> {
        state.lib.set_bike_link_options(&link)?;
        state.sync_bike_link_now();
        Ok(state.lib.bike_link_status()?)
    }

    /// Syncs the link now, waiting for it, and reports how it went (an
    /// error is also kept in the status).
    fn bike_link_sync(state: &Session) -> AppResult<BikeLinkStatus> {
        state.lib.sync_bike_link(&HttpLink::default())?;
        Ok(state.lib.bike_link_status()?)
    }

    /// Activities whose bike differs from bike maintenance's.
    fn bike_conflicts(state: &Session) -> AppResult<Vec<BikeConflict>> {
        Ok(state.lib.bike_conflicts()?)
    }

    /// Keeps one app's bike for an activity in conflict.
    fn resolve_bike_conflict(state: &Session, activity: ActivityId, keep: Keep) -> AppResult<()> {
        state.lib.resolve_bike_conflict(activity, keep)?;
        state.sync_bike_link_now();
        Ok(())
    }

    /// Accepts (keeping bike maintenance's bikes) or declines every proposal
    /// from bike maintenance. Returns how many.
    fn resolve_bike_proposals(state: &Session, keep: Keep) -> AppResult<u32> {
        let resolved = state.lib.resolve_bike_proposals(keep)?;
        state.sync_bike_link_now();
        Ok(resolved as u32)
    }
}
