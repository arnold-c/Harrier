//! Equipment: the athlete's list (Settings → Equipment), with no two the
//! same, dated rules that give bike rides their bike as they enter the
//! library, and the bike each ride was ridden on
//! (docs/adr/0003-equipment.md, docs/adr/0002-bike-maintenance-link.md).

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};
use harrier_core::equipment::DUPLICATE_EQUIPMENT_DAYS;
use harrier_core::{
    Activity, ActivityId, Equipment, EquipmentId, EquipmentRule, EquipmentSetBy, RuleKind,
};
use harrier_store::equipment::{self, EquipmentInput, RuleInput};
use harrier_store::{Connection, rusqlite};
use harrier_store::{activities, bike_link};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use specta::Type;

use crate::{Library, Result, ServiceError};

/// The devices and sub-sports bike rides record, for choosing what a rule
/// claims.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct EquipmentRuleValues {
    pub devices: Vec<String>,
    pub sub_sports: Vec<String>,
}

/// The bike `rules` give `activity`: the one whose rules claim it by the
/// most kinds (a device and a sub-sport beat either alone), when no other
/// claims it as strongly and it was ridden then.
pub fn rule_equipment<'a>(
    rules: &'a [EquipmentRule],
    bikes: &[Equipment],
    activity: &Activity,
) -> Option<(EquipmentId, Vec<&'a EquipmentRule>)> {
    let at = activity.fields.start_utc;
    let active = |id: EquipmentId| bikes.iter().any(|b| b.id == id && b.active_at(at));
    let mut claims: BTreeMap<EquipmentId, (BTreeSet<RuleKind>, Vec<&EquipmentRule>)> =
        BTreeMap::new();
    for rule in rules
        .iter()
        .filter(|r| r.claims(activity) && active(r.equipment_id))
    {
        let entry = claims.entry(rule.equipment_id).or_default();
        entry.0.insert(rule.kind);
        entry.1.push(rule);
    }
    let strongest = claims.values().map(|(kinds, _)| kinds.len()).max()?;
    let mut best = claims
        .into_iter()
        .filter(|(_, (kinds, _))| kinds.len() == strongest);
    let (bike, (_, rules)) = best.next()?;
    best.next().is_none().then_some((bike, rules))
}

/// A new link ID, unique enough to name a bike in both apps.
fn new_link_id(athlete: i64, name: &str, now: DateTime<Utc>) -> String {
    let seed = format!(
        "{athlete}\0{name}\0{}\0{}",
        now.timestamp_nanos_opt().unwrap_or_default(),
        std::process::id()
    );
    hex::encode(&Sha256::digest(seed.as_bytes())[..12])
}

/// Refuses a bike named `name` starting at `start` when another bike of the
/// athlete's (other than `except`) has the same name and starts within a
/// month.
pub(crate) fn refuse_duplicate(
    conn: &Connection,
    athlete: i64,
    name: &str,
    start: DateTime<Utc>,
    except: Option<EquipmentId>,
) -> Result<()> {
    match equipment::list(conn, athlete)?
        .into_iter()
        .find(|b| Some(b.id) != except && b.duplicated_by(name, start))
    {
        Some(existing) => Err(ServiceError::Invalid(format!(
            "an item named “{}” starting within {DUPLICATE_EQUIPMENT_DAYS} days of this one already exists",
            existing.name
        ))),
        None => Ok(()),
    }
}

/// Unassigns a bike's rides from outside the dates it was ridden, as
/// changing its purchase or retiring it does.
pub(crate) fn unassign_outside(
    conn: &Connection,
    bike: &Equipment,
    now: DateTime<Utc>,
) -> Result<()> {
    let rides: Vec<(ActivityId, i64)> = conn
        .prepare("SELECT id, start_utc FROM activity WHERE bike_id = ?1")?
        .query_map([bike.id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, start) in rides {
        let at = DateTime::from_timestamp(start, 0).unwrap_or_default();
        if !bike.active_at(at) {
            equipment::set_activity_bike(conn, id, None, EquipmentSetBy::User, now, false)?;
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
        let bike = equipment::get(&self.conn(), id)?;
        if bike.athlete_id != self.athlete() {
            return Err(ServiceError::Invalid(format!(
                "equipment {id} is not this athlete's"
            )));
        }
        Ok(bike)
    }

    /// Adds a bike, unless it would duplicate another.
    pub fn create_equipment(&self, input: &EquipmentInput) -> Result<Equipment> {
        let input = input.tidy()?;
        let now = Utc::now();
        let conn = self.conn();
        refuse_duplicate(
            &conn,
            self.athlete(),
            &input.name,
            input.purchased_at.unwrap_or(now),
            None,
        )?;
        let link_id = new_link_id(self.athlete(), &input.name, now);
        let id = equipment::insert(&conn, self.athlete(), &input, &link_id, false, now, now)?;
        Ok(equipment::get(&conn, id)?)
    }

    /// Changes a bike's details, unless it would then duplicate another.
    /// Rides outside its new dates lose it.
    pub fn update_equipment(&self, id: EquipmentId, input: &EquipmentInput) -> Result<Equipment> {
        let current = self.equipment_item(id)?;
        let input = input.tidy()?;
        let now = Utc::now();
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        refuse_duplicate(
            &tx,
            self.athlete(),
            &input.name,
            input.purchased_at.unwrap_or(current.created_at),
            Some(id),
        )?;
        equipment::update(&tx, id, &input, now)?;
        let bike = equipment::get(&tx, id)?;
        unassign_outside(&tx, &bike, now)?;
        tx.commit()?;
        Ok(bike)
    }

    /// Deletes a bike; its rides lose it here without telling bike
    /// maintenance, and the link does not bring it back.
    pub fn delete_equipment(&self, id: EquipmentId) -> Result<()> {
        let bike = self.equipment_item(id)?;
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        let rides: Vec<ActivityId> = tx
            .prepare("SELECT id FROM activity WHERE bike_id = ?1")?
            .query_map([id], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for ride in rides {
            bike_link::forget_agreement(&tx, ride)?;
        }
        bike_link::dismiss(&tx, &bike.link_id, Utc::now())?;
        equipment::delete(&tx, id)?;
        tx.commit()?;
        Ok(())
    }

    pub fn equipment_rules(&self, bike: EquipmentId) -> Result<Vec<EquipmentRule>> {
        self.equipment_item(bike)?;
        Ok(equipment::rules(&self.conn(), bike)?)
    }

    pub fn create_equipment_rule(
        &self,
        bike: EquipmentId,
        input: &RuleInput,
    ) -> Result<EquipmentRule> {
        self.equipment_item(bike)?;
        Ok(equipment::insert_rule(
            &self.conn(),
            bike,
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

    /// The devices and sub-sports the athlete's bike rides record.
    pub fn equipment_rule_values(&self) -> Result<EquipmentRuleValues> {
        let (devices, sub_sports) = equipment::rule_values(&self.conn(), self.athlete())?;
        Ok(EquipmentRuleValues {
            devices,
            sub_sports,
        })
    }

    /// Sets the bike of activities (none with `None`), as the rider chose.
    /// Refuses a bike not ridden on an activity's day.
    pub fn set_activity_bike(&self, ids: &[ActivityId], bike: Option<EquipmentId>) -> Result<()> {
        let bike = bike.map(|id| self.equipment_item(id)).transpose()?;
        let now = Utc::now();
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        for id in ids {
            let activity = activities::get(&tx, *id)?;
            if let Some(bike) = &bike {
                if !bike.active_at(activity.fields.start_utc) {
                    return Err(ServiceError::Invalid(format!(
                        "{} was not ridden on {}",
                        bike.name,
                        activity.local_date()
                    )));
                }
            }
            equipment::set_activity_bike(
                &tx,
                *id,
                bike.as_ref().map(|b| b.id),
                EquipmentSetBy::User,
                now,
                false,
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Gives unassigned library bike rides (every one, or only those in
    /// `only`) the bike their rules choose, and returns those assigned.
    pub fn apply_equipment_rules(&self, only: Option<&[ActivityId]>) -> Result<Vec<ActivityId>> {
        let conn = self.conn();
        let rules = equipment::all_rules(&conn, self.athlete())?;
        if rules.is_empty() {
            return Ok(Vec::new());
        }
        let bikes = equipment::list(&conn, self.athlete())?;
        let unassigned: Vec<ActivityId> = conn
            .prepare(
                "SELECT id FROM activity
                 WHERE athlete_id = ?1 AND staged = 0 AND sport = 'bike' AND bike_id IS NULL",
            )?
            .query_map([self.athlete()], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let now = Utc::now();
        let tx = conn.unchecked_transaction()?;
        let mut assigned = Vec::new();
        for id in unassigned
            .into_iter()
            .filter(|id| only.is_none_or(|ids| ids.contains(id)))
        {
            let activity = activities::get(&tx, id)?;
            if let Some((bike, _)) = rule_equipment(&rules, &bikes, &activity) {
                if equipment::set_activity_bike(
                    &tx,
                    id,
                    Some(bike),
                    EquipmentSetBy::Rule,
                    now,
                    true,
                )? {
                    assigned.push(id);
                }
            }
        }
        tx.commit()?;
        Ok(assigned)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use harrier_core::{NewActivity, SourceFormat, Sport};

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
            retired_at: None,
        }
    }

    /// A bike ride stored in the library.
    fn ride(lib: &Library, hash: &str, start: &str, sub_sport: &str, device: &str) -> ActivityId {
        let mut a = sample(at(start), Sport::Bike);
        a.file_hash = Some(hash.into());
        a.sub_sport = Some(sub_sport.into());
        a.device = Some(device.into());
        activities::insert(&lib.conn(), &a).unwrap()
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
    fn bikes_with_the_same_name_starting_within_a_month_are_refused() {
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
        assert_ne!(druid.link_id, later.link_id);
        assert_eq!(lib.equipment().unwrap().len(), 3);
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

        let mut assigned = lib.apply_equipment_rules(None).unwrap();
        assigned.sort();
        assert_eq!(assigned, vec![indoor, trail]);
        let bike_of = |id| lib.activity(id).unwrap().bike_id;
        assert_eq!(bike_of(indoor), Some(trainer.id));
        assert_eq!(bike_of(trail), Some(druid.id));
        assert_eq!(bike_of(before), None, "the Druid was not bought yet");
        assert_eq!(bike_of(claimed_twice), None, "two bikes claim it equally");

        // By hand, within the bike's dates.
        assert!(lib.set_activity_bike(&[before], Some(druid.id)).is_err());
        lib.set_activity_bike(&[claimed_twice], Some(druid.id))
            .unwrap();
        assert_eq!(bike_of(claimed_twice), Some(druid.id));
        let values = lib.equipment_rule_values().unwrap();
        assert_eq!(values.devices, ["Edge 840", "fr945"]);

        // Retiring a bike unassigns its later rides; deleting it, all.
        lib.update_equipment(
            druid.id,
            &EquipmentInput {
                retired_at: Some(at("2025-12-02T12:00:00Z")),
                ..bike("Druid", Some("2025-03-01T00:00:00Z"))
            },
        )
        .unwrap();
        assert_eq!(bike_of(trail), Some(druid.id));
        assert_eq!(bike_of(claimed_twice), None);
        lib.delete_equipment(trainer.id).unwrap();
        assert_eq!(bike_of(indoor), None);
        assert!(lib.equipment_rules(trainer.id).is_err());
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
        assert_eq!(lib.activity(staged).unwrap().bike_id, Some(trainer.id));
    }
}
