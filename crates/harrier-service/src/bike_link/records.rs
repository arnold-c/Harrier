//! The link's side in Harrier's library: offering this app's changes,
//! taking bike maintenance's, acknowledgements, conflicts and bikes to
//! review. Mirrors bike maintenance's `src/store/link.rs`.

use chrono::{DateTime, Duration, Utc};
use harrier_core::{
    Activity, ActivityId, AthleteId, BIKE_CATEGORY, Equipment, EquipmentId, EquipmentSetBy, Sport,
};
use harrier_store::equipment::{self, EquipmentInput};
use harrier_store::rusqlite::{self, OptionalExtension, params};
use harrier_store::{Connection, activities, bike_link};

use super::protocol::{
    ActivityKey, Assignment, AssignmentResult, BikeOutcome, BikeResult, Changes, Decision,
    LinkBike, Outcome, Results, Summary, decide,
};
use crate::equipment::unassign_outside;
use crate::{Result, ServiceError};

/// Activities the other app could not match are offered again after this.
const UNMATCHED_RETRY_HOURS: i64 = 1;
/// Activities starting this close, with similar moving times, are the same.
const MATCH_SECONDS: i64 = 120;

fn time(seconds: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(seconds, 0).unwrap_or_default()
}

#[derive(Debug, Clone, Default)]
struct LinkRow {
    peer_id: String,
    synced_known: bool,
    synced_bike: Option<String>,
    force_send: bool,
    unmatched_at: Option<DateTime<Utc>>,
    /// A bike bike maintenance holds for review: not offered again while
    /// kept.
    held: Option<Option<String>>,
}

fn link_row(conn: &Connection, id: ActivityId) -> Result<LinkRow> {
    Ok(conn
        .query_row(
            "SELECT peer_id, synced_known, synced_bike, force_send, unmatched_at, held_known,
               held_bike
             FROM bike_link_activity WHERE activity_id = ?1",
            [id],
            |r| {
                Ok(LinkRow {
                    peer_id: r.get(0)?,
                    synced_known: r.get(1)?,
                    synced_bike: r.get(2)?,
                    force_send: r.get(3)?,
                    unmatched_at: r.get::<_, Option<i64>>(4)?.map(time),
                    held: r
                        .get::<_, bool>(5)?
                        .then(|| r.get::<_, Option<String>>(6))
                        .transpose()?,
                })
            },
        )
        .optional()?
        .unwrap_or_default())
}

/// Records bike maintenance's id for an activity.
fn note_peer(conn: &Connection, id: ActivityId, key: &ActivityKey) -> Result<()> {
    bike_link::ensure(conn, id)?;
    if let Some(peer) = key.bikemaintenance_id.as_deref().filter(|p| !p.is_empty()) {
        conn.execute(
            "UPDATE bike_link_activity SET peer_id = ?2 WHERE activity_id = ?1",
            params![id, peer],
        )?;
    }
    Ok(())
}

/// Both apps now hold `bike` for the activity; any conflict is over.
fn mark_synced(conn: &Connection, id: ActivityId, bike: Option<&str>) -> Result<()> {
    bike_link::ensure(conn, id)?;
    conn.execute(
        "UPDATE bike_link_activity SET synced_known = 1, synced_bike = ?2, force_send = 0,
           unmatched_at = NULL, held_known = 0, held_bike = NULL WHERE activity_id = ?1",
        params![id, bike],
    )?;
    conn.execute(
        "DELETE FROM bike_link_conflict WHERE activity_id = ?1",
        [id],
    )?;
    Ok(())
}

/// Why an activity waits for review.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ReviewKind {
    /// Both apps chose a bike, and they differ.
    Conflict,
    /// Equipment maintenance changed the bike while Harrier asks first.
    Proposal,
}

impl ReviewKind {
    fn as_str(self) -> &'static str {
        match self {
            ReviewKind::Conflict => "conflict",
            ReviewKind::Proposal => "proposal",
        }
    }

    fn parse(value: &str) -> ReviewKind {
        if value == "proposal" {
            ReviewKind::Proposal
        } else {
            ReviewKind::Conflict
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn record_review(
    conn: &Connection,
    kind: ReviewKind,
    id: ActivityId,
    peer_bike: Option<&str>,
    set_at: DateTime<Utc>,
    set_by: &str,
    now: DateTime<Utc>,
) -> Result<()> {
    conn.execute(
        "INSERT INTO bike_link_conflict (activity_id, peer_bike, peer_set_at, peer_set_by, detected_at, kind)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT (activity_id) DO UPDATE SET peer_bike = excluded.peer_bike,
           peer_set_at = excluded.peer_set_at, peer_set_by = excluded.peer_set_by,
           kind = excluded.kind",
        params![id, peer_bike, set_at.timestamp(), set_by, now.timestamp(), kind.as_str()],
    )?;
    Ok(())
}

/// The link id of the activity's bike, if it has one.
fn bike_link_of(conn: &Connection, activity: ActivityId) -> Result<Option<String>> {
    link_of(conn, equipment::bike_slot(conn, activity)?.equipment_id)
}

fn link_of(conn: &Connection, bike: Option<EquipmentId>) -> Result<Option<String>> {
    Ok(bike
        .map(|id| equipment::get(conn, id))
        .transpose()?
        .map(|b| b.link_id))
}

/// A stored file hash as the link sends it: the whole file's hash and the
/// session's index within it.
fn split_hash(hash: &str) -> (String, u32) {
    match hash.split_once('#') {
        Some((whole, index)) => (whole.to_string(), index.parse().unwrap_or(0)),
        None => (hash.to_string(), 0),
    }
}

/// The library bike ride `key` names: by Harrier's id, by bike
/// maintenance's, by file and session, then by start and a similar moving
/// time.
fn find_activity(
    conn: &Connection,
    athlete: AthleteId,
    key: &ActivityKey,
) -> Result<Option<Activity>> {
    let library_ride = |id: ActivityId| -> Result<Option<Activity>> {
        let found = activities::get(conn, id).ok().filter(|a| {
            a.fields.athlete_id == athlete
                && a.fields.sport == Sport::Bike
                && activities::stage(conn, id).is_ok_and(|s| s == activities::Stage::Library)
        });
        Ok(found)
    };
    if let Some(id) = key.harrier_id.as_deref().and_then(|s| s.parse().ok()) {
        if let Some(found) = library_ride(id)? {
            return Ok(Some(found));
        }
    }
    if let Some(peer) = key.bikemaintenance_id.as_deref().filter(|p| !p.is_empty()) {
        let id: Option<ActivityId> = conn
            .query_row(
                "SELECT activity_id FROM bike_link_activity WHERE peer_id = ?1",
                [peer],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(found) = id.map(library_ride).transpose()?.flatten() {
            return Ok(Some(found));
        }
    }
    if let Some(hash) = key.file_hash.as_deref().filter(|h| !h.is_empty()) {
        let stored = if key.index == 0 {
            vec![hash.to_string(), format!("{hash}#0")]
        } else {
            vec![format!("{hash}#{}", key.index)]
        };
        for stored in stored {
            if let Some(id) = activities::find_by_hash(conn, athlete, &stored)? {
                if let Some(found) = library_ride(id)? {
                    return Ok(Some(found));
                }
            }
        }
    }
    let start = key.started_at.timestamp();
    let near: Vec<ActivityId> = conn
        .prepare(
            "SELECT id FROM activity WHERE athlete_id = ?1 AND staged = 0 AND sport = 'bike'
               AND start_utc BETWEEN ?2 AND ?3 ORDER BY ABS(start_utc - ?4)",
        )?
        .query_map(
            params![athlete, start - MATCH_SECONDS, start + MATCH_SECONDS, start],
            |r| r.get(0),
        )?
        .collect::<rusqlite::Result<_>>()?;
    for id in near {
        let a = activities::get(conn, id)?;
        let (ours, theirs) = (a.fields.moving_s, key.duration_s);
        if ours <= 0.0 || theirs <= 0.0 || (0.75..=1.0 / 0.75).contains(&(ours / theirs)) {
            return Ok(Some(a));
        }
    }
    Ok(None)
}

/// Harrier's summary of an activity for bike maintenance's reviews.
pub(crate) fn summary(conn: &Connection, a: &Activity) -> Result<Summary> {
    let metrics = harrier_store::metrics::for_activity(conn, a.id)?;
    let f = &a.fields;
    Ok(Summary {
        name: f.name.clone(),
        started_at: f.start_utc,
        distance_m: f.distance_m,
        moving_s: f.moving_s,
        avg_speed_mps: metrics.get("avg_speed").copied().or_else(|| {
            f.distance_m
                .filter(|_| f.moving_s > 0.0)
                .map(|d| d / f.moving_s)
        }),
        avg_hr: metrics.get("avg_hr").copied(),
        avg_power: metrics.get("avg_power").copied(),
        sub_sport: f.sub_sport.clone(),
        device: f.device.clone(),
    })
}

fn key_of(a: &Activity, row: &LinkRow) -> ActivityKey {
    let (file_hash, index) = a
        .fields
        .file_hash
        .as_deref()
        .map(split_hash)
        .map_or((None, 0), |(h, i)| (Some(h), i));
    ActivityKey {
        harrier_id: Some(a.id.to_string()),
        bikemaintenance_id: Some(row.peer_id.clone()).filter(|p| !p.is_empty()),
        file_hash,
        index,
        started_at: a.fields.start_utc,
        duration_s: a.fields.moving_s,
        distance_m: a.fields.distance_m,
    }
}

fn link_bike(b: &Equipment) -> LinkBike {
    LinkBike {
        link_id: b.link_id.clone(),
        name: b.name.clone(),
        bike_type: b.equipment_type.clone(),
        purchased_at: b.purchased_at,
        retired_at: b.retired_at,
        created_at: b.created_at,
        updated_at: b.updated_at,
    }
}

fn input_of(incoming: &LinkBike) -> Result<EquipmentInput> {
    Ok(EquipmentInput {
        name: incoming.name.clone(),
        sport: Sport::Bike,
        category: BIKE_CATEGORY.into(),
        equipment_type: incoming.bike_type.clone(),
        purchased_at: incoming.purchased_at,
        retired_at: incoming.retired_at,
    }
    .tidy()?)
}

/// Takes a bike's details from bike maintenance; rides outside its dates
/// lose it, as they do when the rider changes them.
fn apply_bike_details(conn: &Connection, local: &Equipment, incoming: &LinkBike) -> Result<()> {
    equipment::update(conn, local.id, &input_of(incoming)?, incoming.updated_at)?;
    equipment::set_link_synced_at(conn, local.id, incoming.updated_at)?;
    unassign_outside(conn, &equipment::get(conn, local.id)?, Utc::now())?;
    Ok(())
}

/// Renames a link id wherever the link records it.
fn relink(conn: &Connection, from: &str, to: &str) -> Result<()> {
    conn.execute(
        "UPDATE equipment SET link_id = ?2 WHERE link_id = ?1",
        params![from, to],
    )?;
    conn.execute(
        "UPDATE bike_link_activity SET synced_bike = ?2 WHERE synced_bike = ?1",
        params![from, to],
    )?;
    conn.execute(
        "UPDATE bike_link_conflict SET peer_bike = ?2 WHERE peer_bike = ?1",
        params![from, to],
    )?;
    Ok(())
}

pub(crate) fn receive_bike(
    conn: &Connection,
    athlete: AthleteId,
    incoming: &LinkBike,
) -> Result<BikeResult> {
    let result = |outcome| BikeResult {
        link_id: incoming.link_id.clone(),
        updated_at: incoming.updated_at,
        outcome,
    };
    if let Some(local) = equipment::by_link(conn, &incoming.link_id)? {
        if incoming.updated_at > local.updated_at {
            apply_bike_details(conn, &local, incoming)?;
        } else if equipment::link_synced_at(conn, local.id)?.is_none() {
            equipment::set_link_synced_at(conn, local.id, incoming.updated_at)?;
        }
        return Ok(result(BikeOutcome::Updated));
    }
    if bike_link::is_dismissed(conn, &incoming.link_id)? {
        return Ok(result(BikeOutcome::Dismissed));
    }
    let mut duplicate = None;
    for b in equipment::list(conn, athlete)?
        .into_iter()
        .filter(Equipment::is_bike)
    {
        if equipment::link_synced_at(conn, b.id)?.is_none()
            && b.duplicated_by(&incoming.name, incoming.start())
        {
            duplicate = Some(b);
            break;
        }
    }
    if let Some(local) = duplicate {
        relink(conn, &local.link_id, &incoming.link_id)?;
        if incoming.updated_at > local.updated_at {
            apply_bike_details(conn, &local, incoming)?;
        } else {
            equipment::set_link_synced_at(conn, local.id, incoming.updated_at)?;
        }
        return Ok(result(BikeOutcome::Linked {
            former_link_id: local.link_id,
        }));
    }
    let id = equipment::insert(
        conn,
        athlete,
        &input_of(incoming)?,
        &incoming.link_id,
        true,
        incoming.created_at,
        incoming.updated_at,
    )?;
    equipment::set_link_synced_at(conn, id, incoming.updated_at)?;
    Ok(result(BikeOutcome::Created))
}

pub(crate) fn receive_assignment(
    conn: &Connection,
    athlete: AthleteId,
    a: &Assignment,
    ask_first: bool,
    now: DateTime<Utc>,
) -> Result<AssignmentResult> {
    let result = |outcome, summary| AssignmentResult {
        activity: a.activity.clone(),
        sent: a.bike.clone(),
        outcome,
        summary,
    };
    let Some(activity) = find_activity(conn, athlete, &a.activity)? else {
        return Ok(result(Outcome::Unmatched, None));
    };
    note_peer(conn, activity.id, &a.activity)?;
    let ours = Some(summary(conn, &activity)?);
    let incoming = match a.bike.as_deref() {
        None => None,
        Some(link) => match equipment::by_link(conn, link)?.filter(Equipment::is_bike) {
            Some(b) => Some(b),
            None => return Ok(result(Outcome::UnknownBike, ours)),
        },
    };
    let state = equipment::bike_slot(conn, activity.id)?;
    let local = link_of(conn, state.equipment_id)?;
    let decided = state.set_at.is_some() || link_row(conn, activity.id)?.synced_known;
    Ok(
        match decide(
            local.as_deref(),
            decided,
            a.bike.as_deref(),
            a.base_known,
            a.base.as_deref(),
        ) {
            Decision::Agree => {
                mark_synced(conn, activity.id, local.as_deref())?;
                result(Outcome::Agreed, ours)
            }
            Decision::Apply if ask_first => {
                record_review(
                    conn,
                    ReviewKind::Proposal,
                    activity.id,
                    a.bike.as_deref(),
                    a.set_at,
                    &a.set_by,
                    now,
                )?;
                result(Outcome::Proposed, ours)
            }
            Decision::Apply => {
                equipment::set_slot(
                    conn,
                    activity.id,
                    BIKE_CATEGORY,
                    incoming.map(|b| b.id),
                    EquipmentSetBy::Link,
                    now,
                    false,
                )?;
                mark_synced(conn, activity.id, a.bike.as_deref())?;
                result(Outcome::Applied, ours)
            }
            Decision::Conflict => {
                record_review(
                    conn,
                    ReviewKind::Conflict,
                    activity.id,
                    a.bike.as_deref(),
                    a.set_at,
                    &a.set_by,
                    now,
                )?;
                result(
                    Outcome::Conflict {
                        bike: local,
                        set_at: state.set_at,
                        set_by: state
                            .set_by
                            .map(|b| b.as_str().to_string())
                            .unwrap_or_default(),
                    },
                    ours,
                )
            }
        },
    )
}

/// Takes bike maintenance's changes and says what became of each; with
/// `ask_first`, changes that would apply wait for review as proposals.
pub(crate) fn receive(
    conn: &Connection,
    athlete: AthleteId,
    incoming: &Changes,
    ask_first: bool,
    now: DateTime<Utc>,
) -> Result<Results> {
    let tx = conn.unchecked_transaction()?;
    let bikes = incoming
        .bikes
        .iter()
        .map(|b| receive_bike(&tx, athlete, b))
        .collect::<Result<_>>()?;
    let assignments = incoming
        .assignments
        .iter()
        .map(|a| receive_assignment(&tx, athlete, a, ask_first, now))
        .collect::<Result<_>>()?;
    tx.commit()?;
    Ok(Results { bikes, assignments })
}

/// Harrier's changes bike maintenance has not acknowledged.
pub(crate) fn changes(
    conn: &Connection,
    athlete: AthleteId,
    now: DateTime<Utc>,
) -> Result<Changes> {
    let mut unsynced = Vec::new();
    for b in equipment::list(conn, athlete)?
        .into_iter()
        .filter(Equipment::is_bike)
    {
        if equipment::link_synced_at(conn, b.id)?.is_none_or(|at| b.updated_at > at) {
            unsynced.push(link_bike(&b));
        }
    }
    let candidates: Vec<ActivityId> = conn
        .prepare(
            "SELECT id FROM activity WHERE athlete_id = ?1 AND staged = 0 AND sport = 'bike'
               AND (id IN (SELECT activity_id FROM activity_equipment
                           WHERE category = 'bike' AND equipment_id IS NOT NULL)
                    OR id IN (SELECT activity_id FROM bike_link_activity))
               AND id NOT IN (SELECT activity_id FROM bike_link_conflict)
             ORDER BY start_utc",
        )?
        .query_map([athlete], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut assignments = Vec::new();
    for id in candidates {
        let a = activities::get(conn, id)?;
        let row = link_row(conn, id)?;
        let state = equipment::bike_slot(conn, id)?;
        let local = link_of(conn, state.equipment_id)?;
        let changed = if row.synced_known {
            local != row.synced_bike
        } else {
            local.is_some()
        };
        let retry_due = row
            .unmatched_at
            .is_none_or(|at| now - at >= Duration::hours(UNMATCHED_RETRY_HOURS));
        // Equipment maintenance is deciding on this bike; a different one is
        // sent anew.
        let held = row.held.as_ref() == Some(&local);
        if !(row.force_send || (changed && retry_due && !held)) {
            continue;
        }
        assignments.push(Assignment {
            activity: key_of(&a, &row),
            bike: local,
            base_known: row.synced_known,
            base: row.synced_bike.clone(),
            set_at: state.set_at.unwrap_or(now),
            set_by: state
                .set_by
                .map(|b| b.as_str().to_string())
                .unwrap_or_default(),
            summary: Some(summary(conn, &a)?),
        });
    }
    Ok(Changes {
        bikes: unsynced,
        assignments,
    })
}

/// Takes what became of Harrier's changes, as bike maintenance answered a
/// push.
pub(crate) fn acknowledge(
    conn: &Connection,
    athlete: AthleteId,
    results: &Results,
    now: DateTime<Utc>,
) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    for r in &results.bikes {
        if let Some(b) = equipment::by_link(&tx, &r.link_id)? {
            if b.updated_at.timestamp() == r.updated_at.timestamp() {
                equipment::set_link_synced_at(&tx, b.id, r.updated_at)?;
            }
        }
    }
    for r in &results.assignments {
        let Some(a) = find_activity(&tx, athlete, &r.activity)? else {
            continue;
        };
        note_peer(&tx, a.id, &r.activity)?;
        match &r.outcome {
            Outcome::Applied | Outcome::Agreed => {
                let local = bike_link_of(&tx, a.id)?;
                if local == r.sent {
                    mark_synced(&tx, a.id, local.as_deref())?;
                }
            }
            Outcome::Conflict {
                bike,
                set_at,
                set_by,
            } => {
                record_review(
                    &tx,
                    ReviewKind::Conflict,
                    a.id,
                    bike.as_deref(),
                    set_at.unwrap_or(now),
                    set_by,
                    now,
                )?;
            }
            Outcome::Proposed => {
                tx.execute(
                    "UPDATE bike_link_activity SET held_known = 1, held_bike = ?2 WHERE activity_id = ?1",
                    params![a.id, r.sent],
                )?;
            }
            Outcome::Unmatched | Outcome::UnknownBike => {
                tx.execute(
                    "UPDATE bike_link_activity SET unmatched_at = ?2 WHERE activity_id = ?1",
                    params![a.id, now.timestamp()],
                )?;
            }
        }
    }
    tx.commit()?;
    Ok(())
}

/// An activity whose bike differs from bike maintenance's: a conflict, or
/// bike maintenance's proposal while Harrier asks first.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize, specta::Type)]
pub struct BikeConflict {
    pub kind: ReviewKind,
    pub activity: Activity,
    /// Equipment maintenance's bike, as a bike here; `None` for no bike or one
    /// not here (yet).
    pub bikemaintenance_bike_id: Option<EquipmentId>,
    /// Whether bike maintenance gave the activity a bike at all.
    pub bikemaintenance_has_bike: bool,
    pub bikemaintenance_set_at: DateTime<Utc>,
    pub bikemaintenance_set_by: String,
    pub detected_at: DateTime<Utc>,
}

pub(crate) fn conflicts(conn: &Connection, athlete: AthleteId) -> Result<Vec<BikeConflict>> {
    type Row = (ActivityId, Option<String>, i64, String, i64, String);
    let rows: Vec<Row> = conn
        .prepare(
            "SELECT c.activity_id, c.peer_bike, c.peer_set_at, c.peer_set_by, c.detected_at, c.kind
             FROM bike_link_conflict c JOIN activity a ON a.id = c.activity_id
             WHERE a.athlete_id = ?1 ORDER BY a.start_utc DESC",
        )?
        .query_map([athlete], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    rows.into_iter()
        .map(|(id, peer_bike, set_at, set_by, detected_at, kind)| {
            Ok(BikeConflict {
                kind: ReviewKind::parse(&kind),
                activity: activities::get(conn, id)?,
                bikemaintenance_bike_id: peer_bike
                    .as_deref()
                    .map(|link| equipment::by_link(conn, link))
                    .transpose()?
                    .flatten()
                    .map(|b| b.id),
                bikemaintenance_has_bike: peer_bike.is_some(),
                bikemaintenance_set_at: time(set_at),
                bikemaintenance_set_by: set_by,
                detected_at: time(detected_at),
            })
        })
        .collect()
}

/// Which app's bike a resolved conflict keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum Keep {
    Harrier,
    Bikemaintenance,
}

/// Settles a conflict with one app's bike, or accepts (keeping bike
/// maintenance's) or declines a proposal; the next sync tells bike
/// maintenance, which clears its copy or stops holding the activity.
pub(crate) fn resolve(
    conn: &Connection,
    activity: ActivityId,
    keep: Keep,
    now: DateTime<Utc>,
) -> Result<()> {
    let tx = conn.unchecked_transaction()?;
    resolve_in(&tx, activity, keep, now)?;
    tx.commit()?;
    Ok(())
}

/// Accepts or declines every proposal from bike maintenance; returns how
/// many.
pub(crate) fn resolve_proposals(
    conn: &Connection,
    athlete: AthleteId,
    keep: Keep,
    now: DateTime<Utc>,
) -> Result<usize> {
    let tx = conn.unchecked_transaction()?;
    let ids: Vec<ActivityId> = tx
        .prepare(
            "SELECT c.activity_id FROM bike_link_conflict c JOIN activity a ON a.id = c.activity_id
             WHERE a.athlete_id = ?1 AND c.kind = 'proposal'",
        )?
        .query_map([athlete], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for id in &ids {
        resolve_in(&tx, *id, keep, now)?;
    }
    tx.commit()?;
    Ok(ids.len())
}

/// For a conflict, both now take bike maintenance's bike as agreed, so
/// keeping Harrier's sends it as a change from that, and keeping bike
/// maintenance's is confirmed to it. Declining a proposal (keeping
/// Harrier's) leaves both apps as they are: bike maintenance keeps holding
/// its bike, and either app's next change syncs.
fn resolve_in(tx: &Connection, activity: ActivityId, keep: Keep, now: DateTime<Utc>) -> Result<()> {
    let (peer_bike, kind): (Option<String>, String) = tx
        .query_row(
            "SELECT peer_bike, kind FROM bike_link_conflict WHERE activity_id = ?1",
            [activity],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?
        .ok_or_else(|| {
            ServiceError::Invalid(format!("activity {activity} has no bike conflict"))
        })?;
    if ReviewKind::parse(&kind) == ReviewKind::Proposal && keep == Keep::Harrier {
        tx.execute(
            "DELETE FROM bike_link_conflict WHERE activity_id = ?1",
            [activity],
        )?;
        return Ok(());
    }
    bike_link::ensure(tx, activity)?;
    if keep == Keep::Bikemaintenance {
        let bike = match peer_bike.as_deref() {
            None => None,
            Some(link) => Some(
                equipment::by_link(tx, link)?
                    .ok_or_else(|| {
                        ServiceError::Invalid(
                            "bike maintenance's bike is not here yet; accept it first".into(),
                        )
                    })?
                    .id,
            ),
        };
        equipment::set_slot(
            tx,
            activity,
            BIKE_CATEGORY,
            bike,
            EquipmentSetBy::User,
            now,
            false,
        )?;
    }
    tx.execute(
        "UPDATE bike_link_activity SET synced_known = 1, synced_bike = ?2, force_send = ?3,
           unmatched_at = NULL, held_known = 0, held_bike = NULL WHERE activity_id = ?1",
        params![activity, peer_bike, keep == Keep::Bikemaintenance],
    )?;
    tx.execute(
        "DELETE FROM bike_link_conflict WHERE activity_id = ?1",
        [activity],
    )?;
    Ok(())
}

/// Bikes waiting for review, activities in conflict, and bike
/// maintenance's proposals.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize, specta::Type,
)]
pub struct LinkCounts {
    pub bikes_to_review: u32,
    pub conflicts: u32,
    pub proposals: u32,
}

pub(crate) fn counts(conn: &Connection, athlete: AthleteId) -> Result<LinkCounts> {
    Ok(LinkCounts {
        bikes_to_review: conn.query_row(
            "SELECT COUNT(*) FROM equipment WHERE athlete_id = ?1 AND review = 1",
            [athlete],
            |r| r.get(0),
        )?,
        conflicts: conn.query_row(
            "SELECT COUNT(*) FROM bike_link_conflict c JOIN activity a ON a.id = c.activity_id
             WHERE a.athlete_id = ?1 AND c.kind = 'conflict'",
            [athlete],
            |r| r.get(0),
        )?,
        proposals: conn.query_row(
            "SELECT COUNT(*) FROM bike_link_conflict c JOIN activity a ON a.id = c.activity_id
             WHERE a.athlete_id = ?1 AND c.kind = 'proposal'",
            [athlete],
            |r| r.get(0),
        )?,
    })
}

fn bike_to_review(conn: &Connection, athlete: AthleteId, id: EquipmentId) -> Result<Equipment> {
    let b = equipment::get(conn, id)?;
    if b.athlete_id != athlete || !b.review {
        return Err(ServiceError::Invalid(format!(
            "“{}” is not waiting for review",
            b.name
        )));
    }
    Ok(b)
}

/// Keeps a bike from bike maintenance.
pub(crate) fn accept(conn: &Connection, athlete: AthleteId, id: EquipmentId) -> Result<()> {
    bike_to_review(conn, athlete, id)?;
    Ok(equipment::set_review(conn, id, false)?)
}

/// Takes a bike from bike maintenance as `into`, a bike of Harrier's not
/// yet linked, which gets its rides and link id and sends its own details.
pub(crate) fn merge(
    conn: &Connection,
    athlete: AthleteId,
    id: EquipmentId,
    into: EquipmentId,
) -> Result<()> {
    let incoming = bike_to_review(conn, athlete, id)?;
    let target = equipment::get(conn, into)?;
    if target.athlete_id != athlete
        || !target.is_bike()
        || target.review
        || equipment::link_synced_at(conn, into)?.is_some()
    {
        return Err(ServiceError::Invalid(
            "merge into one of your bikes that is not yet linked to bike maintenance".into(),
        ));
    }
    let tx = conn.unchecked_transaction()?;
    equipment::move_activities(&tx, id, into)?;
    equipment::delete(&tx, id)?;
    equipment::set_link_id(&tx, into, &incoming.link_id)?;
    tx.execute(
        "UPDATE equipment SET updated_at = ?2 WHERE id = ?1",
        params![into, Utc::now().timestamp()],
    )?;
    tx.commit()?;
    Ok(())
}

/// Deletes a bike from bike maintenance and remembers not to create it
/// again; its rides here lose it without telling bike maintenance.
pub(crate) fn dismiss(conn: &Connection, athlete: AthleteId, id: EquipmentId) -> Result<()> {
    let b = bike_to_review(conn, athlete, id)?;
    let tx = conn.unchecked_transaction()?;
    for ride in equipment::activities_with(&tx, id)? {
        bike_link::forget_agreement(&tx, ride)?;
    }
    bike_link::dismiss(&tx, &b.link_id, Utc::now())?;
    equipment::delete(&tx, id)?;
    tx.commit()?;
    Ok(())
}
