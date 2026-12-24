//! Equipment, its dated rules, and each activity's equipment: one slot per
//! category, holding an item or cleared. Times are stored as unix seconds.

use chrono::{DateTime, Utc};
use harrier_core::equipment::tidy_category;
use harrier_core::{
    ActivityId, AthleteId, BIKE_CATEGORY, Equipment, EquipmentId, EquipmentRule, EquipmentSetBy,
    RuleKind, Sport,
};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{Result, StoreError};

const EQUIPMENT_COLUMNS: &str = "id, athlete_id, link_id, name, sport, category, equipment_type, \
    purchased_at, retired_at, created_at, updated_at, review";
const RULE_COLUMNS: &str = "id, equipment_id, kind, value, valid_from, valid_until, created_at";

fn time(seconds: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(seconds, 0).unwrap_or_default()
}

fn optional_time(seconds: Option<i64>) -> Option<DateTime<Utc>> {
    seconds.map(time)
}

/// An item, with its sport still as text.
fn equipment_from_row(row: &Row) -> rusqlite::Result<(Equipment, String)> {
    Ok((
        Equipment {
            id: row.get(0)?,
            athlete_id: row.get(1)?,
            link_id: row.get(2)?,
            name: row.get(3)?,
            sport: Sport::Other,
            category: row.get(5)?,
            equipment_type: row.get(6)?,
            purchased_at: optional_time(row.get(7)?),
            retired_at: optional_time(row.get(8)?),
            created_at: time(row.get(9)?),
            updated_at: time(row.get(10)?),
            review: row.get(11)?,
        },
        row.get(4)?,
    ))
}

fn equipment_where<P: rusqlite::Params>(
    conn: &Connection,
    condition: &str,
    p: P,
) -> Result<Vec<Equipment>> {
    let rows = conn
        .prepare(&format!(
            "SELECT {EQUIPMENT_COLUMNS} FROM equipment WHERE {condition}
             ORDER BY name COLLATE NOCASE, id"
        ))?
        .query_map(p, equipment_from_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter()
        .map(|(mut item, sport)| {
            item.sport = sport.parse()?;
            Ok(item)
        })
        .collect()
}

/// An item's details as the athlete edits them. Without a sport and
/// category, it is a bike.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct EquipmentInput {
    pub name: String,
    pub sport: Sport,
    pub category: String,
    pub equipment_type: String,
    pub purchased_at: Option<DateTime<Utc>>,
    pub retired_at: Option<DateTime<Utc>>,
}

impl Default for EquipmentInput {
    fn default() -> Self {
        EquipmentInput {
            name: String::new(),
            sport: Sport::Bike,
            category: BIKE_CATEGORY.into(),
            equipment_type: String::new(),
            purchased_at: None,
            retired_at: None,
        }
    }
}

impl EquipmentInput {
    /// The input tidied: trimmed, a lowercase category and type, and
    /// checked.
    pub fn tidy(&self) -> Result<EquipmentInput> {
        let name = self.name.trim().to_string();
        if name.is_empty() {
            return Err(StoreError::Invalid("enter the item's name".into()));
        }
        let category = tidy_category(&self.category);
        if category.is_empty() {
            return Err(StoreError::Invalid(
                "choose what kind of item it is, such as shoes".into(),
            ));
        }
        if let (Some(bought), Some(retired)) = (self.purchased_at, self.retired_at) {
            if retired < bought {
                return Err(StoreError::Invalid(
                    "an item cannot be retired before it was bought".into(),
                ));
            }
        }
        Ok(EquipmentInput {
            name,
            category,
            equipment_type: self.equipment_type.trim().to_lowercase(),
            ..self.clone()
        })
    }
}

/// The athlete's equipment, by name.
pub fn list(conn: &Connection, athlete: AthleteId) -> Result<Vec<Equipment>> {
    equipment_where(conn, "athlete_id = ?1", [athlete])
}

pub fn get(conn: &Connection, id: EquipmentId) -> Result<Equipment> {
    equipment_where(conn, "id = ?1", [id])?
        .pop()
        .ok_or_else(|| StoreError::NotFound(format!("equipment {id}")))
}

pub fn by_link(conn: &Connection, link_id: &str) -> Result<Option<Equipment>> {
    Ok(equipment_where(conn, "link_id = ?1", [link_id])?.pop())
}

/// Adds an item with tidied `input`, as `created_at` and last changed then.
pub fn insert(
    conn: &Connection,
    athlete: AthleteId,
    input: &EquipmentInput,
    link_id: &str,
    review: bool,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
) -> Result<EquipmentId> {
    conn.execute(
        "INSERT INTO equipment (athlete_id, link_id, name, sport, category, equipment_type,
           purchased_at, retired_at, created_at, updated_at, review)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            athlete,
            link_id,
            input.name,
            input.sport.as_str(),
            input.category,
            input.equipment_type,
            input.purchased_at.map(|t| t.timestamp()),
            input.retired_at.map(|t| t.timestamp()),
            created_at.timestamp(),
            updated_at.timestamp(),
            review,
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

/// Replaces an item's details with tidied `input`, changed at `updated_at`.
pub fn update(
    conn: &Connection,
    id: EquipmentId,
    input: &EquipmentInput,
    updated_at: DateTime<Utc>,
) -> Result<()> {
    let changed = conn.execute(
        "UPDATE equipment SET name = ?2, sport = ?3, category = ?4, equipment_type = ?5,
           purchased_at = ?6, retired_at = ?7, updated_at = ?8 WHERE id = ?1",
        params![
            id,
            input.name,
            input.sport.as_str(),
            input.category,
            input.equipment_type,
            input.purchased_at.map(|t| t.timestamp()),
            input.retired_at.map(|t| t.timestamp()),
            updated_at.timestamp(),
        ],
    )?;
    if changed == 0 {
        return Err(StoreError::NotFound(format!("equipment {id}")));
    }
    Ok(())
}

pub fn delete(conn: &Connection, id: EquipmentId) -> Result<()> {
    conn.execute("DELETE FROM equipment WHERE id = ?1", [id])?;
    Ok(())
}

pub fn set_review(conn: &Connection, id: EquipmentId, review: bool) -> Result<()> {
    conn.execute(
        "UPDATE equipment SET review = ?2 WHERE id = ?1",
        params![id, review],
    )?;
    Ok(())
}

pub fn set_link_id(conn: &Connection, id: EquipmentId, link_id: &str) -> Result<()> {
    conn.execute(
        "UPDATE equipment SET link_id = ?2 WHERE id = ?1",
        params![id, link_id],
    )?;
    Ok(())
}

/// When the item's details were last sent to or taken from bike
/// maintenance; `None` if never.
pub fn link_synced_at(conn: &Connection, id: EquipmentId) -> Result<Option<DateTime<Utc>>> {
    let at: Option<i64> = conn.query_row(
        "SELECT link_synced_at FROM equipment WHERE id = ?1",
        [id],
        |r| r.get(0),
    )?;
    Ok(optional_time(at))
}

pub fn set_link_synced_at(conn: &Connection, id: EquipmentId, at: DateTime<Utc>) -> Result<()> {
    conn.execute(
        "UPDATE equipment SET link_synced_at = ?2 WHERE id = ?1",
        params![id, at.timestamp()],
    )?;
    Ok(())
}

fn rule_from_row(row: &Row) -> rusqlite::Result<(EquipmentRule, String)> {
    Ok((
        EquipmentRule {
            id: row.get(0)?,
            equipment_id: row.get(1)?,
            kind: RuleKind::Device,
            value: row.get(3)?,
            valid_from: optional_time(row.get(4)?),
            valid_until: optional_time(row.get(5)?),
            created_at: time(row.get(6)?),
        },
        row.get(2)?,
    ))
}

fn rules_where<P: rusqlite::Params>(
    conn: &Connection,
    condition: &str,
    p: P,
) -> Result<Vec<EquipmentRule>> {
    let rows = conn
        .prepare(&format!(
            "SELECT {RULE_COLUMNS} FROM equipment_rule WHERE {condition}
             ORDER BY COALESCE(valid_from, 0), kind, value, id"
        ))?
        .query_map(p, rule_from_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter()
        .map(|(mut rule, kind)| {
            rule.kind = kind.parse()?;
            Ok(rule)
        })
        .collect()
}

/// An item's rules, earliest first.
pub fn rules(conn: &Connection, item: EquipmentId) -> Result<Vec<EquipmentRule>> {
    rules_where(conn, "equipment_id = ?1", [item])
}

/// Every rule of the athlete's equipment.
pub fn all_rules(conn: &Connection, athlete: AthleteId) -> Result<Vec<EquipmentRule>> {
    rules_where(
        conn,
        "equipment_id IN (SELECT id FROM equipment WHERE athlete_id = ?1)",
        [athlete],
    )
}

/// What a rule claims, and when.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct RuleInput {
    pub kind: RuleKind,
    pub value: String,
    pub valid_from: Option<DateTime<Utc>>,
    pub valid_until: Option<DateTime<Utc>>,
}

impl RuleInput {
    /// The value as stored: trimmed, lowercase for a sub-sport (FIT
    /// names); refuses an empty value or a range ending before it starts.
    fn value(&self) -> Result<String> {
        let value = self.value.trim();
        if value.is_empty() {
            return Err(StoreError::Invalid(match self.kind {
                RuleKind::Device => "choose the device the rule claims activities from".into(),
                RuleKind::SubSport => "choose the sub-sport the rule claims activities of".into(),
            }));
        }
        if let (Some(from), Some(until)) = (self.valid_from, self.valid_until) {
            if until <= from {
                return Err(StoreError::Invalid(
                    "a rule must end after it starts".into(),
                ));
            }
        }
        Ok(match self.kind {
            RuleKind::Device => value.to_string(),
            RuleKind::SubSport => value.to_lowercase(),
        })
    }
}

pub fn insert_rule(
    conn: &Connection,
    item: EquipmentId,
    input: &RuleInput,
    now: DateTime<Utc>,
) -> Result<EquipmentRule> {
    conn.execute(
        "INSERT INTO equipment_rule (equipment_id, kind, value, valid_from, valid_until, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![
            item,
            input.kind.as_str(),
            input.value()?,
            input.valid_from.map(|t| t.timestamp()),
            input.valid_until.map(|t| t.timestamp()),
            now.timestamp(),
        ],
    )?;
    rule(conn, conn.last_insert_rowid())
}

pub fn rule(conn: &Connection, id: i64) -> Result<EquipmentRule> {
    rules_where(conn, "id = ?1", [id])?
        .pop()
        .ok_or_else(|| StoreError::NotFound(format!("equipment rule {id}")))
}

pub fn update_rule(conn: &Connection, id: i64, input: &RuleInput) -> Result<EquipmentRule> {
    let changed = conn.execute(
        "UPDATE equipment_rule SET kind = ?2, value = ?3, valid_from = ?4, valid_until = ?5
         WHERE id = ?1",
        params![
            id,
            input.kind.as_str(),
            input.value()?,
            input.valid_from.map(|t| t.timestamp()),
            input.valid_until.map(|t| t.timestamp()),
        ],
    )?;
    if changed == 0 {
        return Err(StoreError::NotFound(format!("equipment rule {id}")));
    }
    rule(conn, id)
}

pub fn delete_rule(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM equipment_rule WHERE id = ?1", [id])?;
    Ok(())
}

/// An activity's slot for one category: the item in it (`None` when empty
/// or cleared), and when and by what it was last set (`None` if never).
#[derive(Debug, Clone, PartialEq)]
pub struct Slot {
    pub equipment_id: Option<EquipmentId>,
    pub set_at: Option<DateTime<Utc>>,
    pub set_by: Option<EquipmentSetBy>,
}

/// The activity's slot for `category`, empty if never set.
pub fn slot(conn: &Connection, activity: ActivityId, category: &str) -> Result<Slot> {
    let row: Option<(Option<EquipmentId>, Option<i64>, Option<String>)> = conn
        .query_row(
            "SELECT equipment_id, set_at, set_by FROM activity_equipment
             WHERE activity_id = ?1 AND category = ?2",
            params![activity, category],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let (equipment_id, set_at, set_by) = row.unwrap_or_default();
    Ok(Slot {
        equipment_id,
        set_at: optional_time(set_at),
        set_by: set_by.and_then(|s| s.parse().ok()),
    })
}

/// The activity's bike slot, which the bike maintenance link keeps in step.
pub fn bike_slot(conn: &Connection, activity: ActivityId) -> Result<Slot> {
    slot(conn, activity, BIKE_CATEGORY)
}

/// Puts `item` in an activity's slot for `category` (clears it with
/// `None`), recording when and by what; with `only_unassigned`, a slot
/// holding an item is left alone. Returns whether it changed.
pub fn set_slot(
    conn: &Connection,
    activity: ActivityId,
    category: &str,
    item: Option<EquipmentId>,
    by: EquipmentSetBy,
    at: DateTime<Utc>,
    only_unassigned: bool,
) -> Result<bool> {
    let condition = if only_unassigned {
        " WHERE activity_equipment.equipment_id IS NULL"
    } else {
        ""
    };
    Ok(conn.execute(
        &format!(
            "INSERT INTO activity_equipment (activity_id, category, equipment_id, set_at, set_by)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (activity_id, category) DO UPDATE SET equipment_id = excluded.equipment_id,
               set_at = excluded.set_at, set_by = excluded.set_by{condition}"
        ),
        params![activity, category, item, at.timestamp(), by.as_str()],
    )? > 0)
}

/// The activities with `item` in a slot.
pub fn activities_with(conn: &Connection, item: EquipmentId) -> Result<Vec<ActivityId>> {
    let ids = conn
        .prepare("SELECT activity_id FROM activity_equipment WHERE equipment_id = ?1")?
        .query_map([item], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ids)
}

/// How many activities with `item` already hold another item of
/// `category`, so `item` cannot move into that category.
pub fn category_clashes(conn: &Connection, item: EquipmentId, category: &str) -> Result<u32> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM activity_equipment mine JOIN activity_equipment other
           ON other.activity_id = mine.activity_id AND other.category = ?2
           AND other.equipment_id IS NOT NULL AND other.equipment_id <> mine.equipment_id
         WHERE mine.equipment_id = ?1 AND mine.category <> ?2",
        params![item, category],
        |r| r.get(0),
    )?)
}

/// Moves `item`'s slots to `category`, as when its category changes; see
/// [`category_clashes`]. Cleared slots of that category give way.
pub fn move_to_category(conn: &Connection, item: EquipmentId, category: &str) -> Result<()> {
    conn.execute(
        "DELETE FROM activity_equipment WHERE category = ?2 AND equipment_id IS NULL
           AND activity_id IN (SELECT activity_id FROM activity_equipment WHERE equipment_id = ?1)",
        params![item, category],
    )?;
    conn.execute(
        "UPDATE activity_equipment SET category = ?2 WHERE equipment_id = ?1",
        params![item, category],
    )?;
    Ok(())
}

/// Gives `into` the activities of `from`, as when merging an item from
/// bike maintenance into one of the athlete's.
pub fn move_activities(conn: &Connection, from: EquipmentId, into: EquipmentId) -> Result<()> {
    conn.execute(
        "UPDATE activity_equipment SET equipment_id = ?2 WHERE equipment_id = ?1",
        params![from, into],
    )?;
    Ok(())
}

/// Gives `to`, an activity standing in for `from` (a replacement or a
/// merge), `from`'s equipment for each slot it has no item in, and `from`'s
/// link record unless it has its own.
pub fn carry_equipment(conn: &Connection, from: ActivityId, to: ActivityId) -> Result<()> {
    if from == to {
        return Ok(());
    }
    conn.execute(
        "INSERT INTO activity_equipment (activity_id, category, equipment_id, set_at, set_by)
         SELECT ?2, category, equipment_id, set_at, set_by FROM activity_equipment
         WHERE activity_id = ?1
         ON CONFLICT (activity_id, category) DO UPDATE SET equipment_id = excluded.equipment_id,
           set_at = excluded.set_at, set_by = excluded.set_by
         WHERE activity_equipment.equipment_id IS NULL",
        params![from, to],
    )?;
    conn.execute(
        "INSERT OR IGNORE INTO bike_link_activity
           (activity_id, peer_id, synced_known, synced_bike, force_send, unmatched_at)
         SELECT ?2, peer_id, synced_known, synced_bike, force_send, unmatched_at
         FROM bike_link_activity WHERE activity_id = ?1",
        params![from, to],
    )?;
    Ok(())
}

/// The devices and sub-sports recorded on the athlete's activities of
/// `sport`, for choosing what a rule claims.
pub fn rule_values(
    conn: &Connection,
    athlete: AthleteId,
    sport: Sport,
) -> Result<(Vec<String>, Vec<String>)> {
    let distinct = |column: &str| -> Result<Vec<String>> {
        let values = conn
            .prepare(&format!(
                "SELECT DISTINCT {column} FROM activity
                 WHERE athlete_id = ?1 AND sport = ?2 AND staged = 0
                   AND {column} IS NOT NULL AND {column} <> ''
                 ORDER BY {column} COLLATE NOCASE"
            ))?
            .query_map(params![athlete, sport.as_str()], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(values)
    };
    Ok((distinct("device")?, distinct("sub_sport")?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activities;

    fn at(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }

    #[test]
    fn keeps_equipment_and_rules() {
        let conn = crate::open_in_memory().unwrap();
        let input = EquipmentInput {
            name: " Druid ".into(),
            equipment_type: "Mountain".into(),
            purchased_at: Some(at("2025-03-01T00:00:00Z")),
            ..EquipmentInput::default()
        }
        .tidy()
        .unwrap();
        let now = at("2026-01-01T00:00:00Z");
        let id = insert(&conn, 1, &input, "link-1", false, now, now).unwrap();
        let bike = get(&conn, id).unwrap();
        assert_eq!(
            (bike.name.as_str(), bike.equipment_type.as_str()),
            ("Druid", "mountain")
        );
        assert!(bike.is_bike(), "a bike unless told otherwise");
        assert_eq!(by_link(&conn, "link-1").unwrap(), Some(bike.clone()));
        assert_eq!(list(&conn, 1).unwrap(), vec![bike]);
        assert_eq!(link_synced_at(&conn, id).unwrap(), None);

        let rule_input = RuleInput {
            kind: RuleKind::SubSport,
            value: " Mountain ".into(),
            valid_from: None,
            valid_until: None,
        };
        let rule = insert_rule(&conn, id, &rule_input, now).unwrap();
        assert_eq!(rule.value, "mountain");
        assert_eq!(all_rules(&conn, 1).unwrap(), vec![rule.clone()]);
        let backwards = RuleInput {
            valid_from: Some(at("2026-02-01T00:00:00Z")),
            valid_until: Some(at("2026-01-01T00:00:00Z")),
            ..rule_input
        };
        assert!(update_rule(&conn, rule.id, &backwards).is_err());
        delete(&conn, id).unwrap();
        assert!(
            all_rules(&conn, 1).unwrap().is_empty(),
            "rules go with the item"
        );
        assert!(
            EquipmentInput {
                name: " ".into(),
                ..EquipmentInput::default()
            }
            .tidy()
            .is_err()
        );
        let skis = EquipmentInput {
            name: "Fischer".into(),
            sport: Sport::Ski,
            category: " Skis ".into(),
            ..EquipmentInput::default()
        }
        .tidy()
        .unwrap();
        let skis = get(
            &conn,
            insert(&conn, 1, &skis, "link-2", false, now, now).unwrap(),
        )
        .unwrap();
        assert_eq!((skis.sport, skis.category.as_str()), (Sport::Ski, "skis"));
    }

    #[test]
    fn activities_hold_an_item_per_category() {
        let conn = crate::open_in_memory().unwrap();
        let now = at("2026-01-01T00:00:00Z");
        let item = |name: &str, category: &str| {
            let input = EquipmentInput {
                name: name.into(),
                sport: Sport::Ski,
                category: category.into(),
                ..EquipmentInput::default()
            };
            insert(&conn, 1, &input, name, false, now, now).unwrap()
        };
        let (skis, boots, old_boots) = (
            item("Fischer", "skis"),
            item("Alpina", "boots"),
            item("Old", "boots"),
        );
        let mut a = activities::tests::sample(now, Sport::Ski);
        a.file_hash = Some("ski".into());
        let ski = activities::insert(&conn, &a).unwrap();
        set_slot(
            &conn,
            ski,
            "skis",
            Some(skis),
            EquipmentSetBy::User,
            now,
            false,
        )
        .unwrap();
        set_slot(
            &conn,
            ski,
            "boots",
            Some(old_boots),
            EquipmentSetBy::User,
            now,
            false,
        )
        .unwrap();
        assert!(
            !set_slot(
                &conn,
                ski,
                "boots",
                Some(boots),
                EquipmentSetBy::Rule,
                now,
                true
            )
            .unwrap(),
            "rules leave a filled slot alone"
        );
        set_slot(
            &conn,
            ski,
            "boots",
            Some(boots),
            EquipmentSetBy::User,
            now,
            false,
        )
        .unwrap();
        let mut held = activities::get(&conn, ski).unwrap().equipment_ids;
        held.sort();
        assert_eq!(held, vec![skis, boots], "one item per category");
        assert_eq!(
            slot(&conn, ski, "boots").unwrap().set_by,
            Some(EquipmentSetBy::User)
        );
        assert_eq!(slot(&conn, ski, "poles").unwrap().set_at, None);
        assert_eq!(activities_with(&conn, boots).unwrap(), vec![ski]);

        // Boots cannot become skis while an activity has both.
        assert_eq!(category_clashes(&conn, boots, "skis").unwrap(), 1);
        assert_eq!(category_clashes(&conn, old_boots, "skis").unwrap(), 0);
        set_slot(&conn, ski, "skis", None, EquipmentSetBy::User, now, false).unwrap();
        assert_eq!(category_clashes(&conn, boots, "skis").unwrap(), 0);
        move_to_category(&conn, boots, "skis").unwrap();
        assert_eq!(slot(&conn, ski, "skis").unwrap().equipment_id, Some(boots));
        move_activities(&conn, boots, old_boots).unwrap();
        assert_eq!(
            activities::get(&conn, ski).unwrap().equipment_ids,
            vec![old_boots]
        );
        delete(&conn, old_boots).unwrap();
        assert!(
            activities::get(&conn, ski)
                .unwrap()
                .equipment_ids
                .is_empty()
        );
        assert!(
            slot(&conn, ski, "skis").unwrap().set_at.is_some(),
            "kept as cleared"
        );
    }

    #[test]
    fn carries_equipment_to_an_activity_standing_in_for_another() {
        let conn = crate::open_in_memory().unwrap();
        let now = at("2026-01-01T00:00:00Z");
        let input = EquipmentInput {
            name: "Druid".into(),
            ..EquipmentInput::default()
        };
        let bike = insert(&conn, 1, &input, "link-1", false, now, now).unwrap();
        let ride = |hash: &str| {
            let mut a = activities::tests::sample(now, Sport::Bike);
            a.file_hash = Some(hash.into());
            activities::insert(&conn, &a).unwrap()
        };
        let (old, new) = (ride("old"), ride("new"));
        set_slot(
            &conn,
            old,
            BIKE_CATEGORY,
            Some(bike),
            EquipmentSetBy::User,
            now,
            false,
        )
        .unwrap();
        conn.execute(
            "INSERT INTO bike_link_activity (activity_id, peer_id, synced_known, synced_bike)
             VALUES (?1, 'bm-1', 1, 'link-1')",
            [old],
        )
        .unwrap();
        carry_equipment(&conn, old, new).unwrap();
        let state = bike_slot(&conn, new).unwrap();
        assert_eq!(state.equipment_id, Some(bike));
        assert_eq!(state.set_by, Some(EquipmentSetBy::User));
        let peer: String = conn
            .query_row(
                "SELECT peer_id FROM bike_link_activity WHERE activity_id = ?1",
                [new],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(peer, "bm-1");
        assert_eq!(
            activities::get(&conn, new).unwrap().equipment_ids,
            vec![bike]
        );
        // Unassigned only when asked.
        assert!(
            !set_slot(
                &conn,
                new,
                BIKE_CATEGORY,
                None,
                EquipmentSetBy::Rule,
                now,
                true
            )
            .unwrap()
        );
    }
}
