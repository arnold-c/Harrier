//! Equipment, its dated rules, and the bike each activity was ridden on.
//! Times are stored as unix seconds.

use chrono::{DateTime, Utc};
use harrier_core::{
    ActivityId, AthleteId, Equipment, EquipmentId, EquipmentRule, EquipmentSetBy, RuleKind,
};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{Result, StoreError};

const EQUIPMENT_COLUMNS: &str = "id, athlete_id, link_id, name, equipment_type, purchased_at, retired_at, \
    created_at, updated_at, review";
const RULE_COLUMNS: &str = "id, equipment_id, kind, value, valid_from, valid_until, created_at";

fn time(seconds: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(seconds, 0).unwrap_or_default()
}

fn optional_time(seconds: Option<i64>) -> Option<DateTime<Utc>> {
    seconds.map(time)
}

fn equipment_from_row(row: &Row) -> rusqlite::Result<Equipment> {
    Ok(Equipment {
        id: row.get(0)?,
        athlete_id: row.get(1)?,
        link_id: row.get(2)?,
        name: row.get(3)?,
        equipment_type: row.get(4)?,
        purchased_at: optional_time(row.get(5)?),
        retired_at: optional_time(row.get(6)?),
        created_at: time(row.get(7)?),
        updated_at: time(row.get(8)?),
        review: row.get(9)?,
    })
}

/// An item's details as the athlete edits them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct EquipmentInput {
    pub name: String,
    pub equipment_type: String,
    pub purchased_at: Option<DateTime<Utc>>,
    pub retired_at: Option<DateTime<Utc>>,
}

impl EquipmentInput {
    /// The input tidied: trimmed, a lowercase type, and checked.
    pub fn tidy(&self) -> Result<EquipmentInput> {
        let name = self.name.trim().to_string();
        if name.is_empty() {
            return Err(StoreError::Invalid("enter the item's name".into()));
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
            equipment_type: self.equipment_type.trim().to_lowercase(),
            ..self.clone()
        })
    }
}

/// The athlete's equipment, by name.
pub fn list(conn: &Connection, athlete: AthleteId) -> Result<Vec<Equipment>> {
    let items = conn
        .prepare(&format!(
            "SELECT {EQUIPMENT_COLUMNS} FROM equipment WHERE athlete_id = ?1 ORDER BY name COLLATE NOCASE, id"
        ))?
        .query_map([athlete], equipment_from_row)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(items)
}

pub fn get(conn: &Connection, id: EquipmentId) -> Result<Equipment> {
    conn.query_row(
        &format!("SELECT {EQUIPMENT_COLUMNS} FROM equipment WHERE id = ?1"),
        [id],
        equipment_from_row,
    )
    .optional()?
    .ok_or_else(|| StoreError::NotFound(format!("equipment {id}")))
}

pub fn by_link(conn: &Connection, link_id: &str) -> Result<Option<Equipment>> {
    Ok(conn
        .query_row(
            &format!("SELECT {EQUIPMENT_COLUMNS} FROM equipment WHERE link_id = ?1"),
            [link_id],
            equipment_from_row,
        )
        .optional()?)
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
        "INSERT INTO equipment (athlete_id, link_id, name, equipment_type, purchased_at, retired_at,
           created_at, updated_at, review)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            athlete,
            link_id,
            input.name,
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
        "UPDATE equipment SET name = ?2, equipment_type = ?3, purchased_at = ?4, retired_at = ?5,
           updated_at = ?6 WHERE id = ?1",
        params![
            id,
            input.name,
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
                RuleKind::Device => "choose the device the rule claims rides from".into(),
                RuleKind::SubSport => "choose the sub-sport the rule claims rides of".into(),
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

/// An activity's bike with when and by what it was set.
#[derive(Debug, Clone, PartialEq)]
pub struct BikeState {
    pub bike_id: Option<EquipmentId>,
    pub set_at: Option<DateTime<Utc>>,
    pub set_by: Option<EquipmentSetBy>,
}

pub fn bike_state(conn: &Connection, activity: ActivityId) -> Result<BikeState> {
    let (bike_id, set_at, set_by): (Option<EquipmentId>, Option<i64>, Option<String>) = conn
        .query_row(
            "SELECT bike_id, bike_set_at, bike_set_by FROM activity WHERE id = ?1",
            [activity],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?
        .ok_or_else(|| StoreError::NotFound(format!("activity {activity}")))?;
    Ok(BikeState {
        bike_id,
        set_at: optional_time(set_at),
        set_by: set_by.and_then(|s| s.parse().ok()),
    })
}

/// Sets an activity's bike (none with `None`), recording when and by
/// what; with `only_unassigned`, activities with a bike are left alone.
/// Returns whether it changed.
pub fn set_activity_bike(
    conn: &Connection,
    activity: ActivityId,
    bike: Option<EquipmentId>,
    by: EquipmentSetBy,
    at: DateTime<Utc>,
    only_unassigned: bool,
) -> Result<bool> {
    let condition = if only_unassigned {
        " AND bike_id IS NULL"
    } else {
        ""
    };
    Ok(conn.execute(
        &format!(
            "UPDATE activity SET bike_id = ?2, bike_set_at = ?3, bike_set_by = ?4
             WHERE id = ?1{condition}"
        ),
        params![activity, bike, at.timestamp(), by.as_str()],
    )? > 0)
}

/// Gives `to`, an activity standing in for `from` (a replacement or a
/// merge), `from`'s bike and its link record, unless it has its own.
pub fn carry_bike(conn: &Connection, from: ActivityId, to: ActivityId) -> Result<()> {
    if from == to {
        return Ok(());
    }
    conn.execute(
        "UPDATE activity SET
           bike_id = (SELECT bike_id FROM activity WHERE id = ?1),
           bike_set_at = (SELECT bike_set_at FROM activity WHERE id = ?1),
           bike_set_by = (SELECT bike_set_by FROM activity WHERE id = ?1)
         WHERE id = ?2 AND bike_id IS NULL",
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

/// The devices and sub-sports recorded on the athlete's bike rides, for
/// choosing what a rule claims.
pub fn rule_values(conn: &Connection, athlete: AthleteId) -> Result<(Vec<String>, Vec<String>)> {
    let distinct = |column: &str| -> Result<Vec<String>> {
        let values = conn
            .prepare(&format!(
                "SELECT DISTINCT {column} FROM activity
                 WHERE athlete_id = ?1 AND sport = 'bike' AND staged = 0
                   AND {column} IS NOT NULL AND {column} <> ''
                 ORDER BY {column} COLLATE NOCASE"
            ))?
            .query_map([athlete], |r| r.get(0))?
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
            retired_at: None,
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
    }

    #[test]
    fn carries_a_bike_to_an_activity_standing_in_for_another() {
        let conn = crate::open_in_memory().unwrap();
        let now = at("2026-01-01T00:00:00Z");
        let input = EquipmentInput {
            name: "Druid".into(),
            ..EquipmentInput::default()
        };
        let bike = insert(&conn, 1, &input, "link-1", false, now, now).unwrap();
        let ride = |hash: &str| {
            let mut a = activities::tests::sample(now, harrier_core::Sport::Bike);
            a.file_hash = Some(hash.into());
            activities::insert(&conn, &a).unwrap()
        };
        let (old, new) = (ride("old"), ride("new"));
        set_activity_bike(&conn, old, Some(bike), EquipmentSetBy::User, now, false).unwrap();
        conn.execute(
            "INSERT INTO bike_link_activity (activity_id, peer_id, synced_known, synced_bike)
             VALUES (?1, 'bm-1', 1, 'link-1')",
            [old],
        )
        .unwrap();
        carry_bike(&conn, old, new).unwrap();
        let state = bike_state(&conn, new).unwrap();
        assert_eq!(state.bike_id, Some(bike));
        assert_eq!(state.set_by, Some(EquipmentSetBy::User));
        let peer: String = conn
            .query_row(
                "SELECT peer_id FROM bike_link_activity WHERE activity_id = ?1",
                [new],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(peer, "bm-1");
        assert_eq!(activities::get(&conn, new).unwrap().bike_id, Some(bike));
        // Unassigned only when asked.
        assert!(!set_activity_bike(&conn, new, None, EquipmentSetBy::Rule, now, true).unwrap());
    }
}
