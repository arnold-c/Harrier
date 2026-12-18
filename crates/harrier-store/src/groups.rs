//! Activity groups: activities done as one session in parts.

use harrier_core::{
    ActivityGroup, ActivityId, ActivityPart, AthleteId, GroupId, GroupMember, Sport,
};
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

/// The name of the group an activity is a part of.
pub fn name_of_member(conn: &Connection, activity: ActivityId) -> Result<Option<String>> {
    Ok(conn
        .query_row(
            "SELECT g.name FROM activity_group_member m
             JOIN activity_group g ON g.id = m.group_id WHERE m.activity_id = ?1",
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

/// Saves where each part lies in a combined activity, replacing any.
pub fn save_parts(conn: &Connection, activity: ActivityId, parts: &[ActivityPart]) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "DELETE FROM activity_part WHERE activity_id = ?1",
        [activity],
    )?;
    {
        let mut stmt = tx.prepare(
            "INSERT INTO activity_part (activity_id, idx, start_s, end_s, name, role, part_activity_id, sport)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )?;
        for p in parts {
            stmt.execute(params![
                activity,
                p.idx,
                p.start_s,
                p.end_s,
                p.name,
                p.role.as_str(),
                p.activity_id,
                p.sport.map(|s| s.as_str())
            ])?;
        }
    }
    tx.commit()?;
    Ok(())
}

/// Where each part lies in a combined activity, in order; empty for any
/// other activity.
pub fn parts(conn: &Connection, activity: ActivityId) -> Result<Vec<ActivityPart>> {
    let mut stmt = conn.prepare(
        "SELECT idx, start_s, end_s, name, role, part_activity_id, sport FROM activity_part
         WHERE activity_id = ?1 ORDER BY idx",
    )?;
    let rows = stmt.query_map([activity], |r| {
        Ok((
            r.get::<_, u32>(0)?,
            r.get::<_, f64>(1)?,
            r.get::<_, f64>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, Option<i64>>(5)?,
            r.get::<_, Option<String>>(6)?,
        ))
    })?;
    rows.map(|row| {
        let (idx, start_s, end_s, name, role, activity_id, sport) = row?;
        Ok(ActivityPart {
            idx,
            start_s,
            end_s,
            name,
            role: role.parse()?,
            activity_id,
            sport: sport.map(|s| s.parse::<Sport>()).transpose()?,
        })
    })
    .collect()
}

/// Groups whose combined activity has no parts saved, as built before
/// parts were.
pub fn without_parts(conn: &Connection, athlete: AthleteId) -> Result<Vec<GroupId>> {
    let mut stmt = conn.prepare(
        "SELECT g.id FROM activity_group g WHERE g.athlete_id = ?1
           AND NOT EXISTS (SELECT 1 FROM activity_part p WHERE p.activity_id = g.combined_id)",
    )?;
    let ids = stmt
        .query_map([athlete], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(ids)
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

    #[test]
    fn saves_parts_of_a_combined_activity() {
        let conn = crate::open_in_memory().unwrap();
        let t = Utc.with_ymd_and_hms(2025, 6, 1, 7, 0, 0).unwrap();
        let bike = activities::insert(&conn, &activities::tests::sample(t, Sport::Bike)).unwrap();
        let later = t + chrono::Duration::hours(2);
        let combined =
            activities::insert(&conn, &activities::tests::sample(later, Sport::Other)).unwrap();
        let id = insert(
            &conn,
            1,
            &group(vec![GroupMember::recorded(MemberRole::Leg, bike)]),
        )
        .unwrap();
        set_combined(&conn, id, Some(combined)).unwrap();
        assert_eq!(without_parts(&conn, 1).unwrap(), [id]);
        let parts = vec![
            ActivityPart {
                idx: 0,
                start_s: 0.0,
                end_s: 3600.0,
                name: "Bike".into(),
                role: MemberRole::Leg,
                activity_id: Some(bike),
                sport: Some(Sport::Bike),
            },
            ActivityPart {
                idx: 1,
                start_s: 3600.0,
                end_s: 3690.0,
                name: "Transition".into(),
                role: MemberRole::Transition,
                activity_id: None,
                sport: None,
            },
        ];
        save_parts(&conn, combined, &parts).unwrap();
        assert_eq!(super::parts(&conn, combined).unwrap(), parts);
        assert!(without_parts(&conn, 1).unwrap().is_empty());
        activities::delete(&conn, combined).unwrap();
        assert!(super::parts(&conn, combined).unwrap().is_empty());
    }
}
