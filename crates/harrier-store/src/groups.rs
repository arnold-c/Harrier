//! Activity groups: activities done as one session in parts.

use harrier_core::{ActivityGroup, ActivityId, AthleteId, GroupId, GroupMember};
use rusqlite::{Connection, OptionalExtension, params};

use crate::{Result, StoreError};

/// Saves a new group and its parts. Returns its id.
pub fn insert(conn: &Connection, athlete: AthleteId, g: &ActivityGroup) -> Result<GroupId> {
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "INSERT INTO activity_group (athlete_id, name, kind, notes_md, combined_id)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![athlete, g.name, g.kind, g.notes_md, g.combined_id],
    )?;
    let id = tx.last_insert_rowid();
    save_members(&tx, id, &g.members)?;
    tx.commit()?;
    Ok(id)
}

/// Saves a group's name, kind, notes and parts.
pub fn update(conn: &Connection, id: GroupId, g: &ActivityGroup) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    let changed = tx.execute(
        "UPDATE activity_group SET name = ?2, kind = ?3, notes_md = ?4 WHERE id = ?1",
        params![id, g.name, g.kind, g.notes_md],
    )?;
    if changed == 0 {
        return Err(StoreError::NotFound(format!("activity group {id}")));
    }
    tx.execute(
        "DELETE FROM activity_group_member WHERE group_id = ?1",
        [id],
    )?;
    save_members(&tx, id, &g.members)?;
    tx.commit()?;
    Ok(())
}

fn save_members(conn: &Connection, id: GroupId, members: &[GroupMember]) -> Result<()> {
    let mut stmt = conn.prepare(
        "INSERT INTO activity_group_member (group_id, position, role, label, activity_id, duration_s)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )?;
    for (i, m) in members.iter().enumerate() {
        stmt.execute(params![
            id,
            i as i64,
            m.role.as_str(),
            m.label,
            m.activity_id,
            m.duration_s
        ])?;
    }
    Ok(())
}

/// Sets the activity built from the group's parts.
pub fn set_combined(conn: &Connection, id: GroupId, combined: Option<ActivityId>) -> Result<()> {
    conn.execute(
        "UPDATE activity_group SET combined_id = ?2 WHERE id = ?1",
        params![id, combined],
    )?;
    Ok(())
}

/// Deletes the group; its activities stay.
pub fn delete(conn: &Connection, id: GroupId) -> Result<()> {
    conn.execute("DELETE FROM activity_group WHERE id = ?1", [id])?;
    Ok(())
}

pub fn get(conn: &Connection, id: GroupId) -> Result<ActivityGroup> {
    let mut stmt = conn.prepare(
        "SELECT id, name, kind, notes_md, combined_id FROM activity_group WHERE id = ?1",
    )?;
    let group = stmt
        .query_row([id], header)
        .optional()?
        .ok_or_else(|| StoreError::NotFound(format!("activity group {id}")))?;
    with_members(conn, group)
}

/// Every group of the athlete, the latest first.
pub fn list(conn: &Connection, athlete: AthleteId) -> Result<Vec<ActivityGroup>> {
    let mut stmt = conn.prepare(
        "SELECT g.id, g.name, g.kind, g.notes_md, g.combined_id FROM activity_group g
         WHERE g.athlete_id = ?1
         ORDER BY (SELECT MIN(a.start_utc) FROM activity_group_member m
                   JOIN activity a ON a.id = m.activity_id WHERE m.group_id = g.id) DESC, g.id DESC",
    )?;
    let headers = stmt
        .query_map([athlete], header)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    headers.into_iter().map(|g| with_members(conn, g)).collect()
}

/// The group an activity is a part of.
pub fn of_member(conn: &Connection, activity: ActivityId) -> Result<Option<GroupId>> {
    Ok(conn
        .query_row(
            "SELECT group_id FROM activity_group_member WHERE activity_id = ?1",
            [activity],
            |r| r.get(0),
        )
        .optional()?)
}

/// The group whose combined activity this is.
pub fn of_combined(conn: &Connection, activity: ActivityId) -> Result<Option<GroupId>> {
    Ok(conn
        .query_row(
            "SELECT id FROM activity_group WHERE combined_id = ?1",
            [activity],
            |r| r.get(0),
        )
        .optional()?)
}

fn header(r: &rusqlite::Row) -> rusqlite::Result<ActivityGroup> {
    Ok(ActivityGroup {
        id: Some(r.get(0)?),
        name: r.get(1)?,
        kind: r.get(2)?,
        notes_md: r.get(3)?,
        members: Vec::new(),
        combined_id: r.get(4)?,
    })
}

fn with_members(conn: &Connection, mut g: ActivityGroup) -> Result<ActivityGroup> {
    let mut stmt = conn.prepare(
        "SELECT role, label, activity_id, duration_s FROM activity_group_member
         WHERE group_id = ?1 ORDER BY position",
    )?;
    let rows = stmt.query_map([g.id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, Option<i64>>(2)?,
            r.get::<_, Option<f64>>(3)?,
        ))
    })?;
    g.members = rows
        .map(|row| {
            let (role, label, activity_id, duration_s) = row?;
            Ok(GroupMember {
                role: role.parse()?,
                label,
                activity_id,
                duration_s,
            })
        })
        .collect::<Result<_>>()?;
    Ok(g)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activities;
    use chrono::{TimeZone, Utc};
    use harrier_core::{MemberRole, Sport};

    fn group(members: Vec<GroupMember>) -> ActivityGroup {
        ActivityGroup {
            id: None,
            name: "Sprint tri".into(),
            kind: "triathlon".into(),
            notes_md: String::new(),
            members,
            combined_id: None,
        }
    }

    #[test]
    fn keeps_parts_in_order_and_drops_deleted_activities() {
        let conn = crate::open_in_memory().unwrap();
        let t = Utc.with_ymd_and_hms(2025, 6, 1, 7, 0, 0).unwrap();
        let swim = activities::insert(&conn, &activities::tests::sample(t, Sport::Swim)).unwrap();
        let later = t + chrono::Duration::hours(1);
        let bike =
            activities::insert(&conn, &activities::tests::sample(later, Sport::Bike)).unwrap();
        let g = group(vec![
            GroupMember::recorded(MemberRole::Leg, swim),
            GroupMember::timed(MemberRole::Transition, 95.0),
            GroupMember::recorded(MemberRole::Leg, bike),
        ]);
        let id = insert(&conn, 1, &g).unwrap();
        assert_eq!(get(&conn, id).unwrap().members, g.members);
        assert_eq!(of_member(&conn, bike).unwrap(), Some(id));
        assert_eq!(list(&conn, 1).unwrap().len(), 1);

        // An activity is part of one group only.
        assert!(
            insert(
                &conn,
                1,
                &group(vec![GroupMember::recorded(MemberRole::Leg, swim)])
            )
            .is_err()
        );

        activities::delete(&conn, swim).unwrap();
        let roles: Vec<_> = get(&conn, id)
            .unwrap()
            .members
            .iter()
            .map(|m| m.role)
            .collect();
        assert_eq!(roles, [MemberRole::Transition, MemberRole::Leg]);

        let mut renamed = get(&conn, id).unwrap();
        renamed.name = "Club sprint".into();
        renamed.members.remove(0);
        update(&conn, id, &renamed).unwrap();
        assert_eq!(get(&conn, id).unwrap(), renamed);

        delete(&conn, id).unwrap();
        assert!(get(&conn, id).is_err());
        assert_eq!(of_member(&conn, bike).unwrap(), None);
    }
}
