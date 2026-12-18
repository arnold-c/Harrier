//! Activity groups: activities done as one session in parts, such as a
//! triathlon's legs and transitions. The parts stay activities of their
//! own, with their own pages, curves and load. A group lists them in order,
//! times parts with no recording, and keeps a combined activity built from
//! them, outside the library, for its own page.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use harrier_core::{
    Activity, ActivityGroup, ActivityId, ActivityPart, GroupId, GroupMember, MemberRole, RawPart,
    Sport,
};
use harrier_store::activities::{self, Stage};
use harrier_store::groups as repo;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::import::{ImportOutcome, ImportReport, insert};
use crate::merge::{LapSource, MAX_MERGED_S, MergeMode, Part, assemble, seconds_between};
use crate::{Library, Result, ServiceError};

/// The sub-sport of an activity that is a transition between legs.
pub const TRANSITION: &str = "transition";

/// A group with its combined activity's summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct GroupView {
    pub group: ActivityGroup,
    /// When it started, how long it took and how far it went; `None` until
    /// built.
    pub combined: Option<Activity>,
    /// Each part's activity, beside `group.members`; `None` for a part with
    /// no recording.
    pub parts: Vec<Option<Activity>>,
}

impl Library {
    /// Every group, the latest first.
    pub fn activity_groups(&self) -> Result<Vec<GroupView>> {
        let groups = repo::list(&self.conn(), self.athlete())?;
        groups.into_iter().map(|g| self.view(g)).collect()
    }

    pub fn activity_group(&self, id: GroupId) -> Result<GroupView> {
        let g = repo::get(&self.conn(), id)?;
        self.view(g)
    }

    /// The group an activity is a part of, or whose combined activity it is.
    pub fn group_of(&self, activity: ActivityId) -> Result<Option<GroupView>> {
        let conn = self.conn();
        let id = match repo::of_member(&conn, activity)? {
            Some(id) => Some(id),
            None => repo::of_combined(&conn, activity)?,
        };
        drop(conn);
        id.map(|id| self.activity_group(id)).transpose()
    }

    fn view(&self, group: ActivityGroup) -> Result<GroupView> {
        let combined = group.combined_id.map(|id| self.activity(id)).transpose()?;
        let parts = group
            .members
            .iter()
            .map(|m| m.activity_id.map(|id| self.activity(id)).transpose())
            .collect::<Result<_>>()?;
        Ok(GroupView {
            group,
            combined,
            parts,
        })
    }

    /// A group of `ids` in the order they started, each a transition if it
    /// is one, with a transition timed by the gap between two legs that
    /// follow one another after a pause.
    pub fn suggest_group(&self, ids: &[ActivityId]) -> Result<ActivityGroup> {
        let mut parts: Vec<Activity> = ids
            .iter()
            .map(|id| self.activity(*id))
            .collect::<Result<_>>()?;
        parts.sort_by_key(|a| a.fields.start_utc);
        let is_transition = |a: &Activity| a.fields.sub_sport.as_deref() == Some(TRANSITION);
        let mut members = Vec::new();
        for (i, a) in parts.iter().enumerate() {
            if let Some(prev) = i.checked_sub(1).map(|j| &parts[j]) {
                let gap = seconds_between(prev, a) as f64 - prev.fields.duration_s;
                if !is_transition(prev) && !is_transition(a) && gap >= 1.0 {
                    members.push(GroupMember::timed(MemberRole::Transition, gap.round()));
                }
            }
            let role = if is_transition(a) {
                MemberRole::Transition
            } else {
                MemberRole::Leg
            };
            members.push(GroupMember::recorded(role, a.id));
        }
        let legs: Vec<Sport> = parts
            .iter()
            .filter(|a| !is_transition(a))
            .map(|a| a.fields.sport)
            .collect();
        let kind = kind_of(&legs);
        Ok(ActivityGroup {
            id: None,
            name: title(kind),
            kind: kind.into(),
            notes_md: String::new(),
            members,
            combined_id: None,
        })
    }

    /// Saves a new group and builds its combined activity.
    pub fn create_group(&self, g: &ActivityGroup) -> Result<GroupView> {
        self.check_group(g, None)?;
        let id = repo::insert(
            &self.conn(),
            self.athlete(),
            &ActivityGroup {
                combined_id: None,
                ..g.clone()
            },
        )?;
        self.rebuild_group(id)?;
        self.activity_group(id)
    }

    /// Saves a group's name, kind, notes and parts, and builds its combined
    /// activity again.
    pub fn update_group(&self, g: &ActivityGroup) -> Result<GroupView> {
        let id =
            g.id.ok_or_else(|| ServiceError::Invalid("the group has no id".into()))?;
        self.check_group(g, Some(id))?;
        repo::update(&self.conn(), id, g)?;
        self.rebuild_group(id)?;
        self.activity_group(id)
    }

    /// Deletes a group and its combined activity; its parts stay.
    pub fn delete_group(&self, id: GroupId) -> Result<()> {
        let g = repo::get(&self.conn(), id)?;
        repo::delete(&self.conn(), id)?;
        if let Some(combined) = g.combined_id {
            activities::delete(&self.conn(), combined)?;
        }
        Ok(())
    }

    fn check_group(&self, g: &ActivityGroup, id: Option<GroupId>) -> Result<()> {
        let invalid = |m: &str| Err(ServiceError::Invalid(m.into()));
        if g.name.trim().is_empty() {
            return invalid("name the group");
        }
        if g.members.len() < 2 {
            return invalid("a group needs two or more parts");
        }
        if !g.members.iter().any(|m| m.activity_id.is_some()) {
            return invalid("a group needs a recorded part");
        }
        let conn = self.conn();
        for m in &g.members {
            match (m.activity_id, m.duration_s) {
                (Some(a), _) => {
                    match activities::stage(&conn, a)? {
                        Stage::Library | Stage::Review => {}
                        Stage::MergePreview | Stage::Group => {
                            return invalid("only library activities can be grouped");
                        }
                    }
                    if repo::of_member(&conn, a)?.is_some_and(|other| Some(other) != id) {
                        return Err(ServiceError::Invalid(format!(
                            "activity {a} is already part of a group"
                        )));
                    }
                }
                (None, Some(d)) if d > 0.0 && d.is_finite() => {}
                (None, _) => return invalid("a part with no activity needs a duration"),
            }
        }
        let mut seen: Vec<ActivityId> = g.members.iter().filter_map(|m| m.activity_id).collect();
        seen.sort_unstable();
        if seen.windows(2).any(|w| w[0] == w[1]) {
            return invalid("an activity can be in a group once");
        }
        Ok(())
    }

    /// Builds the group's combined activity again from its parts, or drops
    /// the group when no recorded part is left.
    pub(crate) fn rebuild_group(&self, id: GroupId) -> Result<()> {
        let g = repo::get(&self.conn(), id)?;
        let old = g.combined_id;
        if !g.members.iter().any(|m| m.activity_id.is_some()) {
            return self.delete_group(id);
        }
        let parts: Vec<Option<Part>> = g
            .members
            .iter()
            .map(|m| m.activity_id.map(|a| self.load_part(a)).transpose())
            .collect::<Result<_>>()?;
        let slots: Vec<Slot> = g
            .members
            .iter()
            .zip(&parts)
            .map(|(m, p)| match p {
                Some(p) => Slot::Recorded {
                    start: p.activity.fields.start_utc,
                    len: p
                        .streams
                        .len()
                        .max(p.activity.fields.duration_s.round() as usize),
                },
                None => Slot::Timed {
                    len: m.duration_s.unwrap_or(0.0).round().max(0.0) as usize,
                },
            })
            .collect();
        let spans = layout(&slots);
        let total = spans.last().map_or(0, |s| s.1);
        if total as i64 > MAX_MERGED_S {
            return Err(ServiceError::Invalid(format!(
                "a group cannot run over {} hours",
                MAX_MERGED_S / 3600
            )));
        }
        let placed: Vec<(&Part, usize)> = parts
            .iter()
            .zip(&spans)
            .filter_map(|(p, s)| p.as_ref().map(|p| (p, s.0)))
            .collect();
        let mut combined = assemble(
            MergeMode::Join,
            &placed,
            &BTreeMap::new(),
            &LapSource::Each,
            &BTreeMap::new(),
        );
        // The combined activity keeps each part's own laps; where each
        // part lies is saved beside them.
        let part_spans: Vec<ActivityPart> = g
            .members
            .iter()
            .zip(&parts)
            .zip(&spans)
            .enumerate()
            .map(|(i, ((m, p), (start, end)))| {
                let a = p.as_ref().map(|p| &p.activity);
                ActivityPart {
                    idx: i as u32,
                    start_s: *start as f64,
                    end_s: *end as f64,
                    name: member_name(m, a),
                    role: m.role,
                    activity_id: a.map(|a| a.id),
                    sport: a.map(|a| a.fields.sport),
                }
            })
            .collect();
        combined.sets = Vec::new();
        let a = &mut combined.activity;
        a.athlete_id = self.athlete();
        a.name = g.name.clone();
        a.sport = Sport::Other;
        a.sub_sport = Some(g.kind.clone());
        a.duration_s = total as f64;
        a.notes_md = g.notes_md.clone();
        a.keywords = Vec::new();
        a.is_test = false;
        a.edited_fields = Vec::new();
        a.file_hash = None;
        a.source_path = None;
        a.places = crate::places::route_places(&combined.streams);
        let new = insert(&mut self.conn(), &combined, Stage::Group)?;
        repo::save_parts(&self.conn(), new, &part_spans)?;
        repo::set_combined(&self.conn(), id, Some(new))?;
        if let Some(old) = old {
            activities::delete(&self.conn(), old)?;
        }
        self.compute_metrics(new, &self.profile()?)?;
        Ok(())
    }

    /// Where each part of a group lies in its combined activity; empty for
    /// any other activity.
    pub fn activity_parts(&self, activity: ActivityId) -> Result<Vec<ActivityPart>> {
        Ok(repo::parts(&self.conn(), activity)?)
    }

    /// Builds again the groups built before their parts were saved.
    /// Returns how many.
    pub fn rebuild_outdated_groups(&self) -> Result<usize> {
        let ids = repo::without_parts(&self.conn(), self.athlete())?;
        for id in &ids {
            self.rebuild_group(*id)?;
        }
        Ok(ids.len())
    }

    /// Runs `f`, which deletes `ids`, then builds their groups again
    /// without them.
    pub(crate) fn regrouping<T>(
        &self,
        ids: &[ActivityId],
        f: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        let mut groups: Vec<GroupId> = ids
            .iter()
            .map(|id| repo::of_member(&self.conn(), *id))
            .collect::<std::result::Result<Vec<_>, _>>()?
            .into_iter()
            .flatten()
            .collect();
        groups.sort_unstable();
        groups.dedup();
        let out = f()?;
        for g in groups {
            self.rebuild_group(g)?;
        }
        Ok(out)
    }

    /// Groups the parts of a multisport file that were imported, staged or
    /// found in the library, unless any is grouped already.
    pub(crate) fn group_file_parts(
        &self,
        parts: &[Option<RawPart>],
        reports: &[ImportReport],
    ) -> Result<Option<GroupId>> {
        if parts.iter().all(Option::is_none) {
            return Ok(None);
        }
        let mut members = Vec::new();
        for (part, report) in parts.iter().zip(reports) {
            let id = match report.outcome {
                ImportOutcome::Imported { id }
                | ImportOutcome::Replaced { id, .. }
                | ImportOutcome::Staged { id, .. } => id,
                ImportOutcome::Duplicate { existing }
                | ImportOutcome::Merged { existing, .. }
                | ImportOutcome::Matched { existing, .. } => existing,
                _ => continue,
            };
            if repo::of_member(&self.conn(), id)?.is_some() {
                return Ok(None);
            }
            let role = if part.is_some_and(|p| p.transition) {
                MemberRole::Transition
            } else {
                MemberRole::Leg
            };
            members.push(GroupMember::recorded(role, id));
        }
        if members.len() < 2 {
            return Ok(None);
        }
        let ids: Vec<ActivityId> = members.iter().filter_map(|m| m.activity_id).collect();
        let suggested = self.suggest_group(&ids)?;
        let g = ActivityGroup {
            members,
            ..suggested
        };
        Ok(self.create_group(&g)?.group.id)
    }
}

/// What a group of these legs, in order, is called.
pub fn kind_of(legs: &[Sport]) -> &'static str {
    use Sport::{Bike, Run, Swim};
    match legs {
        [Swim, Bike, Run] => "triathlon",
        [Run, Bike, Run] => "duathlon",
        [Swim, Run] | [Run, Swim, Run] => "aquathlon",
        [Bike, Run] => "brick",
        _ => "multisport",
    }
}

fn title(kind: &str) -> String {
    let mut c = kind.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// A part's name in the combined activity's laps.
fn member_name(m: &GroupMember, a: Option<&Activity>) -> String {
    m.label
        .clone()
        .or_else(|| a.map(|a| a.fields.name.clone()))
        .unwrap_or_else(|| match m.role {
            MemberRole::Leg => "Leg".into(),
            MemberRole::Transition => "Transition".into(),
        })
}

/// A part to place: a recording that started at `start` and lasts `len`
/// seconds, or a part with no recording that took `len` seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Slot {
    Recorded { start: DateTime<Utc>, len: usize },
    Timed { len: usize },
}

/// Each part's `(start, end)` in seconds from the group's start. A
/// recording follows the one before by the clock, never overlapping it; a
/// timed part follows the part before straight away, and the part after it
/// follows it straight away, so typed transition times are kept.
fn layout(slots: &[Slot]) -> Vec<(usize, usize)> {
    let mut spans = Vec::with_capacity(slots.len());
    let mut cursor = 0usize;
    let mut last: Option<(DateTime<Utc>, usize)> = None;
    let mut after_timed = false;
    for slot in slots {
        let (start, len) = match *slot {
            Slot::Recorded { start, len } => {
                let at = match last {
                    Some((prev, offset)) if !after_timed => {
                        let by_clock = offset as i64 + (start - prev).num_seconds();
                        by_clock.clamp(cursor as i64, cursor as i64 + MAX_MERGED_S) as usize
                    }
                    _ => cursor,
                };
                last = Some((start, at));
                after_timed = false;
                (at, len)
            }
            Slot::Timed { len } => {
                after_timed = true;
                (cursor, len)
            }
        };
        spans.push((start, start + len));
        cursor = start + len;
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DuplicatePolicy;
    use chrono::TimeZone;

    #[test]
    fn names_groups_by_their_legs() {
        use Sport::*;
        assert_eq!(kind_of(&[Swim, Bike, Run]), "triathlon");
        assert_eq!(kind_of(&[Run, Bike, Run]), "duathlon");
        assert_eq!(kind_of(&[Ski, Ski, Ski]), "multisport");
        assert_eq!(title("triathlon"), "Triathlon");
    }

    #[test]
    fn lays_parts_out_by_the_clock_and_typed_times() {
        let t = Utc.with_ymd_and_hms(2025, 6, 1, 7, 0, 0).unwrap();
        let at = |s: i64| t + chrono::Duration::seconds(s);
        // Swim, a 2-minute pause, then the bike: placed by the clock.
        assert_eq!(
            layout(&[
                Slot::Recorded {
                    start: at(0),
                    len: 600
                },
                Slot::Recorded {
                    start: at(720),
                    len: 1800
                },
            ]),
            [(0, 600), (720, 2520)]
        );
        // With a typed transition, the bike follows it straight away.
        assert_eq!(
            layout(&[
                Slot::Recorded {
                    start: at(0),
                    len: 600
                },
                Slot::Timed { len: 90 },
                Slot::Recorded {
                    start: at(720),
                    len: 1800
                },
            ]),
            [(0, 600), (600, 690), (690, 2490)]
        );
        // Overlapping recordings follow one another.
        assert_eq!(
            layout(&[
                Slot::Recorded {
                    start: at(0),
                    len: 600
                },
                Slot::Recorded {
                    start: at(500),
                    len: 100
                },
            ]),
            [(0, 600), (600, 700)]
        );
    }

    fn triathlon() -> Option<Vec<u8>> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../test-files/1822724979_ACTIVITY.fit");
        std::fs::read(path).ok()
    }

    #[test]
    fn imports_a_multisport_file_as_a_group() {
        let Some(bytes) = triathlon() else {
            eprintln!("skipped: the triathlon file is missing");
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let reports = lib
            .import_bytes(&bytes, Some("tri.fit"), DuplicatePolicy::Ask)
            .unwrap();
        assert_eq!(reports.len(), 5);
        let groups = lib.activity_groups().unwrap();
        assert_eq!(groups.len(), 1);
        let GroupView {
            group,
            combined,
            parts,
        } = &groups[0];
        assert_eq!(parts[1].as_ref().unwrap().fields.name, "Transition 1");
        assert_eq!(group.kind, "triathlon");
        assert_eq!(group.name, "Triathlon");
        let roles: Vec<_> = group.members.iter().map(|m| m.role).collect();
        use MemberRole::{Leg, Transition};
        assert_eq!(roles, [Leg, Transition, Leg, Transition, Leg]);

        // The combined activity spans the race outside the library, with
        // each part's own laps and where each part lies.
        let combined = combined.as_ref().unwrap();
        // 02:00:58 to 07:19:58, give or take the seconds between parts.
        let d = combined.fields.duration_s;
        assert!((19100.0..=19140.0).contains(&d), "{d}");
        let laps = lib.laps(combined.id).unwrap();
        assert_eq!(laps.len(), 1 + 1 + 19 + 1 + 21);
        let spans = lib.activity_parts(combined.id).unwrap();
        let names: Vec<_> = spans.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names[1], "Transition 1");
        assert_eq!(spans[2].sport, Some(Sport::Bike));
        assert_eq!(spans[4].end_s, d);
        // The bike's laps lie within the bike.
        let (bike_from, bike_to) = (spans[2].start_s, spans[2].end_s);
        assert_eq!(
            laps.iter()
                .filter(|l| l.start_s >= bike_from && l.end_s <= bike_to + 1.0)
                .count(),
            19
        );
        assert!(
            lib.list_activities(&Default::default())
                .unwrap()
                .iter()
                .all(|a| a.id != combined.id)
        );
        assert_eq!(lib.group_of(combined.id).unwrap().unwrap().group, *group);

        // Importing it again finds the parts grouped already.
        lib.import_bytes(&bytes, Some("tri.fit"), DuplicatePolicy::Ask)
            .unwrap();
        assert_eq!(lib.activity_groups().unwrap().len(), 1);

        // Deleting a part builds the group again without it; deleting the
        // group keeps the parts.
        let swim = group.members[0].activity_id.unwrap();
        lib.delete_activity(swim).unwrap();
        let after = lib.activity_groups().unwrap();
        assert_eq!(after[0].group.members.len(), 4);
        assert_ne!(after[0].group.combined_id, Some(combined.id));
        lib.delete_group(group.id.unwrap()).unwrap();
        assert!(lib.activity_groups().unwrap().is_empty());
        assert_eq!(lib.list_activities(&Default::default()).unwrap().len(), 4);
    }

    #[test]
    fn suggests_and_checks_groups() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let add = |offset_s: u32, sport: Sport, duration_s: f64| {
            lib.create_manual_activity(&crate::calendar::ManualActivity {
                date: chrono::NaiveDate::from_ymd_opt(2025, 6, 1).unwrap(),
                time: chrono::NaiveTime::from_num_seconds_from_midnight_opt(7 * 3600 + offset_s, 0),
                sport,
                sub_sport: None,
                name: None,
                duration_s,
                distance_m: None,
                rpe: None,
                notes: String::new(),
            })
            .unwrap()
        };
        let run = add(4000, Sport::Run, 1200.0);
        let bike = add(0, Sport::Bike, 3600.0);
        let g = lib.suggest_group(&[run, bike]).unwrap();
        assert_eq!(g.kind, "brick");
        assert_eq!(
            g.members,
            [
                GroupMember::recorded(MemberRole::Leg, bike),
                GroupMember::timed(MemberRole::Transition, 400.0),
                GroupMember::recorded(MemberRole::Leg, run),
            ]
        );
        let view = lib.create_group(&g).unwrap();
        let spans = |lib: &Library, id: ActivityId| {
            lib.activity_parts(id)
                .unwrap()
                .iter()
                .map(|p| (p.start_s, p.end_s))
                .collect::<Vec<_>>()
        };
        let combined = view.group.combined_id.unwrap();
        assert_eq!(
            spans(&lib, combined),
            [(0.0, 3600.0), (3600.0, 4000.0), (4000.0, 5200.0)]
        );

        // A group built before parts were saved is built again.
        lib.conn().execute("DELETE FROM activity_part", []).unwrap();
        assert_eq!(lib.rebuild_outdated_groups().unwrap(), 1);
        let rebuilt = lib.activity_group(view.group.id.unwrap()).unwrap();
        assert_eq!(spans(&lib, rebuilt.group.combined_id.unwrap()).len(), 3);
        assert_eq!(lib.rebuild_outdated_groups().unwrap(), 0);
        let view = rebuilt;

        // An activity joins one group only, and a timed part needs a time.
        assert!(lib.create_group(&g).is_err());
        let mut no_time = view.group.clone();
        no_time.members[1].duration_s = None;
        assert!(lib.update_group(&no_time).is_err());
    }
}
