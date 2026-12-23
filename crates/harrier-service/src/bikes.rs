//! Bikes: the rider's list (Settings → Bikes), with no two the same, dated
//! rules that give bike rides their bike as they enter the library, and
//! the bike each ride was ridden on (docs/adr/0002-bike-maintenance-link.md).

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};
use harrier_core::bike::DUPLICATE_BIKE_DAYS;
use harrier_core::{Activity, ActivityId, Bike, BikeId, BikeRule, BikeSetBy, RuleKind};
use harrier_store::bikes::{self, BikeInput, RuleInput};
use harrier_store::{Connection, rusqlite};
use harrier_store::{activities, bike_link};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use specta::Type;

use crate::{Library, Result, ServiceError};

/// The devices and sub-sports bike rides record, for choosing what a rule
/// claims.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct BikeRuleValues {
    pub devices: Vec<String>,
    pub sub_sports: Vec<String>,
}

/// The bike `rules` give `activity`: the one whose rules claim it by the
/// most kinds (a device and a sub-sport beat either alone), when no other
/// claims it as strongly and it was ridden then.
pub fn rule_bike<'a>(
    rules: &'a [BikeRule],
    bikes: &[Bike],
    activity: &Activity,
) -> Option<(BikeId, Vec<&'a BikeRule>)> {
    let at = activity.fields.start_utc;
    let active = |id: BikeId| bikes.iter().any(|b| b.id == id && b.active_at(at));
    let mut claims: BTreeMap<BikeId, (BTreeSet<RuleKind>, Vec<&BikeRule>)> = BTreeMap::new();
    for rule in rules
        .iter()
        .filter(|r| r.claims(activity) && active(r.bike_id))
    {
        let entry = claims.entry(rule.bike_id).or_default();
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
    except: Option<BikeId>,
) -> Result<()> {
    match bikes::list(conn, athlete)?
        .into_iter()
        .find(|b| Some(b.id) != except && b.duplicated_by(name, start))
    {
        Some(existing) => Err(ServiceError::Invalid(format!(
            "a bike named “{}” starting within {DUPLICATE_BIKE_DAYS} days of this one already exists",
            existing.name
        ))),
        None => Ok(()),
    }
}

/// Unassigns a bike's rides from outside the dates it was ridden, as
/// changing its purchase or retiring it does.
pub(crate) fn unassign_outside(conn: &Connection, bike: &Bike, now: DateTime<Utc>) -> Result<()> {
    let rides: Vec<(ActivityId, i64)> = conn
        .prepare("SELECT id, start_utc FROM activity WHERE bike_id = ?1")?
        .query_map([bike.id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    for (id, start) in rides {
        let at = DateTime::from_timestamp(start, 0).unwrap_or_default();
        if !bike.active_at(at) {
            bikes::set_activity_bike(conn, id, None, BikeSetBy::User, now, false)?;
        }
    }
    Ok(())
}

impl Library {
    /// The athlete's bikes, by name.
    pub fn bikes(&self) -> Result<Vec<Bike>> {
        Ok(bikes::list(&self.conn(), self.athlete())?)
    }

    /// The athlete's bike `id`.
    pub fn bike(&self, id: BikeId) -> Result<Bike> {
        let bike = bikes::get(&self.conn(), id)?;
        if bike.athlete_id != self.athlete() {
            return Err(ServiceError::Invalid(format!(
                "bike {id} is not this athlete's"
            )));
        }
        Ok(bike)
    }

    /// Adds a bike, unless it would duplicate another.
    pub fn create_bike(&self, input: &BikeInput) -> Result<Bike> {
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
        let id = bikes::insert(&conn, self.athlete(), &input, &link_id, false, now, now)?;
        Ok(bikes::get(&conn, id)?)
    }

    /// Changes a bike's details, unless it would then duplicate another.
    /// Rides outside its new dates lose it.
    pub fn update_bike(&self, id: BikeId, input: &BikeInput) -> Result<Bike> {
        let current = self.bike(id)?;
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
        bikes::update(&tx, id, &input, now)?;
        let bike = bikes::get(&tx, id)?;
        unassign_outside(&tx, &bike, now)?;
        tx.commit()?;
        Ok(bike)
    }

    /// Deletes a bike; its rides lose it here without telling bike
    /// maintenance, and the link does not bring it back.
    pub fn delete_bike(&self, id: BikeId) -> Result<()> {
        let bike = self.bike(id)?;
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
        bikes::delete(&tx, id)?;
        tx.commit()?;
        Ok(())
    }

    pub fn bike_rules(&self, bike: BikeId) -> Result<Vec<BikeRule>> {
        self.bike(bike)?;
        Ok(bikes::rules(&self.conn(), bike)?)
    }

    pub fn create_bike_rule(&self, bike: BikeId, input: &RuleInput) -> Result<BikeRule> {
        self.bike(bike)?;
        Ok(bikes::insert_rule(&self.conn(), bike, input, Utc::now())?)
    }

    /// Changes a rule, such as ending it when a season ends.
    pub fn update_bike_rule(&self, id: i64, input: &RuleInput) -> Result<BikeRule> {
        let rule = bikes::rule(&self.conn(), id)?;
        self.bike(rule.bike_id)?;
        Ok(bikes::update_rule(&self.conn(), id, input)?)
    }

    pub fn delete_bike_rule(&self, id: i64) -> Result<()> {
        let rule = bikes::rule(&self.conn(), id)?;
        self.bike(rule.bike_id)?;
        Ok(bikes::delete_rule(&self.conn(), id)?)
    }

    /// The devices and sub-sports the athlete's bike rides record.
    pub fn bike_rule_values(&self) -> Result<BikeRuleValues> {
        let (devices, sub_sports) = bikes::rule_values(&self.conn(), self.athlete())?;
        Ok(BikeRuleValues {
            devices,
            sub_sports,
        })
    }

    /// Sets the bike of activities (none with `None`), as the rider chose.
    /// Refuses a bike not ridden on an activity's day.
    pub fn set_activity_bike(&self, ids: &[ActivityId], bike: Option<BikeId>) -> Result<()> {
        let bike = bike.map(|id| self.bike(id)).transpose()?;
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
            bikes::set_activity_bike(
                &tx,
                *id,
                bike.as_ref().map(|b| b.id),
                BikeSetBy::User,
                now,
                false,
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Gives unassigned library bike rides (every one, or only those in
    /// `only`) the bike their rules choose, and returns those assigned.
    pub fn apply_bike_rules(&self, only: Option<&[ActivityId]>) -> Result<Vec<ActivityId>> {
        let conn = self.conn();
        let rules = bikes::all_rules(&conn, self.athlete())?;
        if rules.is_empty() {
            return Ok(Vec::new());
        }
        let bikes = bikes::list(&conn, self.athlete())?;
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
            if let Some((bike, _)) = rule_bike(&rules, &bikes, &activity) {
                if bikes::set_activity_bike(&tx, id, Some(bike), BikeSetBy::Rule, now, true)? {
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

    fn bike(name: &str, bought: Option<&str>) -> BikeInput {
        BikeInput {
            name: name.into(),
            bike_type: "mountain".into(),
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
            .create_bike(&bike("Druid", Some("2025-03-01T00:00:00Z")))
            .unwrap();
        assert!(
            lib.create_bike(&bike(" druid", Some("2025-03-20T00:00:00Z")))
                .is_err()
        );
        let later = lib
            .create_bike(&bike("Druid", Some("2025-05-01T00:00:00Z")))
            .unwrap();
        // Renaming onto another is refused; keeping its own name is not.
        let paddy = lib
            .create_bike(&bike("Paddy", Some("2025-03-05T00:00:00Z")))
            .unwrap();
        assert!(
            lib.update_bike(paddy.id, &bike("DRUID", Some("2025-03-05T00:00:00Z")))
                .is_err()
        );
        lib.update_bike(paddy.id, &bike("Paddy", Some("2025-03-06T00:00:00Z")))
            .unwrap();
        assert_ne!(druid.link_id, later.link_id);
        assert_eq!(lib.bikes().unwrap().len(), 3);
    }

    #[test]
    fn rides_get_a_bike_by_hand_or_by_rule_within_its_dates() {
        let (_dir, lib) = library();
        let trainer = lib
            .create_bike(&bike("Trainer", Some("2024-01-01T00:00:00Z")))
            .unwrap();
        let druid = lib
            .create_bike(&bike("Druid", Some("2025-03-01T00:00:00Z")))
            .unwrap();
        lib.create_bike_rule(
            trainer.id,
            &rule(
                RuleKind::SubSport,
                "indoor_cycling",
                Some("2025-11-01T00:00:00Z"),
                None,
            ),
        )
        .unwrap();
        lib.create_bike_rule(druid.id, &rule(RuleKind::Device, "Edge 840", None, None))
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

        let mut assigned = lib.apply_bike_rules(None).unwrap();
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
        let values = lib.bike_rule_values().unwrap();
        assert_eq!(values.devices, ["Edge 840", "fr945"]);

        // Retiring a bike unassigns its later rides; deleting it, all.
        lib.update_bike(
            druid.id,
            &BikeInput {
                retired_at: Some(at("2025-12-02T12:00:00Z")),
                ..bike("Druid", Some("2025-03-01T00:00:00Z"))
            },
        )
        .unwrap();
        assert_eq!(bike_of(trail), Some(druid.id));
        assert_eq!(bike_of(claimed_twice), None);
        lib.delete_bike(trainer.id).unwrap();
        assert_eq!(bike_of(indoor), None);
        assert!(lib.bike_rules(trainer.id).is_err());
    }

    #[test]
    fn rides_accepted_from_review_get_their_bike_by_rule() {
        let (_dir, lib) = library();
        let trainer = lib.create_bike(&bike("Trainer", None)).unwrap();
        lib.create_bike_rule(
            trainer.id,
            &rule(RuleKind::SubSport, "indoor_cycling", None, None),
        )
        .unwrap();
        let staged = ride(&lib, "a", "2026-02-01T07:00:00Z", "indoor_cycling", "fr945");
        activities::set_stage(&lib.conn(), staged, activities::Stage::Review).unwrap();
        assert!(
            lib.apply_bike_rules(None).unwrap().is_empty(),
            "not in the library yet"
        );
        lib.accept_staged(&[staged]).unwrap();
        assert_eq!(lib.activity(staged).unwrap().bike_id, Some(trainer.id));
    }
}
