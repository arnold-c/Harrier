//! Equipment: the athlete's list (Settings → Equipment), each item for a
//! sport and of a category, with no two the same; dated rules that give
//! activities their equipment as they enter the library; and each
//! activity's equipment, one item per category
//! (docs/adr/0003-equipment.md, docs/adr/0002-bike-maintenance-link.md).

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};
use harrier_core::equipment::{DUPLICATE_EQUIPMENT_DAYS, tidy_category};
use harrier_core::{
    Activity, ActivityId, Equipment, EquipmentId, EquipmentRule, EquipmentSetBy, RuleKind, Sport,
};
use harrier_store::equipment::{self, EquipmentInput, RuleInput};
use harrier_store::{Connection, rusqlite};
use harrier_store::{activities, bike_link};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use specta::Type;

use crate::{Library, Result, ServiceError};

/// The devices and sub-sports a sport's activities record, for choosing
/// what a rule claims.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct EquipmentRuleValues {
    pub devices: Vec<String>,
    pub sub_sports: Vec<String>,
}

/// The equipment `rules` give `activity`, per category: the item whose
/// rules claim it by the most kinds (a device and a sub-sport beat either
/// alone), when no other item of that category claims it as strongly and
/// it fits the activity (its sport, in use that day).
pub fn rule_equipment(
    rules: &[EquipmentRule],
    items: &[Equipment],
    activity: &Activity,
) -> Vec<(String, EquipmentId)> {
    type Claims = BTreeMap<EquipmentId, BTreeSet<RuleKind>>;
    let mut by_category: BTreeMap<&str, Claims> = BTreeMap::new();
    for rule in rules.iter().filter(|r| r.matches(activity)) {
        let Some(item) = items
            .iter()
            .find(|i| i.id == rule.equipment_id && i.fits(activity))
        else {
            continue;
        };
        by_category
            .entry(&item.category)
            .or_default()
            .entry(item.id)
            .or_default()
            .insert(rule.kind);
    }
    by_category
        .into_iter()
        .filter_map(|(category, claims)| {
            let strongest = claims.values().map(BTreeSet::len).max()?;
            let mut best = claims.into_iter().filter(|(_, k)| k.len() == strongest);
            let (item, _) = best.next()?;
            best.next().is_none().then(|| (category.to_string(), item))
        })
        .collect()
}

/// A new link ID, unique enough to name an item in both apps.
fn new_link_id(athlete: i64, name: &str, now: DateTime<Utc>) -> String {
    let seed = format!(
        "{athlete}\0{name}\0{}\0{}",
        now.timestamp_nanos_opt().unwrap_or_default(),
        std::process::id()
    );
    hex::encode(&Sha256::digest(seed.as_bytes())[..12])
}

/// Refuses an item like `input` starting at `start` when another of the
/// athlete's (other than `except`), of the same sport and category, has
/// the same name and starts within a month.
fn refuse_duplicate(
    conn: &Connection,
    athlete: i64,
    input: &EquipmentInput,
    start: DateTime<Utc>,
    except: Option<EquipmentId>,
) -> Result<()> {
    match equipment::list(conn, athlete)?.into_iter().find(|e| {
        Some(e.id) != except
            && e.sport == input.sport
            && e.category == input.category
            && e.duplicated_by(&input.name, start)
    }) {
        Some(existing) => Err(ServiceError::Invalid(format!(
            "an item named “{}” starting within {DUPLICATE_EQUIPMENT_DAYS} days of this one already exists",
            existing.name
        ))),
        None => Ok(()),
    }
}

/// Takes an item out of activities from outside the dates it was in use,
/// as changing its purchase or retiring it does.
pub(crate) fn unassign_outside(
    conn: &Connection,
    item: &Equipment,
    now: DateTime<Utc>,
) -> Result<()> {
    for id in equipment::activities_with(conn, item.id)? {
        let activity = activities::get(conn, id)?;
        if !item.active_at(activity.fields.start_utc) {
            equipment::set_slot(
                conn,
                id,
                &item.category,
                None,
                EquipmentSetBy::User,
                now,
                false,
            )?;
        }
    }
    Ok(())
}

impl Library {
    /// The athlete's equipment, by name.
    pub fn equipment(&self) -> Result<Vec<Equipment>> {
        Ok(equipment::list(&self.conn(), self.athlete())?)
    }

    /// The athlete's item `id`.
    pub fn equipment_item(&self, id: EquipmentId) -> Result<Equipment> {
        let item = equipment::get(&self.conn(), id)?;
        if item.athlete_id != self.athlete() {
            return Err(ServiceError::Invalid(format!(
                "equipment {id} is not this athlete's"
            )));
        }
        Ok(item)
    }

    /// Adds an item, unless it would duplicate another.
    pub fn create_equipment(&self, input: &EquipmentInput) -> Result<Equipment> {
        let input = input.tidy()?;
        let now = Utc::now();
        let conn = self.conn();
        refuse_duplicate(
            &conn,
            self.athlete(),
            &input,
            input.purchased_at.unwrap_or(now),
            None,
        )?;
        let link_id = new_link_id(self.athlete(), &input.name, now);
        let id = equipment::insert(&conn, self.athlete(), &input, &link_id, false, now, now)?;
        Ok(equipment::get(&conn, id)?)
    }

    /// Changes an item's details, unless it would then duplicate another,
    /// or a new category clashes with an activity's other equipment.
    /// Activities outside its new dates lose it.
    pub fn update_equipment(&self, id: EquipmentId, input: &EquipmentInput) -> Result<Equipment> {
        let current = self.equipment_item(id)?;
        let input = input.tidy()?;
        let now = Utc::now();
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        refuse_duplicate(
            &tx,
            self.athlete(),
            &input,
            input.purchased_at.unwrap_or(current.created_at),
            Some(id),
        )?;
        if input.category != current.category {
            let clashes = equipment::category_clashes(&tx, id, &input.category)?;
            if clashes > 0 {
                return Err(ServiceError::Invalid(format!(
                    "{clashes} {} with {} already {} other {}",
                    if clashes == 1 {
                        "activity"
                    } else {
                        "activities"
                    },
                    current.name,
                    if clashes == 1 { "has" } else { "have" },
                    input.category
                )));
            }
            equipment::move_to_category(&tx, id, &input.category)?;
        }
        equipment::update(&tx, id, &input, now)?;
        let item = equipment::get(&tx, id)?;
        unassign_outside(&tx, &item, now)?;
        tx.commit()?;
        Ok(item)
    }

    /// Deletes an item; its activities lose it here without telling bike
    /// maintenance, and the link does not bring it back.
    pub fn delete_equipment(&self, id: EquipmentId) -> Result<()> {
        let item = self.equipment_item(id)?;
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        if item.is_bike() {
            for ride in equipment::activities_with(&tx, id)? {
                bike_link::forget_agreement(&tx, ride)?;
            }
        }
        bike_link::dismiss(&tx, &item.link_id, Utc::now())?;
        equipment::delete(&tx, id)?;
        tx.commit()?;
        Ok(())
    }

    pub fn equipment_rules(&self, item: EquipmentId) -> Result<Vec<EquipmentRule>> {
        self.equipment_item(item)?;
        Ok(equipment::rules(&self.conn(), item)?)
    }

    pub fn create_equipment_rule(
        &self,
        item: EquipmentId,
        input: &RuleInput,
    ) -> Result<EquipmentRule> {
        self.equipment_item(item)?;
        Ok(equipment::insert_rule(
            &self.conn(),
            item,
            input,
            Utc::now(),
        )?)
    }

    /// Changes a rule, such as ending it when a season ends.
    pub fn update_equipment_rule(&self, id: i64, input: &RuleInput) -> Result<EquipmentRule> {
        let rule = equipment::rule(&self.conn(), id)?;
        self.equipment_item(rule.equipment_id)?;
        Ok(equipment::update_rule(&self.conn(), id, input)?)
    }

    pub fn delete_equipment_rule(&self, id: i64) -> Result<()> {
        let rule = equipment::rule(&self.conn(), id)?;
        self.equipment_item(rule.equipment_id)?;
        Ok(equipment::delete_rule(&self.conn(), id)?)
    }

    /// The devices and sub-sports the athlete's activities of `sport`
    /// record.
    pub fn equipment_rule_values(&self, sport: Sport) -> Result<EquipmentRuleValues> {
        let (devices, sub_sports) = equipment::rule_values(&self.conn(), self.athlete(), sport)?;
        Ok(EquipmentRuleValues {
            devices,
            sub_sports,
        })
    }

    /// Puts `item` in the `category` slot of activities (clears it with
    /// `None`), as the athlete chose. Refuses an item of another category,
    /// or one that does not fit an activity: of another sport, or not in
    /// use that day.
    pub fn set_activity_equipment(
        &self,
        ids: &[ActivityId],
        category: &str,
        item: Option<EquipmentId>,
    ) -> Result<()> {
        let category = tidy_category(category);
        let item = item.map(|id| self.equipment_item(id)).transpose()?;
        if let Some(item) = item.as_ref().filter(|i| i.category != category) {
            return Err(ServiceError::Invalid(format!(
                "{} is {}, not {category}",
                item.name, item.category
            )));
        }
        let now = Utc::now();
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        for id in ids {
            let activity = activities::get(&tx, *id)?;
            if let Some(item) = item.as_ref().filter(|i| !i.fits(&activity)) {
                return Err(ServiceError::Invalid(
                    if item.sport != activity.fields.sport {
                        format!("{} is for {} activities", item.name, item.sport.as_str())
                    } else {
                        format!("{} was not in use on {}", item.name, activity.local_date())
                    },
                ));
            }
            equipment::set_slot(
                &tx,
                *id,
                &category,
                item.as_ref().map(|i| i.id),
                EquipmentSetBy::User,
                now,
                false,
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Fills the empty slots of library activities (every one of a sport
    /// with rules, or only those in `only`) with the equipment their rules
    /// choose, and returns the activities given any.
    pub fn apply_equipment_rules(&self, only: Option<&[ActivityId]>) -> Result<Vec<ActivityId>> {
        let conn = self.conn();
        let rules = equipment::all_rules(&conn, self.athlete())?;
        if rules.is_empty() {
            return Ok(Vec::new());
        }
        let items = equipment::list(&conn, self.athlete())?;
        let sports: BTreeSet<&str> = items
            .iter()
            .filter(|i| rules.iter().any(|r| r.equipment_id == i.id))
            .map(|i| i.sport.as_str())
            .collect();
        let candidates: Vec<ActivityId> = match only {
            Some(ids) => ids.to_vec(),
            None => conn
                .prepare("SELECT id, sport FROM activity WHERE athlete_id = ?1 AND staged = 0")?
                .query_map([self.athlete()], |r| {
                    Ok((r.get::<_, ActivityId>(0)?, r.get::<_, String>(1)?))
                })?
                .filter_map(|row| match row {
                    Ok((id, sport)) => sports.contains(sport.as_str()).then_some(Ok(id)),
                    Err(e) => Some(Err(e)),
                })
                .collect::<rusqlite::Result<_>>()?,
        };
        let now = Utc::now();
        let tx = conn.unchecked_transaction()?;
        let mut assigned = Vec::new();
        for id in candidates {
            if activities::stage(&tx, id)? != activities::Stage::Library {
                continue;
            }
            let activity = activities::get(&tx, id)?;
            let mut given = false;
            for (category, item) in rule_equipment(&rules, &items, &activity) {
                given |= equipment::set_slot(
                    &tx,
                    id,
                    &category,
                    Some(item),
                    EquipmentSetBy::Rule,
                    now,
                    true,
                )?;
            }
            if given {
                assigned.push(id);
            }
        }
        tx.commit()?;
        Ok(assigned)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use harrier_core::{BIKE_CATEGORY, NewActivity, SourceFormat};

    fn sample(start: DateTime<Utc>, sport: Sport) -> NewActivity {
        NewActivity {
            athlete_id: 1,
            start_utc: start,
            tz_offset_s: 0,
            sport,
            sub_sport: None,
            custom_sport: None,
            name: "Ride".into(),
            duration_s: 3600.0,
            moving_s: 3600.0,
            distance_m: Some(30_000.0),
            ascent_m: None,
            device: None,
            format: SourceFormat::Fit,
            file_hash: None,
            source_path: None,
            rpe: None,
            weight_kg: None,
            workout_zone: None,
            workout_code: None,
            keywords: Vec::new(),
            places: Vec::new(),
            notes_md: String::new(),
            manual: false,
            is_test: false,
            edited_fields: Vec::new(),
        }
    }

    fn at(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }

    fn library() -> (tempfile::TempDir, Library) {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        (dir, lib)
    }

    fn bike(name: &str, bought: Option<&str>) -> EquipmentInput {
        EquipmentInput {
            name: name.into(),
            equipment_type: "mountain".into(),
            purchased_at: bought.map(at),
            ..EquipmentInput::default()
        }
    }

    fn ski_item(name: &str, category: &str) -> EquipmentInput {
        EquipmentInput {
            name: name.into(),
            sport: Sport::Ski,
            category: category.into(),
            ..EquipmentInput::default()
        }
    }

    /// An activity stored in the library.
    fn stored(
        lib: &Library,
        sport: Sport,
        hash: &str,
        start: &str,
        sub_sport: &str,
        device: &str,
    ) -> ActivityId {
        let mut a = sample(at(start), sport);
        a.file_hash = Some(hash.into());
        a.sub_sport = Some(sub_sport.into());
        a.device = Some(device.into());
        activities::insert(&lib.conn(), &a).unwrap()
    }

    /// A bike ride stored in the library.
    fn ride(lib: &Library, hash: &str, start: &str, sub_sport: &str, device: &str) -> ActivityId {
        stored(lib, Sport::Bike, hash, start, sub_sport, device)
    }

    fn rule(kind: RuleKind, value: &str, from: Option<&str>, until: Option<&str>) -> RuleInput {
        RuleInput {
            kind,
            value: value.into(),
            valid_from: from.map(at),
            valid_until: until.map(at),
        }
    }

    #[test]
    fn items_with_the_same_name_starting_within_a_month_are_refused() {
        let (_dir, lib) = library();
        let druid = lib
            .create_equipment(&bike("Druid", Some("2025-03-01T00:00:00Z")))
            .unwrap();
        assert!(
            lib.create_equipment(&bike(" druid", Some("2025-03-20T00:00:00Z")))
                .is_err()
        );
        let later = lib
            .create_equipment(&bike("Druid", Some("2025-05-01T00:00:00Z")))
            .unwrap();
        // Renaming onto another is refused; keeping its own name is not.
        let paddy = lib
            .create_equipment(&bike("Paddy", Some("2025-03-05T00:00:00Z")))
            .unwrap();
        assert!(
            lib.update_equipment(paddy.id, &bike("DRUID", Some("2025-03-05T00:00:00Z")))
                .is_err()
        );
        lib.update_equipment(paddy.id, &bike("Paddy", Some("2025-03-06T00:00:00Z")))
            .unwrap();
        // Other sports and categories may share a name.
        lib.create_equipment(&EquipmentInput {
            purchased_at: Some(at("2025-03-01T00:00:00Z")),
            ..ski_item("Druid", "skis")
        })
        .unwrap();
        assert_ne!(druid.link_id, later.link_id);
        assert_eq!(lib.equipment().unwrap().len(), 4);
    }

    #[test]
    fn rides_get_a_bike_by_hand_or_by_rule_within_its_dates() {
        let (_dir, lib) = library();
        let trainer = lib
            .create_equipment(&bike("Trainer", Some("2024-01-01T00:00:00Z")))
            .unwrap();
        let druid = lib
            .create_equipment(&bike("Druid", Some("2025-03-01T00:00:00Z")))
            .unwrap();
        lib.create_equipment_rule(
            trainer.id,
            &rule(
                RuleKind::SubSport,
                "indoor_cycling",
                Some("2025-11-01T00:00:00Z"),
                None,
            ),
        )
        .unwrap();
        lib.create_equipment_rule(druid.id, &rule(RuleKind::Device, "Edge 840", None, None))
            .unwrap();
        let indoor = ride(&lib, "a", "2025-12-01T07:00:00Z", "indoor_cycling", "fr945");
        let trail = ride(&lib, "b", "2025-12-02T07:00:00Z", "mountain", "Edge 840");
        let before = ride(&lib, "c", "2025-01-02T07:00:00Z", "mountain", "Edge 840");
        let claimed_twice = ride(
            &lib,
            "d",
            "2025-12-03T07:00:00Z",
            "indoor_cycling",
            "Edge 840",
        );
        let run = stored(
            &lib,
            Sport::Run,
            "e",
            "2025-12-04T07:00:00Z",
            "road",
            "Edge 840",
        );

        let mut assigned = lib.apply_equipment_rules(None).unwrap();
        assigned.sort();
        assert_eq!(assigned, vec![indoor, trail]);
        let equipment_of = |id| lib.activity(id).unwrap().equipment_ids;
        assert_eq!(equipment_of(indoor), vec![trainer.id]);
        assert_eq!(equipment_of(trail), vec![druid.id]);
        assert!(
            equipment_of(before).is_empty(),
            "the Druid was not bought yet"
        );
        assert!(
            equipment_of(claimed_twice).is_empty(),
            "two bikes claim it equally"
        );
        assert!(equipment_of(run).is_empty(), "bikes are for bike rides");

        // By hand, within the bike's dates and for bike rides.
        assert!(
            lib.set_activity_equipment(&[before], BIKE_CATEGORY, Some(druid.id))
                .is_err()
        );
        assert!(
            lib.set_activity_equipment(&[run], BIKE_CATEGORY, Some(druid.id))
                .is_err()
        );
        assert!(
            lib.set_activity_equipment(&[trail], "skis", Some(druid.id))
                .is_err()
        );
        lib.set_activity_equipment(&[claimed_twice], BIKE_CATEGORY, Some(druid.id))
            .unwrap();
        assert_eq!(equipment_of(claimed_twice), vec![druid.id]);
        let values = lib.equipment_rule_values(Sport::Bike).unwrap();
        assert_eq!(values.devices, ["Edge 840", "fr945"]);
        assert_eq!(
            lib.equipment_rule_values(Sport::Run).unwrap().sub_sports,
            ["road"]
        );

        // Retiring an item unassigns its later activities; deleting it, all.
        lib.update_equipment(
            druid.id,
            &EquipmentInput {
                retired_at: Some(at("2025-12-02T12:00:00Z")),
                ..bike("Druid", Some("2025-03-01T00:00:00Z"))
            },
        )
        .unwrap();
        assert_eq!(equipment_of(trail), vec![druid.id]);
        assert!(equipment_of(claimed_twice).is_empty());
        lib.delete_equipment(trainer.id).unwrap();
        assert!(equipment_of(indoor).is_empty());
        assert!(lib.equipment_rules(trainer.id).is_err());
    }

    #[test]
    fn activities_get_an_item_of_each_category() {
        let (_dir, lib) = library();
        let skis = lib.create_equipment(&ski_item("Fischer", "skis")).unwrap();
        let boots = lib.create_equipment(&ski_item("Alpina", "boots")).unwrap();
        let rental = lib.create_equipment(&ski_item("Rental", "boots")).unwrap();
        for item in [&skis, &boots] {
            lib.create_equipment_rule(item.id, &rule(RuleKind::SubSport, "skate", None, None))
                .unwrap();
        }
        let ski = stored(
            &lib,
            Sport::Ski,
            "a",
            "2026-01-10T09:00:00Z",
            "skate",
            "fr965",
        );
        assert_eq!(lib.apply_equipment_rules(None).unwrap(), vec![ski]);
        let mut held = lib.activity(ski).unwrap().equipment_ids;
        held.sort();
        assert_eq!(held, vec![skis.id, boots.id]);

        // Another pair of boots replaces the first; clearing them keeps the skis.
        lib.set_activity_equipment(&[ski], "boots", Some(rental.id))
            .unwrap();
        let mut held = lib.activity(ski).unwrap().equipment_ids;
        held.sort();
        assert_eq!(held, vec![skis.id, rental.id]);
        assert!(
            lib.apply_equipment_rules(None).unwrap().is_empty(),
            "slots are full"
        );
        lib.set_activity_equipment(&[ski], "boots", None).unwrap();
        assert_eq!(lib.activity(ski).unwrap().equipment_ids, vec![skis.id]);

        // Boots cannot become skis on an activity with skis.
        lib.set_activity_equipment(&[ski], "boots", Some(rental.id))
            .unwrap();
        assert!(
            lib.update_equipment(rental.id, &ski_item("Rental", "skis"))
                .is_err()
        );
        lib.update_equipment(rental.id, &ski_item("Rental", "Ski boots"))
            .unwrap();
        assert_eq!(
            harrier_store::equipment::slot(&lib.conn(), ski, "ski boots")
                .unwrap()
                .equipment_id,
            Some(rental.id)
        );
    }

    #[test]
    fn rides_accepted_from_review_get_their_bike_by_rule() {
        let (_dir, lib) = library();
        let trainer = lib.create_equipment(&bike("Trainer", None)).unwrap();
        lib.create_equipment_rule(
            trainer.id,
            &rule(RuleKind::SubSport, "indoor_cycling", None, None),
        )
        .unwrap();
        let staged = ride(&lib, "a", "2026-02-01T07:00:00Z", "indoor_cycling", "fr945");
        activities::set_stage(&lib.conn(), staged, activities::Stage::Review).unwrap();
        assert!(
            lib.apply_equipment_rules(None).unwrap().is_empty(),
            "not in the library yet"
        );
        lib.accept_staged(&[staged]).unwrap();
        assert_eq!(
            lib.activity(staged).unwrap().equipment_ids,
            vec![trainer.id]
        );
    }
}
