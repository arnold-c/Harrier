//! Bikes, their dated rules, activities' bikes, and the bike maintenance
//! link; see `harrier_service::bikes` and `harrier_service::bike_link`.
//! Changes nudge the link, which sends them at once unless it batches.

use harrier_core::{ActivityId, Bike, BikeId, BikeRule};
use harrier_service::bike_link::{BikeConflict, BikeLinkOptions, BikeLinkStatus, HttpLink, Keep};
use harrier_service::bikes::BikeRuleValues;
use harrier_store::bikes::{BikeInput, RuleInput};

use crate::{AppResult, Host};

commands! {
    /// The athlete's bikes, by name.
    fn list_bikes(state: &Host) -> AppResult<Vec<Bike>> {
        Ok(state.lib.bikes()?)
    }

    /// Adds a bike, unless one of the same name starts within a month.
    fn create_bike(state: &Host, bike: BikeInput) -> AppResult<Bike> {
        let created = state.lib.create_bike(&bike)?;
        state.bike_changed();
        Ok(created)
    }

    /// Changes a bike; activities outside its new dates lose it.
    fn update_bike(state: &Host, id: BikeId, bike: BikeInput) -> AppResult<Bike> {
        let updated = state.lib.update_bike(id, &bike)?;
        state.bike_changed();
        Ok(updated)
    }

    /// Deletes a bike; its activities lose it here only.
    fn delete_bike(state: &Host, id: BikeId) -> AppResult<()> {
        Ok(state.lib.delete_bike(id)?)
    }

    fn bike_rules(state: &Host, bike: BikeId) -> AppResult<Vec<BikeRule>> {
        Ok(state.lib.bike_rules(bike)?)
    }

    fn create_bike_rule(state: &Host, bike: BikeId, rule: RuleInput) -> AppResult<BikeRule> {
        Ok(state.lib.create_bike_rule(bike, &rule)?)
    }

    fn update_bike_rule(state: &Host, id: i64, rule: RuleInput) -> AppResult<BikeRule> {
        Ok(state.lib.update_bike_rule(id, &rule)?)
    }

    fn delete_bike_rule(state: &Host, id: i64) -> AppResult<()> {
        Ok(state.lib.delete_bike_rule(id)?)
    }

    /// The devices and sub-sports bike rides record, for rules.
    fn bike_rule_values(state: &Host) -> AppResult<BikeRuleValues> {
        Ok(state.lib.bike_rule_values()?)
    }

    /// Gives unassigned bike rides the bike their rules choose. Returns how
    /// many were assigned.
    fn apply_bike_rules(state: &Host) -> AppResult<u32> {
        let assigned = state.lib.apply_bike_rules(None)?.len();
        if assigned > 0 {
            state.bike_changed();
        }
        Ok(assigned as u32)
    }

    /// Sets the bike of activities (none with `null`), within its dates.
    fn set_activity_bike(state: &Host, ids: Vec<ActivityId>, bike: Option<BikeId>) -> AppResult<()> {
        state.lib.set_activity_bike(&ids, bike)?;
        state.bike_changed();
        Ok(())
    }

    /// The bike maintenance link: its options (without the token), both
    /// directions, and how the last sync went.
    fn bike_link_status(state: &Host) -> AppResult<BikeLinkStatus> {
        Ok(state.lib.bike_link_status()?)
    }

    /// Saves the link's options (a blank token keeps the kept one) and
    /// syncs soon.
    fn bike_link_set(state: &Host, link: BikeLinkOptions) -> AppResult<BikeLinkStatus> {
        state.lib.set_bike_link_options(&link)?;
        state.sync_bike_link_now();
        Ok(state.lib.bike_link_status()?)
    }

    /// Syncs the link now, waiting for it, and reports how it went (an
    /// error is also kept in the status).
    fn bike_link_sync(state: &Host) -> AppResult<BikeLinkStatus> {
        state.lib.sync_bike_link(&HttpLink::default())?;
        Ok(state.lib.bike_link_status()?)
    }

    /// Activities whose bike differs from bike maintenance's.
    fn bike_conflicts(state: &Host) -> AppResult<Vec<BikeConflict>> {
        Ok(state.lib.bike_conflicts()?)
    }

    /// Keeps one app's bike for an activity in conflict.
    fn resolve_bike_conflict(state: &Host, activity: ActivityId, keep: Keep) -> AppResult<()> {
        state.lib.resolve_bike_conflict(activity, keep)?;
        state.sync_bike_link_now();
        Ok(())
    }

    /// Accepts (keeping bike maintenance's bikes) or declines every proposal
    /// from bike maintenance. Returns how many.
    fn resolve_bike_proposals(state: &Host, keep: Keep) -> AppResult<u32> {
        let resolved = state.lib.resolve_bike_proposals(keep)?;
        state.sync_bike_link_now();
        Ok(resolved as u32)
    }

    /// Keeps a bike from bike maintenance.
    fn accept_bike(state: &Host, id: BikeId) -> AppResult<()> {
        Ok(state.lib.accept_bike(id)?)
    }

    /// Takes a bike from bike maintenance as one of the rider's own, not yet
    /// linked, which gets its activities.
    fn merge_bike(state: &Host, id: BikeId, into: BikeId) -> AppResult<()> {
        state.lib.merge_bike(id, into)?;
        state.sync_bike_link_now();
        Ok(())
    }

    /// Deletes a bike from bike maintenance, not to be created again.
    fn dismiss_bike(state: &Host, id: BikeId) -> AppResult<()> {
        Ok(state.lib.dismiss_bike(id)?)
    }
}
