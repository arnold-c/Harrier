//! Equipment, its dated rules, and activities' equipment; see
//! `harrier_service::equipment`. Changes nudge the bike maintenance link,
//! which sends them at once unless it batches.

use harrier_core::{ActivityId, Equipment, EquipmentId, EquipmentRule, Sport};
use harrier_service::equipment::EquipmentRuleValues;
use harrier_store::equipment::{EquipmentInput, RuleInput};

use crate::{AppResult, Session};

commands! {
    /// The athlete's equipment, by name.
    fn list_equipment(state: &Session) -> AppResult<Vec<Equipment>> {
        Ok(state.lib.equipment()?)
    }

    /// Adds an item, unless one of the same name starts within a month.
    fn create_equipment(state: &Session, equipment: EquipmentInput) -> AppResult<Equipment> {
        let created = state.lib.create_equipment(&equipment)?;
        state.equipment_changed();
        Ok(created)
    }

    /// Changes an item; activities outside its new dates lose it.
    fn update_equipment(state: &Session, id: EquipmentId, equipment: EquipmentInput) -> AppResult<Equipment> {
        let updated = state.lib.update_equipment(id, &equipment)?;
        state.equipment_changed();
        Ok(updated)
    }

    /// Deletes an item; its activities lose it here only.
    fn delete_equipment(state: &Session, id: EquipmentId) -> AppResult<()> {
        Ok(state.lib.delete_equipment(id)?)
    }

    fn equipment_rules(state: &Session, equipment: EquipmentId) -> AppResult<Vec<EquipmentRule>> {
        Ok(state.lib.equipment_rules(equipment)?)
    }

    fn create_equipment_rule(state: &Session, equipment: EquipmentId, rule: RuleInput) -> AppResult<EquipmentRule> {
        Ok(state.lib.create_equipment_rule(equipment, &rule)?)
    }

    fn update_equipment_rule(state: &Session, id: i64, rule: RuleInput) -> AppResult<EquipmentRule> {
        Ok(state.lib.update_equipment_rule(id, &rule)?)
    }

    fn delete_equipment_rule(state: &Session, id: i64) -> AppResult<()> {
        Ok(state.lib.delete_equipment_rule(id)?)
    }

    /// The devices and sub-sports a sport's activities record, for rules.
    fn equipment_rule_values(state: &Session, sport: Sport) -> AppResult<EquipmentRuleValues> {
        Ok(state.lib.equipment_rule_values(sport)?)
    }

    /// Fills activities' empty equipment slots with the items their rules
    /// choose. Returns how many activities were given any.
    fn apply_equipment_rules(state: &Session) -> AppResult<u32> {
        let assigned = state.lib.apply_equipment_rules(None)?.len();
        if assigned > 0 {
            state.equipment_changed();
        }
        Ok(assigned as u32)
    }

    /// Puts an item in the `category` slot of activities (clears it with
    /// `null`): one of their sport, in use that day.
    fn set_activity_equipment(
        state: &Session,
        ids: Vec<ActivityId>,
        category: String,
        equipment: Option<EquipmentId>,
    ) -> AppResult<()> {
        state.lib.set_activity_equipment(&ids, &category, equipment)?;
        state.equipment_changed();
        Ok(())
    }

    /// Keeps an item from bike maintenance.
    fn accept_equipment(state: &Session, id: EquipmentId) -> AppResult<()> {
        Ok(state.lib.accept_equipment(id)?)
    }

    /// Takes an item from bike maintenance as one of the athlete's own, not
    /// yet linked, which gets its activities.
    fn merge_equipment(state: &Session, id: EquipmentId, into: EquipmentId) -> AppResult<()> {
        state.lib.merge_equipment(id, into)?;
        state.sync_bike_link_now();
        Ok(())
    }

    /// Deletes an item from bike maintenance, not to be created again.
    fn dismiss_equipment(state: &Session, id: EquipmentId) -> AppResult<()> {
        Ok(state.lib.dismiss_equipment(id)?)
    }
}
