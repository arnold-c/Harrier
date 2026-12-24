//! Merging activities into one, in two ways:
//!
//! - **Combine** recordings of the same session (a watch and a bike
//!   computer, a chest strap) into one activity with every stream. Parts
//!   are aligned by matching a stream they share (power, heart rate,
//!   cadence, speed or altitude), else by their recorded start times.
//! - **Join** recordings of consecutive parts of a session (a ride saved
//!   in two halves) into one longer activity, in the order chosen.
//!
//! A merge is first built as a preview, an activity outside the library
//! that every page can show, and only joins the library when committed.
//! Test intervals of the parts carry over, recomputed from the merged
//! streams. By default the parts are then hidden rather than deleted, so
//! the merge can be undone (see `undo`).

use std::collections::BTreeMap;

use harrier_core::{
    Activity, ActivityId, Channel, Lap, NewActivity, RawSet, SourceFormat, StreamKey, Streams,
};
use harrier_import::Normalised;
use harrier_store::activities::{self, ActivityPatch, Stage};
use harrier_store::cp::TestInterval;
use harrier_store::imports::{self, IgnoreReason};
use harrier_store::merges::{self, MergedPart};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::import::insert;
use crate::{Library, Result, ServiceError};

mod laps;
mod undo;
pub use laps::{LapRule, LapSource, PartLaps};
pub use undo::MERGE_DELETE_PARTS_SETTING;

/// What committing a merge does with the activities it was built from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum MergeSources {
    /// Hide them, library and waiting ones alike, so the merge can be
    /// undone.
    #[default]
    Hide,
    /// Keep library activities as copies; waiting ones are dropped.
    Keep,
    /// Delete them.
    Delete,
}

/// The longest merged activity, in seconds, so a mistyped offset cannot
/// build enormous streams.
pub const MAX_MERGED_S: i64 = 48 * 3600;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum MergeMode {
    /// Recordings of the same session side by side: one activity with
    /// more streams.
    Combine,
    /// Recordings of consecutive parts of a session, one after another:
    /// one longer activity.
    Join,
}

/// How a part's place in the merged activity was found.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum Alignment {
    /// The first part.
    First,
    /// By the recorded start times.
    Clock,
    /// By matching streams both parts have; `score` is their mean
    /// correlation, up to 1.
    Streams { keys: Vec<Channel>, score: f64 },
    /// Straight after the part before, whose recording it overlaps or
    /// precedes, or follows by too long.
    Sequence,
    /// At the first part's start: no stream matched and the recorded start
    /// times are too far apart to trust.
    Unaligned,
    /// Set by hand.
    Manual,
}

/// One activity going into a merge.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct MergePart {
    pub activity: ActivityId,
    /// Seconds from the merged activity's start to this part's start.
    pub offset_s: i64,
    pub alignment: Alignment,
}

/// A metadata section that can be resolved independently during a merge.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Type,
)]
#[serde(rename_all = "snake_case")]
pub enum MergeField {
    Name,
    Sport,
    Rpe,
    Weight,
    WorkoutZone,
    WorkoutCode,
    Keywords,
    Notes,
    IsTest,
}

impl MergeField {
    pub const ALL: [MergeField; 9] = [
        MergeField::Name,
        MergeField::Sport,
        MergeField::Rpe,
        MergeField::Weight,
        MergeField::WorkoutZone,
        MergeField::WorkoutCode,
        MergeField::Keywords,
        MergeField::Notes,
        MergeField::IsTest,
    ];

    pub(crate) fn edit_key(self) -> &'static str {
        match self {
            MergeField::Name => "name",
            MergeField::Sport => "sport",
            MergeField::Rpe => "rpe",
            MergeField::Weight => "weight",
            MergeField::WorkoutZone => "workout_zone",
            MergeField::WorkoutCode => "workout_code",
            MergeField::Keywords => "keywords",
            MergeField::Notes => "notes",
            MergeField::IsTest => "is_test",
        }
    }
}

/// Where one metadata section of the merged activity comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MergeFieldChoice {
    /// Take this section from the given part.
    Part { activity: ActivityId },
    /// Combine values across all parts (used for notes and keywords).
    Combine,
}

/// One part's value for a metadata section.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct MergeFieldValue {
    pub activity: ActivityId,
    /// Human-readable display of the part's value (empty string when unset).
    pub display: String,
    /// True when the part has no meaningful value (or only an auto-generated default name).
    pub empty: bool,
    /// True when the user explicitly edited this section on this activity.
    pub edited: bool,
}

/// Harrier's automatic proposal for one metadata section, flagging conflicts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct MergeFieldProposal {
    pub field: MergeField,
    pub values: Vec<MergeFieldValue>,
    /// True when two or more parts hold differing non-empty values.
    pub conflict: bool,
    pub recommended: MergeFieldChoice,
    /// Short explanation for the recommendation.
    pub reason: String,
}

/// What to merge and how.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct MergePlan {
    pub mode: MergeMode,
    /// Combine: the first part gives the name and sport, and its streams
    /// win. Join: the parts in order.
    pub parts: Vec<MergePart>,
    /// Combine: the part each stream comes from, by stream name. A stream
    /// not listed comes from the first part that has it.
    pub sources: BTreeMap<String, ActivityId>,
    pub laps: LapSource,
    /// Per-section metadata choices; omitted sections fall back to the base part.
    #[serde(default)]
    pub field_choices: BTreeMap<MergeField, MergeFieldChoice>,
}

/// A stream some of the parts have.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct MergeStream {
    pub key: StreamKey,
    /// A field's unit; empty for channels.
    pub unit: String,
    /// The parts that have it, in plan order.
    pub parts: Vec<ActivityId>,
}

/// A suggested plan, with what the UI shows beside it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct MergeSetup {
    pub plan: MergePlan,
    /// The parts' activities, in plan order.
    pub activities: Vec<Activity>,
    /// Each part's recorded length in seconds, in plan order.
    pub lengths: Vec<i64>,
    /// Each part's number of test intervals, in plan order.
    pub test_intervals: Vec<u32>,
    /// Each part's laps, in plan order.
    pub laps: Vec<PartLaps>,
    /// Every stream of the parts, channels first; not the moving mask.
    pub streams: Vec<MergeStream>,
    /// Per-section metadata comparison, conflict flags and recommendations.
    #[serde(default)]
    pub fields: Vec<MergeFieldProposal>,
}

/// One recording going into a merge, loaded.
#[derive(Debug, Clone)]
pub(crate) struct Part {
    pub activity: Activity,
    pub streams: Streams,
    pub laps: Vec<Lap>,
    pub sets: Vec<RawSet>,
    pub test_intervals: Vec<TestInterval>,
}

impl Library {
    fn merge_part(&self, id: ActivityId) -> Result<Part> {
        match activities::stage(&self.conn(), id)? {
            Stage::Library | Stage::Review => {}
            Stage::MergePreview => {
                return Err(ServiceError::Invalid(
                    "a merge preview cannot be merged again".into(),
                ));
            }
            Stage::Group => {
                return Err(ServiceError::Invalid(
                    "a group's combined activity cannot be merged".into(),
                ));
            }
            Stage::Merged => {
                return Err(ServiceError::Invalid(format!(
                    "activity {id} is already merged into another; undo that merge first"
                )));
            }
        }
        self.load_part(id)
    }

    /// An activity with everything a merge places.
    pub(crate) fn load_part(&self, id: ActivityId) -> Result<Part> {
        Ok(Part {
            activity: self.activity(id)?,
            streams: self.stored_streams(id)?,
            laps: self.laps(id)?,
            sets: self.sets(id)?,
            test_intervals: self.test_intervals(id)?,
        })
    }

    fn merge_parts(&self, ids: &[ActivityId]) -> Result<Vec<Part>> {
        let distinct: std::collections::BTreeSet<_> = ids.iter().collect();
        if ids.len() < 2 || distinct.len() != ids.len() {
            return Err(ServiceError::Invalid(
                "choose two or more different activities to merge".into(),
            ));
        }
        ids.iter().map(|id| self.merge_part(*id)).collect()
    }

    /// Suggests how to merge `ids`, in that order: for Combine the first is
    /// the base and the others are aligned to it; for Join they follow one
    /// another.
    pub fn suggest_merge(&self, mode: MergeMode, ids: &[ActivityId]) -> Result<MergeSetup> {
        let parts = self.merge_parts(ids)?;
        let placed = match mode {
            MergeMode::Combine => place_side_by_side(&parts),
            MergeMode::Join => place_in_sequence(&parts),
        };
        let streams = stream_owners(&parts);
        let sources = match mode {
            MergeMode::Combine => streams
                .iter()
                .map(|s| (key_name(&s.key), preferred_stream_owner(&parts, &s.parts)))
                .collect(),
            MergeMode::Join => BTreeMap::new(),
        };
        let fields = propose_fields(&parts);
        let field_choices: BTreeMap<MergeField, MergeFieldChoice> =
            fields.iter().map(|f| (f.field, f.recommended)).collect();
        Ok(MergeSetup {
            plan: MergePlan {
                mode,
                parts: placed,
                sources,
                laps: laps::default_source(mode, &parts),
                field_choices,
            },
            laps: parts.iter().map(laps::part_laps).collect(),
            lengths: parts.iter().map(|p| p.streams.len() as i64).collect(),
            test_intervals: parts
                .iter()
                .map(|p| p.test_intervals.len() as u32)
                .collect(),
            activities: parts.into_iter().map(|p| p.activity).collect(),
            streams,
            fields,
        })
    }

    /// Builds the merge as a preview outside the library, with its metrics,
    /// and returns its id. Edits made to a `previous` preview (name, sport,
    /// RPE, notes, …) carry over, and that preview is discarded.
    pub fn preview_merge(
        &self,
        plan: &MergePlan,
        previous: Option<ActivityId>,
    ) -> Result<ActivityId> {
        if let Some(prev) = previous {
            self.expect_merge_preview(prev)?;
        }
        let ids: Vec<ActivityId> = plan.parts.iter().map(|p| p.activity).collect();
        let parts = self.merge_parts(&ids)?;
        let offsets = normalised_offsets(plan)?;
        let placed: Vec<(&Part, usize)> = parts.iter().zip(offsets).collect();
        let mut merged = assemble(
            plan.mode,
            &placed,
            &plan.sources,
            &plan.laps,
            &plan.field_choices,
        );
        merged.activity.athlete_id = self.athlete();
        merged.activity.places = crate::places::route_places(&merged.streams);
        let id = insert(&mut self.conn(), &merged, Stage::MergePreview)?;
        // Kept with the merged activity, to build it again from its parts.
        let plan_json = serde_json::to_string(plan).map_err(harrier_store::StoreError::from)?;
        merges::save_plan(&self.conn(), id, &plan_json)?;
        // The bike of the previous preview, else of the first part with one.
        for from in previous.iter().chain(&ids) {
            harrier_store::equipment::carry_equipment(&self.conn(), *from, id)?;
        }
        if let Some(prev) = previous {
            let edited = self.activity(prev)?.fields;
            activities::update(&self.conn(), id, &edits_of(&edited))?;
            activities::delete(&self.conn(), prev)?;
        }
        for (start_s, end_s) in merged_intervals(&placed) {
            self.add_test_interval(id, start_s, end_s)?;
        }
        self.compute_metrics(id, &self.profile()?)?;
        Ok(id)
    }

    /// The merged activity `id` built again, from the activities it keeps
    /// hidden as they are now and the plan it was built with; `None` when
    /// it keeps no activities or no plan.
    pub(crate) fn rebuild_merge(&self, id: ActivityId) -> Result<Option<Normalised>> {
        let kept = merges::parts(&self.conn(), id)?;
        let saved = merges::plan(&self.conn(), id)?;
        let (false, Some(json)) = (kept.is_empty(), saved) else {
            return Ok(None);
        };
        let plan: MergePlan =
            serde_json::from_str(&json).map_err(harrier_store::StoreError::from)?;
        let parts = plan
            .parts
            .iter()
            .map(|p| self.load_part(p.activity))
            .collect::<Result<Vec<_>>>()?;
        let offsets = normalised_offsets(&plan)?;
        let placed: Vec<(&Part, usize)> = parts.iter().zip(offsets).collect();
        let mut merged = assemble(
            plan.mode,
            &placed,
            &plan.sources,
            &plan.laps,
            &plan.field_choices,
        );
        merged.activity.places = crate::places::route_places(&merged.streams);
        Ok(Some(merged))
    }

    fn expect_merge_preview(&self, id: ActivityId) -> Result<()> {
        if activities::stage(&self.conn(), id)? == Stage::MergePreview {
            Ok(())
        } else {
            Err(ServiceError::Invalid(format!(
                "activity {id} is not a merge preview"
            )))
        }
    }

    /// Moves a merge preview into the library, doing with the parts, in
    /// plan order, as `how` says: hiding them all so the merge can be
    /// undone, or dropping waiting ones and keeping or deleting library
    /// ones. Files of dropped parts are not offered again. The parts and
    /// the merged activity are decided about together, so a duplicate scan
    /// does not pair any two of them, such as a merge and the parts it kept;
    /// the merged activity also takes on what each part was decided about
    /// with others. Segment efforts of the merged activity are still to be
    /// matched.
    pub fn commit_merge(
        &self,
        preview: ActivityId,
        sources: &[ActivityId],
        how: MergeSources,
    ) -> Result<()> {
        self.expect_merge_preview(preview)?;
        let stages = sources
            .iter()
            .map(|id| Ok((*id, activities::stage(&self.conn(), *id)?)))
            .collect::<Result<Vec<_>>>()?;
        activities::set_stage(&self.conn(), preview, Stage::Library)?;
        self.decide_merged(preview, sources)?;
        let mut hidden = Vec::new();
        for (id, stage) in stages {
            if !matches!(stage, Stage::Library | Stage::Review) {
                continue;
            }
            match how {
                MergeSources::Hide => {
                    activities::set_stage(&self.conn(), id, Stage::Merged)?;
                    hidden.push(MergedPart {
                        part: id,
                        prior: stage,
                    });
                }
                MergeSources::Keep if stage == Stage::Library => {}
                MergeSources::Keep | MergeSources::Delete => {
                    self.ignore_file_of(id, IgnoreReason::Merged)?;
                    activities::delete(&self.conn(), id)?;
                }
            }
        }
        merges::add_parts(&self.conn(), preview, &hidden)?;
        self.apply_equipment_rules(Some(&[preview]))?;
        Ok(())
    }

    /// Decides about the merged activity `merged` with its parts, and with
    /// every activity a part was decided about with. Done before parts are
    /// deleted, which forgets their pairs with them.
    fn decide_merged(&self, merged: ActivityId, parts: &[ActivityId]) -> Result<()> {
        let conn = self.conn();
        let decided = imports::decided(&conn)?;
        let inherited: Vec<ActivityId> = parts
            .iter()
            .flat_map(|p| decided.partners(*p))
            .filter(|other| !parts.contains(other) && *other != merged)
            .collect();
        let together: Vec<ActivityId> = std::iter::once(merged)
            .chain(parts.iter().copied())
            .collect();
        imports::decide(&conn, &together)?;
        for other in inherited {
            imports::decide(&conn, &[merged, other])?;
        }
        Ok(())
    }

    pub fn discard_merge_preview(&self, id: ActivityId) -> Result<()> {
        self.expect_merge_preview(id)?;
        Ok(activities::delete(&self.conn(), id)?)
    }

    /// Deletes every merge preview, such as those left by a session that
    /// ended mid-merge. Returns how many.
    pub fn discard_merge_previews(&self) -> Result<usize> {
        let conn = self.conn();
        let previews = activities::staged(&conn, self.athlete(), Stage::MergePreview)?;
        for a in &previews {
            activities::delete(&conn, a.id)?;
        }
        Ok(previews.len())
    }
}

/// The user's edits on a preview, to carry to the next one.
fn edits_of(a: &NewActivity) -> ActivityPatch {
    let has = |k: &str| a.edited_fields.iter().any(|f| f == k);
    ActivityPatch {
        name: has("name").then(|| a.name.clone()),
        sport: has("sport").then_some(a.sport),
        sub_sport: has("sport").then(|| a.sub_sport.clone()),
        custom_sport: has("sport").then(|| a.custom_sport.clone()),
        rpe: has("rpe").then_some(a.rpe),
        weight_kg: has("weight").then_some(a.weight_kg),
        workout_zone: has("workout_zone").then_some(a.workout_zone),
        workout_code: has("workout_code").then(|| a.workout_code.clone()),
        keywords: has("keywords").then(|| a.keywords.clone()),
        notes_md: has("notes").then(|| a.notes_md.clone()),
        is_test: has("is_test").then_some(a.is_test),
    }
}

pub(crate) fn seconds_between(a: &Activity, b: &Activity) -> i64 {
    (b.fields.start_utc - a.fields.start_utc).num_seconds()
}

/// Combine: each part aligned to the first by streams, else by clock.
fn place_side_by_side(parts: &[Part]) -> Vec<MergePart> {
    let base = &parts[0];
    let mut placed: Vec<MergePart> = parts
        .iter()
        .enumerate()
        .map(|(i, p)| {
            if i == 0 {
                return MergePart {
                    activity: p.activity.id,
                    offset_s: 0,
                    alignment: Alignment::First,
                };
            }
            let clock = seconds_between(&base.activity, &p.activity);
            let (offset_s, alignment) = match align_streams(&base.streams, &p.streams, clock) {
                Some(m) => (
                    m.lag,
                    Alignment::Streams {
                        keys: m.keys,
                        score: m.score,
                    },
                ),
                None if (base.activity.fields.format == SourceFormat::GoldenCheetah
                    || p.activity.fields.format == SourceFormat::GoldenCheetah)
                    && clock.abs() > 1800 =>
                {
                    // Avoid turning a GoldenCheetah host-timezone shift into a
                    // multi-hour empty gap when no shared streams exist.
                    (0, Alignment::Unaligned)
                }
                None if clock.abs() <= MAX_MERGED_S => (clock, Alignment::Clock),
                None => (0, Alignment::Unaligned),
            };
            MergePart {
                activity: p.activity.id,
                offset_s,
                alignment,
            }
        })
        .collect();
    let first = placed.iter().map(|p| p.offset_s).min().unwrap_or(0);
    placed.iter_mut().for_each(|p| p.offset_s -= first);
    placed
}

/// Join: each part after the one before, with the gap between their
/// recordings when they follow one another in time.
fn place_in_sequence(parts: &[Part]) -> Vec<MergePart> {
    let mut placed: Vec<MergePart> = Vec::with_capacity(parts.len());
    for (i, p) in parts.iter().enumerate() {
        let part = match i.checked_sub(1).map(|j| (&parts[j], &placed[j])) {
            None => MergePart {
                activity: p.activity.id,
                offset_s: 0,
                alignment: Alignment::First,
            },
            Some((prev, prev_placed)) => {
                let prev_len = prev.streams.len() as i64;
                let end = prev_placed.offset_s + prev_len;
                let gap = seconds_between(&prev.activity, &p.activity) - prev_len;
                if gap >= 0 && end + gap <= MAX_MERGED_S {
                    MergePart {
                        activity: p.activity.id,
                        offset_s: end + gap,
                        alignment: Alignment::Clock,
                    }
                } else {
                    MergePart {
                        activity: p.activity.id,
                        offset_s: end,
                        alignment: Alignment::Sequence,
                    }
                }
            }
        };
        placed.push(part);
    }
    placed
}

/// The plan's offsets shifted to start at zero, checked.
fn normalised_offsets(plan: &MergePlan) -> Result<Vec<usize>> {
    let first = plan.parts.iter().map(|p| p.offset_s).min().unwrap_or(0);
    plan.parts
        .iter()
        .map(|p| {
            let offset = p.offset_s - first;
            if offset > MAX_MERGED_S {
                Err(ServiceError::Invalid(format!(
                    "parts more than {} hours apart cannot be merged",
                    MAX_MERGED_S / 3600
                )))
            } else {
                Ok(offset as usize)
            }
        })
        .collect()
}

fn key_name(key: &StreamKey) -> String {
    match key {
        StreamKey::Channel(c) => c.as_str().to_string(),
        StreamKey::Field(f) => f.clone(),
    }
}

/// Every channel and field of a recording except the moving mask, with a
/// field's unit.
fn stream_keys(s: &Streams) -> Vec<(StreamKey, String)> {
    s.channels()
        .map(|(c, _)| c)
        .filter(|c| *c != Channel::Moving)
        .map(|c| (StreamKey::Channel(c), String::new()))
        .chain(
            s.fields()
                .map(|(k, f)| (StreamKey::Field(k.to_string()), f.unit.clone())),
        )
        .collect()
}

/// Which parts have which stream, channels first.
fn stream_owners(parts: &[Part]) -> Vec<MergeStream> {
    let mut owners: BTreeMap<StreamKey, MergeStream> = BTreeMap::new();
    for p in parts {
        for (key, unit) in stream_keys(&p.streams) {
            owners
                .entry(key.clone())
                .or_insert_with(|| MergeStream {
                    key,
                    unit,
                    parts: Vec::new(),
                })
                .parts
                .push(p.activity.id);
        }
    }
    owners.into_values().collect()
}

fn last_finite(v: &[f32]) -> Option<f32> {
    v.iter().rev().find(|x| x.is_finite()).copied()
}

/// Writes the finite `values` into `out` from `offset`.
fn place(out: &mut [f32], values: &[f32], offset: usize, add: f32) {
    for (slot, v) in out.iter_mut().skip(offset).zip(values) {
        if v.is_finite() {
            *slot = v + add;
        }
    }
}

/// Builds the merged activity from parts placed at offsets (seconds from
/// its start).
pub(crate) fn assemble(
    mode: MergeMode,
    parts: &[(&Part, usize)],
    sources: &BTreeMap<String, ActivityId>,
    lap_source: &LapSource,
    field_choices: &BTreeMap<MergeField, MergeFieldChoice>,
) -> Normalised {
    let len = parts
        .iter()
        .map(|(p, o)| o + p.streams.len())
        .max()
        .unwrap_or(0);
    let mut streams = Streams::new(len);
    let all: Vec<(StreamKey, String)> = {
        let mut keys: BTreeMap<StreamKey, String> = BTreeMap::new();
        for (p, _) in parts {
            for (k, unit) in stream_keys(&p.streams) {
                keys.entry(k).or_insert(unit);
            }
        }
        keys.into_iter().collect()
    };
    for (key, _) in &all {
        // Combine takes each stream from one part; Join from every part
        // in turn, carrying distance on.
        let from: Vec<(&Part, usize)> = match mode {
            MergeMode::Combine => source_part(parts, sources, key)
                .and_then(|src| parts.iter().find(|(p, _)| p.activity.id == src.activity.id))
                .into_iter()
                .copied()
                .collect(),
            MergeMode::Join => parts
                .iter()
                .filter(|(p, _)| p.streams.get_key(key).is_some())
                .copied()
                .collect(),
        };
        let mut values = vec![f32::NAN; len];
        let mut carry = 0.0f32;
        let mut unit = String::new();
        for (p, offset) in from {
            let v = p.streams.get_key(key).expect("filtered on has");
            let cumulative =
                mode == MergeMode::Join && *key == StreamKey::Channel(Channel::Distance);
            place(&mut values, v, offset, if cumulative { carry } else { 0.0 });
            if cumulative {
                carry += last_finite(v).unwrap_or(0.0);
            }
            if let StreamKey::Field(k) = key {
                unit = p
                    .streams
                    .field(k)
                    .map(|f| f.unit.clone())
                    .unwrap_or_default();
            }
        }
        match key {
            StreamKey::Channel(c) => streams.insert(*c, values),
            StreamKey::Field(k) => streams.insert_field(k, &unit, values),
        }
    }
    // Moving wherever any part was moving.
    let mut moving = vec![0.0f32; len];
    for (p, offset) in parts {
        let mask = p.streams.get(Channel::Moving);
        for (i, slot) in moving
            .iter_mut()
            .skip(*offset)
            .take(p.streams.len())
            .enumerate()
        {
            if mask.is_none_or(|m| m[i] > 0.5) {
                *slot = 1.0;
            }
        }
    }
    streams.insert(Channel::Moving, moving);

    let laps = laps::merged_laps(mode, parts, lap_source, &streams);
    let sets: Vec<RawSet> = match mode {
        // The earliest of the parts whose sets record the most: a lifting
        // app's rated log over a watch's counted sets.
        MergeMode::Combine => parts
            .iter()
            .rev()
            .filter(|(p, _)| !p.sets.is_empty())
            .max_by_key(|(p, _)| crate::sets::set_detail(&p.sets))
            .map(|(p, _)| p.sets.clone())
            .unwrap_or_default(),
        MergeMode::Join => parts.iter().flat_map(|(p, _)| p.sets.clone()).collect(),
    };
    let activity = summary(mode, parts, sources, &streams, field_choices);
    Normalised {
        activity,
        streams,
        laps,
        sets,
        test_intervals: Vec::new(),
        recording: None,
        // A merge's streams come from its parts as they are; lengths are
        // edited on the activity read from the file.
        pool: None,
    }
}

/// Intervals closer than this at both ends are taken as one effort marked
/// on two recordings.
const SAME_INTERVAL_S: f64 = 5.0;

/// The parts' test intervals placed in the merged activity, in time
/// order, an effort marked on several recordings once.
fn merged_intervals(parts: &[(&Part, usize)]) -> Vec<(f64, f64)> {
    let mut all: Vec<(f64, f64)> = parts
        .iter()
        .flat_map(|(p, offset)| {
            p.test_intervals
                .iter()
                .map(move |t| (t.start_s + *offset as f64, t.end_s + *offset as f64))
        })
        .collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut out: Vec<(f64, f64)> = Vec::with_capacity(all.len());
    for t in all {
        let same = |k: &(f64, f64)| {
            (k.0 - t.0).abs() <= SAME_INTERVAL_S && (k.1 - t.1).abs() <= SAME_INTERVAL_S
        };
        if !out.iter().any(same) {
            out.push(t);
        }
    }
    out
}

/// The part a Combine stream comes from: the chosen one if it has the
/// stream, else the first that has it.
fn source_part<'a>(
    parts: &[(&'a Part, usize)],
    sources: &BTreeMap<String, ActivityId>,
    key: &StreamKey,
) -> Option<&'a Part> {
    let has = |p: &Part| p.streams.get_key(key).is_some();
    let chosen = sources.get(&key_name(key));
    parts
        .iter()
        .map(|(p, _)| *p)
        .filter(|p| has(p))
        .find(|p| chosen.is_none_or(|id| *id == p.activity.id))
        .or_else(|| parts.iter().map(|(p, _)| *p).find(|p| has(p)))
}

/// Distinct non-empty values, joined.
fn joined<'a>(values: impl Iterator<Item = &'a str>, sep: &str) -> Option<String> {
    let mut seen: Vec<&str> = Vec::new();
    for v in values.map(str::trim).filter(|v| !v.is_empty()) {
        if !seen.contains(&v) {
            seen.push(v);
        }
    }
    (!seen.is_empty()).then(|| seen.join(sep))
}

/// Prefers a raw device recording (e.g. FIT) over a GoldenCheetah JSON export
/// when both carry the same stream; otherwise keeps the first part in plan order.
fn preferred_stream_owner(parts: &[Part], owners: &[ActivityId]) -> ActivityId {
    if let Some(&fit_id) = owners.iter().find(|&&id| {
        parts
            .iter()
            .find(|p| p.activity.id == id)
            .is_some_and(|p| p.activity.fields.format == SourceFormat::Fit)
    }) {
        return fit_id;
    }
    owners[0]
}

fn is_default_auto_name(name: &str) -> bool {
    let mut it = name.split_whitespace();
    let (Some(part), Some(noun), None) = (it.next(), it.next(), it.next()) else {
        return false;
    };
    matches!(part, "Morning" | "Afternoon" | "Evening" | "Night")
        && matches!(
            noun,
            "ride" | "run" | "swim" | "walk" | "hike" | "row" | "ski" | "lift" | "session"
        )
}

/// One activity's value for a metadata section, and that value normalised
/// for comparing.
pub(crate) fn field_value_of(a: &Activity, field: MergeField) -> (MergeFieldValue, String) {
    let f = &a.fields;
    let edited = f.edited_fields.iter().any(|k| k == field.edit_key());
    let (display, empty, norm) = match field {
        MergeField::Name => {
            let trimmed = f.name.trim();
            let auto = !edited && is_default_auto_name(trimmed);
            (
                trimmed.to_string(),
                trimmed.is_empty() || auto,
                trimmed.to_ascii_lowercase(),
            )
        }
        MergeField::Sport => {
            let disp = match &f.sub_sport {
                Some(sub) => format!("{} ({sub})", f.sport),
                None => f.sport.to_string(),
            };
            let norm = format!(
                "{}|{}",
                f.sport.as_str(),
                f.sub_sport.as_deref().unwrap_or("").to_ascii_lowercase()
            );
            (disp, false, norm)
        }
        MergeField::Rpe => match f.rpe {
            Some(v) => (format!("{v:.1}"), false, format!("{v:.2}")),
            None => (String::new(), true, String::new()),
        },
        MergeField::Weight => match f.weight_kg {
            Some(kg) => (format!("{kg:.1} kg"), false, format!("{kg:.1}")),
            None => (String::new(), true, String::new()),
        },
        MergeField::WorkoutZone => match f.workout_zone {
            Some(z) => (format!("Z{z}"), false, z.to_string()),
            None => (String::new(), true, String::new()),
        },
        MergeField::WorkoutCode => match f.workout_code.as_deref().map(str::trim) {
            Some(c) if !c.is_empty() => (c.to_string(), false, c.to_ascii_lowercase()),
            _ => (String::new(), true, String::new()),
        },
        MergeField::Keywords => {
            if f.keywords.is_empty() {
                (String::new(), true, String::new())
            } else {
                let mut sorted: Vec<String> =
                    f.keywords.iter().map(|k| k.to_ascii_lowercase()).collect();
                sorted.sort();
                (f.keywords.join(", "), false, sorted.join("|"))
            }
        }
        MergeField::Notes => {
            let t = f.notes_md.trim();
            (t.to_string(), t.is_empty(), t.to_string())
        }
        MergeField::IsTest => {
            let disp = if f.is_test { "Yes".into() } else { "No".into() };
            (disp, !f.is_test, f.is_test.to_string())
        }
    };
    (
        MergeFieldValue {
            activity: a.id,
            display,
            empty,
            edited,
        },
        norm,
    )
}

/// Proposes per-section choices across `parts`, giving user-edited sections on
/// the base (existing) activity precedence and flagging real conflicts.
fn propose_fields(parts: &[Part]) -> Vec<MergeFieldProposal> {
    let base = &parts[0].activity;
    MergeField::ALL
        .into_iter()
        .map(|field| {
            let mut values = Vec::with_capacity(parts.len());
            let mut norms = Vec::with_capacity(parts.len());
            for p in parts {
                let (v, n) = field_value_of(&p.activity, field);
                values.push(v);
                norms.push(n);
            }

            let non_empty: Vec<usize> = values
                .iter()
                .enumerate()
                .filter(|(_, v)| !v.empty)
                .map(|(i, _)| i)
                .collect();

            // Distinct normalized non-empty values determine whether there is a conflict.
            let mut distinct_norms: Vec<&str> = Vec::new();
            for &i in &non_empty {
                if !distinct_norms.contains(&norms[i].as_str()) {
                    distinct_norms.push(&norms[i]);
                }
            }

            let base_val = &values[0];
            let (recommended, conflict, reason) = if base_val.edited {
                let differs = non_empty.iter().any(|&i| i != 0 && norms[i] != norms[0]);
                (
                    MergeFieldChoice::Part { activity: base.id },
                    differs,
                    if differs {
                        "Conflict — existing was edited by you".into()
                    } else {
                        "Kept from your edit".into()
                    },
                )
            } else if non_empty.is_empty() {
                (
                    MergeFieldChoice::Part { activity: base.id },
                    false,
                    String::new(),
                )
            } else if distinct_norms.len() == 1 {
                let chosen = if !base_val.empty {
                    base.id
                } else {
                    parts[non_empty[0]].activity.id
                };
                let reason = if chosen == base.id {
                    "From existing".into()
                } else {
                    "Filled from incoming".into()
                };
                (MergeFieldChoice::Part { activity: chosen }, false, reason)
            } else {
                // Real conflict: multiple parts have differing non-empty values.
                let edited_other = non_empty
                    .iter()
                    .copied()
                    .find(|&i| i != 0 && values[i].edited);
                let gc_incoming = non_empty.iter().copied().find(|&i| {
                    i != 0 && parts[i].activity.fields.format == SourceFormat::GoldenCheetah
                });
                if let Some(i) = edited_other {
                    (
                        MergeFieldChoice::Part {
                            activity: parts[i].activity.id,
                        },
                        true,
                        "Conflict — incoming was edited by you".into(),
                    )
                } else if base.fields.format != SourceFormat::GoldenCheetah
                    && let Some(gc_i) = gc_incoming
                    && field != MergeField::Sport
                {
                    (
                        MergeFieldChoice::Part {
                            activity: parts[gc_i].activity.id,
                        },
                        true,
                        "Conflict — preferring GoldenCheetah metadata (existing unedited)".into(),
                    )
                } else {
                    (
                        MergeFieldChoice::Part { activity: base.id },
                        true,
                        "Conflict — both differ (keeping existing)".into(),
                    )
                }
            };

            MergeFieldProposal {
                field,
                values,
                conflict,
                recommended,
                reason,
            }
        })
        .collect()
}

/// The merged summary: applies per-section `field_choices` (defaulting to the
/// base part when omitted); times from the merged streams; distance and ascent
/// from the parts' own totals.
fn summary(
    mode: MergeMode,
    parts: &[(&Part, usize)],
    sources: &BTreeMap<String, ActivityId>,
    streams: &Streams,
    field_choices: &BTreeMap<MergeField, MergeFieldChoice>,
) -> NewActivity {
    let (base, base_offset) = parts[0];
    let b = &base.activity.fields;
    let fields = || parts.iter().map(|(p, _)| &p.activity.fields);
    let pick_part = |field: MergeField| -> &NewActivity {
        match field_choices.get(&field) {
            Some(MergeFieldChoice::Part { activity }) => parts
                .iter()
                .find(|(p, _)| p.activity.id == *activity)
                .map_or(b, |(p, _)| &p.activity.fields),
            _ => b,
        }
    };
    let sum = |f: fn(&NewActivity) -> Option<f64>| -> Option<f64> {
        fields().filter_map(f).reduce(|a, b| a + b)
    };
    // Combine: the total of the part the stream comes from.
    let total = |c: Channel, f: fn(&NewActivity) -> Option<f64>| -> Option<f64> {
        source_part(parts, sources, &StreamKey::Channel(c))
            .and_then(|p| f(&p.activity.fields))
            .or(f(b))
    };
    let (distance_m, ascent_m) = match mode {
        MergeMode::Combine => (
            total(Channel::Distance, |a| a.distance_m),
            total(Channel::Alt, |a| a.ascent_m),
        ),
        MergeMode::Join => (sum(|a| a.distance_m), sum(|a| a.ascent_m)),
    };

    let sport_src = pick_part(MergeField::Sport);
    let keywords = match field_choices.get(&MergeField::Keywords) {
        Some(MergeFieldChoice::Part { .. }) => {
            harrier_store::activities::clean_keywords(&pick_part(MergeField::Keywords).keywords)
        }
        Some(MergeFieldChoice::Combine) | None => harrier_store::activities::clean_keywords(
            &fields()
                .flat_map(|a| a.keywords.iter().cloned())
                .collect::<Vec<_>>(),
        ),
    };
    let notes_md = match field_choices.get(&MergeField::Notes) {
        Some(MergeFieldChoice::Part { .. }) => pick_part(MergeField::Notes).notes_md.clone(),
        Some(MergeFieldChoice::Combine) | None => {
            joined(fields().map(|a| a.notes_md.as_str()), "\n\n").unwrap_or_default()
        }
    };
    let rpe = match field_choices.get(&MergeField::Rpe) {
        Some(MergeFieldChoice::Part { .. }) => pick_part(MergeField::Rpe).rpe,
        _ => b.rpe.or_else(|| fields().find_map(|a| a.rpe)),
    };
    let weight_kg = match field_choices.get(&MergeField::Weight) {
        Some(MergeFieldChoice::Part { .. }) => pick_part(MergeField::Weight).weight_kg,
        _ => b.weight_kg.or_else(|| fields().find_map(|a| a.weight_kg)),
    };
    let workout_zone = match field_choices.get(&MergeField::WorkoutZone) {
        Some(MergeFieldChoice::Part { .. }) => pick_part(MergeField::WorkoutZone).workout_zone,
        _ => b
            .workout_zone
            .or_else(|| fields().find_map(|a| a.workout_zone)),
    };
    let workout_code = match field_choices.get(&MergeField::WorkoutCode) {
        Some(MergeFieldChoice::Part { .. }) => {
            pick_part(MergeField::WorkoutCode).workout_code.clone()
        }
        _ => b
            .workout_code
            .clone()
            .or_else(|| fields().find_map(|a| a.workout_code.clone())),
    };
    let is_test = match field_choices.get(&MergeField::IsTest) {
        Some(MergeFieldChoice::Part { .. }) => pick_part(MergeField::IsTest).is_test,
        _ => fields().any(|a| a.is_test),
    };

    // Preserve user-edited markers for any section kept from an edited part.
    let mut edited_fields = Vec::new();
    for field in MergeField::ALL {
        let key = field.edit_key();
        let kept_edited = match field_choices.get(&field) {
            Some(MergeFieldChoice::Part { .. }) => {
                pick_part(field).edited_fields.iter().any(|k| k == key)
            }
            _ => fields().any(|a| a.edited_fields.iter().any(|k| k == key)),
        };
        if kept_edited {
            edited_fields.push(key.to_string());
        }
    }

    NewActivity {
        athlete_id: b.athlete_id,
        start_utc: b.start_utc - chrono::Duration::seconds(base_offset as i64),
        tz_offset_s: b.tz_offset_s,
        sport: sport_src.sport,
        sub_sport: sport_src.sub_sport.clone(),
        custom_sport: sport_src.custom_sport.clone(),
        name: pick_part(MergeField::Name).name.clone(),
        duration_s: streams.len() as f64,
        moving_s: streams.moving_seconds() as f64,
        distance_m,
        ascent_m,
        device: joined(fields().filter_map(|a| a.device.as_deref()), " + "),
        format: b.format,
        file_hash: None,
        source_path: joined(fields().filter_map(|a| a.source_path.as_deref()), " + "),
        rpe,
        weight_kg,
        workout_zone,
        workout_code,
        keywords,
        places: Vec::new(),
        notes_md,
        manual: false,
        is_test,
        edited_fields,
    }
}

// ---- alignment ----------------------------------------------------------

/// Channels compared to align recordings, most telling first; at most
/// [`ALIGN_KEYS`] shared ones are used.
const ALIGN_CHANNELS: [Channel; 5] = [
    Channel::Power,
    Channel::Hr,
    Channel::Cadence,
    Channel::Speed,
    Channel::Alt,
];
const ALIGN_KEYS: usize = 3;
/// Block size of the coarse search, in seconds.
const COARSE_S: usize = 5;
/// Lowest mean correlation accepted as a match.
pub const MIN_MATCH_SCORE: f64 = 0.6;
/// A match within this many seconds of the start times' offset wins over a
/// slightly better one further away, as repeated efforts look alike.
const CLOCK_WINDOW_S: i64 = 120;
const CLOCK_PREFERENCE: f64 = 0.05;

/// Where a recording's streams match another's.
#[derive(Debug, Clone, PartialEq)]
pub struct StreamMatch {
    /// Seconds from the first recording's start to the second's.
    pub lag: i64,
    pub keys: Vec<Channel>,
    /// Mean correlation of the keys at `lag`.
    pub score: f64,
}

/// Block means of the finite values; `NaN` for blocks with none.
fn blocks(v: &[f32], size: usize) -> Vec<f32> {
    v.chunks(size)
        .map(|c| {
            let (sum, n) = c
                .iter()
                .filter(|x| x.is_finite())
                .fold((0.0f64, 0usize), |(s, n), x| (s + f64::from(*x), n + 1));
            if n == 0 {
                f32::NAN
            } else {
                (sum / n as f64) as f32
            }
        })
        .collect()
}

/// Pearson correlation of `a[i]` with `b[i - lag]` over the pairs where
/// both are finite; `None` with fewer than `min_pairs` or a flat signal.
fn correlation(a: &[f32], b: &[f32], lag: i64, min_pairs: usize) -> Option<f64> {
    let start = lag.max(0);
    let end = (b.len() as i64 + lag).min(a.len() as i64);
    if end - start < min_pairs as i64 {
        return None;
    }
    let (mut n, mut sx, mut sy, mut sxx, mut syy, mut sxy) = (0usize, 0.0, 0.0, 0.0, 0.0, 0.0);
    for i in start..end {
        let (x, y) = (a[i as usize], b[(i - lag) as usize]);
        if x.is_finite() && y.is_finite() {
            let (x, y) = (f64::from(x), f64::from(y));
            n += 1;
            sx += x;
            sy += y;
            sxx += x * x;
            syy += y * y;
            sxy += x * y;
        }
    }
    if n < min_pairs {
        return None;
    }
    let nf = n as f64;
    let vx = sxx - sx * sx / nf;
    let vy = syy - sy * sy / nf;
    if vx <= 1e-6 * nf || vy <= 1e-6 * nf {
        return None;
    }
    Some((sxy - sx * sy / nf) / (vx * vy).sqrt())
}

/// Mean correlation over the pairs of signals that can be compared.
fn score(pairs: &[(&[f32], &[f32])], lag: i64, min_pairs: usize) -> Option<f64> {
    let found: Vec<f64> = pairs
        .iter()
        .filter_map(|(a, b)| correlation(a, b, lag, min_pairs))
        .collect();
    (!found.is_empty()).then(|| found.iter().sum::<f64>() / found.len() as f64)
}

/// Finds where `other` starts relative to `base` by matching the streams
/// they share, preferring a match near `clock_lag` (the offset of their
/// recorded start times). `None` when they share no stream or nothing
/// matches well.
pub fn align_streams(base: &Streams, other: &Streams, clock_lag: i64) -> Option<StreamMatch> {
    let keys: Vec<Channel> = ALIGN_CHANNELS
        .iter()
        .copied()
        .filter(|c| base.has(*c) && other.has(*c))
        .take(ALIGN_KEYS)
        .collect();
    if keys.is_empty() {
        return None;
    }
    let shorter = base.len().min(other.len());
    let min_pairs = (shorter / 2).clamp(30, 600);
    let get = |s: &Streams, c: Channel| s.get(c).expect("shared channel").to_vec();

    // Coarse: every lag, in blocks.
    let coarse: Vec<(Vec<f32>, Vec<f32>)> = keys
        .iter()
        .map(|c| {
            (
                blocks(&get(base, *c), COARSE_S),
                blocks(&get(other, *c), COARSE_S),
            )
        })
        .collect();
    let coarse_pairs: Vec<(&[f32], &[f32])> = coarse
        .iter()
        .map(|(a, b)| (a.as_slice(), b.as_slice()))
        .collect();
    let (nb, no) = (coarse[0].0.len() as i64, coarse[0].1.len() as i64);
    let min_blocks = (min_pairs / COARSE_S).max(6);
    let near_clock = |lag_s: i64| (lag_s - clock_lag).abs() <= CLOCK_WINDOW_S;
    let mut best: Option<(f64, i64)> = None;
    let mut near: Option<(f64, i64)> = None;
    for lag in (1 - no)..nb {
        let Some(s) = score(&coarse_pairs, lag, min_blocks) else {
            continue;
        };
        let lag_s = lag * COARSE_S as i64;
        if best.is_none_or(|(b, _)| s > b) {
            best = Some((s, lag_s));
        }
        if near_clock(lag_s) && near.is_none_or(|(b, _)| s > b) {
            near = Some((s, lag_s));
        }
    }
    let (_, centre) = match (best, near) {
        (Some(b), Some(n)) if n.0 >= b.0 - CLOCK_PREFERENCE => n,
        (Some(b), _) => b,
        (None, _) => return None,
    };

    // Fine: each second around the coarse match.
    let full: Vec<(Vec<f32>, Vec<f32>)> = keys
        .iter()
        .map(|c| (get(base, *c), get(other, *c)))
        .collect();
    let full_pairs: Vec<(&[f32], &[f32])> = full
        .iter()
        .map(|(a, b)| (a.as_slice(), b.as_slice()))
        .collect();
    let reach = 2 * COARSE_S as i64;
    let (score, lag) = ((centre - reach)..=(centre + reach))
        .filter_map(|lag| score(&full_pairs, lag, min_pairs).map(|s| (s, lag)))
        .max_by(|a, b| {
            a.0.total_cmp(&b.0)
                .then((b.1 - clock_lag).abs().cmp(&(a.1 - clock_lag).abs()))
        })?;
    (score >= MIN_MATCH_SCORE).then_some(StreamMatch { lag, keys, score })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DuplicatePolicy, ImportOutcome};
    use chrono::{TimeZone, Utc};
    use harrier_core::{SourceFormat, Sport};

    /// A wandering signal, like heart rate, from a fixed seed.
    fn wander(len: usize, seed: u64) -> Vec<f32> {
        let mut x = seed;
        let mut v = 140.0f32;
        (0..len)
            .map(|_| {
                x = x
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                v += ((x >> 33) % 7) as f32 - 3.0;
                v = v.clamp(90.0, 190.0);
                v
            })
            .collect()
    }

    /// Independent values, unlike anything else.
    fn noise(len: usize, seed: u64) -> Vec<f32> {
        let mut x = seed;
        (0..len)
            .map(|_| {
                x = x
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                100.0 + ((x >> 33) % 80) as f32
            })
            .collect()
    }

    fn streams(channels: &[(Channel, Vec<f32>)]) -> Streams {
        let mut s = Streams::new(channels[0].1.len());
        for (c, v) in channels {
            s.insert(*c, v.clone());
        }
        s
    }

    #[test]
    fn aligns_by_a_shared_stream_despite_a_wrong_clock() {
        let hr = wander(3000, 7);
        let base = streams(&[(Channel::Hr, hr.clone())]);
        // The strap started 137 s into the ride and stopped early, with
        // noise and dropouts; its clock is an hour off.
        let strap: Vec<f32> = hr[137..2500]
            .iter()
            .enumerate()
            .map(|(i, v)| match i % 50 {
                0 => f32::NAN,
                k => v + (k % 3) as f32 - 1.0,
            })
            .collect();
        let other = streams(&[(Channel::Hr, strap)]);
        let m = align_streams(&base, &other, 3600).unwrap();
        assert_eq!(m.lag, 137);
        assert_eq!(m.keys, vec![Channel::Hr]);
        assert!(m.score > 0.95, "{m:?}");
    }

    #[test]
    fn unrelated_or_unshared_streams_do_not_align() {
        let base = streams(&[(Channel::Hr, noise(2000, 1))]);
        let other = streams(&[(Channel::Hr, noise(2000, 99))]);
        assert_eq!(align_streams(&base, &other, 0), None);
        let power = streams(&[(Channel::Power, noise(2000, 1))]);
        assert_eq!(align_streams(&base, &power, 0), None);
    }

    #[test]
    fn prefers_the_clock_among_matches_that_look_alike() {
        // A repeating pattern matches every 300 s; the clock picks one.
        let period: Vec<f32> = wander(300, 3);
        let hr: Vec<f32> = period.iter().cycle().take(3000).copied().collect();
        let base = streams(&[(Channel::Hr, hr.clone())]);
        let other = streams(&[(Channel::Hr, hr[600..2400].to_vec())]);
        assert_eq!(align_streams(&base, &other, 610).unwrap().lag, 600);
        assert_eq!(align_streams(&base, &other, 1190).unwrap().lag, 1200);
    }

    fn part(id: ActivityId, start_s: i64, s: Streams) -> Part {
        let start = Utc.with_ymd_and_hms(2025, 6, 1, 8, 0, 0).unwrap();
        Part {
            activity: Activity {
                id,
                equipment_ids: Vec::new(),
                hidden: false,
                fields: NewActivity {
                    athlete_id: 1,
                    start_utc: start + chrono::Duration::seconds(start_s),
                    tz_offset_s: 0,
                    sport: Sport::Bike,
                    sub_sport: None,
                    custom_sport: None,
                    name: format!("Part {id}"),
                    duration_s: s.len() as f64,
                    moving_s: s.len() as f64,
                    distance_m: s
                        .get(Channel::Distance)
                        .and_then(last_finite)
                        .map(f64::from),
                    ascent_m: Some(10.0),
                    device: Some(format!("Device {id}")),
                    format: SourceFormat::Fit,
                    file_hash: Some(format!("hash{id}")),
                    source_path: None,
                    rpe: None,
                    weight_kg: None,
                    workout_zone: None,
                    workout_code: None,
                    keywords: vec![],
                    places: vec![],
                    notes_md: String::new(),
                    manual: false,
                    is_test: false,
                    edited_fields: vec![],
                },
            },
            laps: vec![],
            sets: vec![],
            test_intervals: vec![],
            streams: s,
        }
    }

    fn interval(start_s: f64, end_s: f64) -> TestInterval {
        TestInterval {
            id: None,
            activity_id: 0,
            start_s,
            end_s,
            duration_s: end_s - start_s,
            avg_power: None,
            avg_speed: None,
        }
    }

    #[test]
    fn test_intervals_are_placed_and_an_effort_on_two_recordings_kept_once() {
        let mut a = part(1, 0, streams(&[(Channel::Hr, wander(600, 1))]));
        a.test_intervals = vec![interval(100.0, 400.0), interval(450.0, 500.0)];
        let mut b = part(2, 0, streams(&[(Channel::Hr, wander(600, 1))]));
        // The same 5-minute effort, marked 3 s apart on the other device.
        b.test_intervals = vec![interval(77.0, 378.0), interval(10.0, 20.0)];
        assert_eq!(
            merged_intervals(&[(&a, 0), (&b, 20)]),
            vec![(30.0, 40.0), (97.0, 398.0), (450.0, 500.0)]
        );
    }

    #[test]
    fn combine_adds_streams_and_takes_each_from_its_source() {
        let hr = wander(600, 5);
        let a = part(
            1,
            0,
            streams(&[(Channel::Hr, hr.clone()), (Channel::Speed, vec![8.0; 600])]),
        );
        let mut s = streams(&[
            (Channel::Hr, hr[100..500].iter().map(|v| v + 1.0).collect()),
            (Channel::Power, vec![200.0; 400]),
        ]);
        s.insert_field("Form Power", "Watts", vec![50.0; 400]);
        let b = part(2, 95, s);

        let placed = place_side_by_side(&[a.clone(), b.clone()]);
        assert_eq!(placed[1].offset_s, 100, "{placed:?}");
        assert!(matches!(placed[1].alignment, Alignment::Streams { .. }));

        let parts = [(&a, 0), (&b, 100)];
        let merged = assemble(
            MergeMode::Combine,
            &parts,
            &BTreeMap::new(),
            &LapSource::Part { activity: 1 },
            &BTreeMap::new(),
        );
        let st = &merged.streams;
        assert_eq!(st.len(), 600);
        assert!(st.get(Channel::Power).unwrap()[99].is_nan());
        assert_eq!(st.get(Channel::Power).unwrap()[100], 200.0);
        assert_eq!(st.field("Form Power").unwrap().unit, "Watts");
        assert_eq!(
            st.get(Channel::Hr).unwrap()[150],
            hr[150],
            "first part wins"
        );
        assert_eq!(merged.activity.name, "Part 1");
        assert_eq!(
            merged.activity.device.as_deref(),
            Some("Device 1 + Device 2")
        );
        assert_eq!(merged.activity.duration_s, 600.0);

        // Heart rate chosen from the second part.
        let sources = BTreeMap::from([("hr".to_string(), 2)]);
        let merged = assemble(
            MergeMode::Combine,
            &parts,
            &sources,
            &LapSource::Part { activity: 1 },
            &BTreeMap::new(),
        );
        let hr2 = merged.streams.get(Channel::Hr).unwrap();
        assert_eq!(hr2[150], hr[150] + 1.0);
        assert!(hr2[50].is_nan(), "only the source part's span");
    }

    #[test]
    fn combine_keeps_the_sets_that_record_effort() {
        let set = |load: Option<f64>, rir: Option<f64>| RawSet {
            exercise: "Back Squat".into(),
            reps: Some(5),
            load_kg: load,
            rir,
            ..RawSet::default()
        };
        // A watch counted the sets; the lifting app logged loads and RIR.
        let mut watch = part(1, 0, streams(&[(Channel::Hr, wander(600, 1))]));
        watch.sets = vec![set(None, None), set(None, None), set(None, None)];
        let mut app = part(2, 0, Streams::new(0));
        app.sets = vec![set(Some(100.0), Some(2.0)), set(Some(100.0), Some(1.0))];
        let merged = assemble(
            MergeMode::Combine,
            &[(&watch, 0), (&app, 0)],
            &BTreeMap::new(),
            &LapSource::Part { activity: 1 },
            &BTreeMap::new(),
        );
        assert_eq!(
            merged.sets.iter().map(|s| s.rir).collect::<Vec<_>>(),
            vec![Some(2.0), Some(1.0)]
        );

        // Equally detailed: the first part's.
        app.sets = vec![set(None, None)];
        let merged = assemble(
            MergeMode::Combine,
            &[(&watch, 0), (&app, 0)],
            &BTreeMap::new(),
            &LapSource::Part { activity: 1 },
            &BTreeMap::new(),
        );
        assert_eq!(merged.sets.len(), 3, "more sets win a tie on detail");
        watch.sets.truncate(1);
        let merged = assemble(
            MergeMode::Combine,
            &[(&watch, 0), (&app, 0)],
            &BTreeMap::new(),
            &LapSource::Part { activity: 1 },
            &BTreeMap::new(),
        );
        assert_eq!(merged.sets, watch.sets, "a full tie keeps the first part's");
    }

    #[test]
    fn join_places_parts_in_order_and_carries_distance() {
        let ramp = |n: usize| (0..n).map(|i| i as f32 * 5.0).collect::<Vec<_>>();
        let a = part(1, 0, streams(&[(Channel::Distance, ramp(100))]));
        let b = part(2, 160, streams(&[(Channel::Distance, ramp(50))]));
        let c = part(3, 100, streams(&[(Channel::Distance, ramp(30))]));

        let placed = place_in_sequence(&[a.clone(), b.clone()]);
        assert_eq!(placed[1].offset_s, 160);
        assert_eq!(placed[1].alignment, Alignment::Clock);
        // Out of order in time: straight after.
        let placed = place_in_sequence(&[b.clone(), a.clone()]);
        assert_eq!(placed[1].offset_s, 50);
        assert_eq!(placed[1].alignment, Alignment::Sequence);

        let merged = assemble(
            MergeMode::Join,
            &[(&a, 0), (&b, 160), (&c, 210)],
            &BTreeMap::new(),
            &LapSource::Each,
            &BTreeMap::new(),
        );
        let d = merged.streams.get(Channel::Distance).unwrap();
        assert_eq!(d.len(), 240);
        assert_eq!(d[99], 495.0);
        assert!(d[120].is_nan(), "the pause");
        assert_eq!(d[160], 495.0);
        assert_eq!(d[239], 495.0 + 245.0 + 145.0);
        let moving = merged.streams.get(Channel::Moving).unwrap();
        assert_eq!((moving[50], moving[120], moving[170]), (1.0, 0.0, 1.0));
        assert_eq!(merged.activity.moving_s, 180.0);
        assert_eq!(merged.activity.distance_m, Some(495.0 + 245.0 + 145.0));
        assert_eq!(merged.activity.ascent_m, Some(30.0));
        let laps: Vec<(f64, f64)> = merged.laps.iter().map(|l| (l.start_s, l.end_s)).collect();
        assert_eq!(laps, vec![(0.0, 100.0), (160.0, 210.0), (210.0, 240.0)]);
    }

    fn fixture(name: &str) -> std::path::PathBuf {
        harrier_fixtures::path("activities").join(name)
    }

    const RIDE: &str = "20260201-110758-activity_21769983496.fit";
    const SKI: &str = "20250102-112940-activity_17896212725.fit";

    #[test]
    fn previews_and_commits_a_merge_of_library_and_staged_activities() {
        harrier_fixtures::require!("activities");
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let ImportOutcome::Imported { id: ride } =
            lib.import_file(&fixture(RIDE), DuplicatePolicy::Ask)[0].outcome
        else {
            panic!()
        };
        let ImportOutcome::Staged { id: ski, .. } =
            lib.auto_import_file(&fixture(SKI), crate::auto_import::ReadMode::REVIEW)[0].outcome
        else {
            panic!()
        };

        lib.add_test_interval(ski, 600.0, 900.0).unwrap();
        let setup = lib.suggest_merge(MergeMode::Join, &[ride, ski]).unwrap();
        assert_eq!(setup.activities.len(), 2);
        assert_eq!(setup.test_intervals, vec![0, 1]);
        assert_eq!(
            setup.lengths[0],
            lib.streams(ride, &[]).unwrap().len() as i64
        );
        assert!(
            setup
                .streams
                .iter()
                .any(|s| s.key == StreamKey::Channel(Channel::Hr))
        );
        assert!(lib.suggest_merge(MergeMode::Join, &[ride, ride]).is_err());

        let first = lib.preview_merge(&setup.plan, None).unwrap();
        assert!(lib.list_activities(&Default::default()).unwrap().len() == 1);
        assert!(
            !lib.activity_metrics(first).unwrap().is_empty(),
            "pages show metrics"
        );
        lib.update_activity(
            first,
            &ActivityPatch {
                name: Some("Ride and ski".into()),
                ..Default::default()
            },
        )
        .unwrap();

        // Moving the second part rebuilds the preview, keeping the name.
        let mut plan = setup.plan.clone();
        plan.parts[1].offset_s += 60;
        plan.parts[1].alignment = Alignment::Manual;
        let second = lib.preview_merge(&plan, Some(first)).unwrap();
        assert!(lib.activity(first).is_err());
        let merged = lib.activity(second).unwrap();
        assert_eq!(merged.fields.name, "Ride and ski");
        // Switching field_choices on an unedited field takes effect even when
        // rebuilding from a previous preview.
        lib.update_activity(
            ski,
            &ActivityPatch {
                notes_md: Some("Ski notes".into()),
                ..Default::default()
            },
        )
        .unwrap();
        plan.field_choices
            .insert(MergeField::Notes, MergeFieldChoice::Part { activity: ski });
        let third = lib.preview_merge(&plan, Some(second)).unwrap();
        let merged_third = lib.activity(third).unwrap();
        assert_eq!(merged_third.fields.name, "Ride and ski");
        assert_eq!(merged_third.fields.notes_md, "Ski notes");
        // The ski's interval, moved along with it and measured again.
        let ski_interval = &lib.test_intervals(ski).unwrap()[0];
        let moved = lib.test_intervals(third).unwrap();
        assert_eq!(moved.len(), 1);
        let at = plan.parts[1].offset_s as f64;
        assert_eq!((moved[0].start_s, moved[0].end_s), (600.0 + at, 900.0 + at));
        assert_eq!(moved[0].avg_power, ski_interval.avg_power);
        let ride_len = lib.streams(ride, &[]).unwrap().len();
        let ski_len = lib.streams(ski, &[]).unwrap().len();
        assert_eq!(
            lib.streams(third, &[]).unwrap().len(),
            plan.parts[1].offset_s as usize + ski_len
        );
        assert!(plan.parts[1].offset_s as usize >= ride_len);
        assert!(
            lib.preview_merge(&plan, Some(ride)).is_err(),
            "only previews are replaced"
        );

        // Committing keeps the library ride as a copy and drops the staged ski.
        lib.commit_merge(third, &[ride, ski], MergeSources::Keep)
            .unwrap();
        let listed: Vec<ActivityId> = lib
            .list_activities(&Default::default())
            .unwrap()
            .iter()
            .map(|a| a.id)
            .collect();
        assert_eq!(listed.len(), 2);
        assert!(listed.contains(&ride) && listed.contains(&third));
        assert!(lib.activity(ski).is_err());
        assert_eq!(
            lib.auto_import_file(&fixture(SKI), crate::auto_import::ReadMode::REVIEW)[0].outcome,
            ImportOutcome::Ignored
        );
        assert!(
            lib.commit_merge(second, &[], MergeSources::Keep).is_err(),
            "committed once"
        );
    }

    #[test]
    fn combines_a_real_ride_with_a_strap_that_started_late() {
        harrier_fixtures::require!("activities");
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let bytes = std::fs::read(fixture(RIDE)).unwrap();
        let ImportOutcome::Imported { id: ride } = lib
            .import_bytes(&bytes, None, DuplicatePolicy::Ask)
            .unwrap()[0]
            .outcome
        else {
            panic!()
        };
        // A strap with heart rate only, switched on 300 s in, its clock
        // 20 s fast.
        let mut n = lib.read_bytes(&bytes, None).unwrap().activities.remove(0);
        let hr = n.streams.get(Channel::Hr).unwrap()[300..4000].to_vec();
        n.streams = Streams::new(hr.len());
        n.streams.insert(Channel::Hr, hr);
        n.activity.file_hash = Some("strap".into());
        n.recording = None;
        n.activity.start_utc += chrono::Duration::seconds(320);
        n.laps.clear();
        let strap = insert(&mut lib.conn(), &n, Stage::Review).unwrap();

        let setup = lib
            .suggest_merge(MergeMode::Combine, &[ride, strap])
            .unwrap();
        let part = &setup.plan.parts[1];
        assert_eq!(part.offset_s, 300, "{part:?}");
        // The ride's device lapped every 5 km; the merge rebuilds them.
        let rule = LapRule::Distance { metres: 5000.0 };
        assert_eq!(setup.laps[0].rule, Some(rule));
        assert_eq!(setup.plan.laps, LapSource::Regular { rule });
        let preview = lib.preview_merge(&setup.plan, None).unwrap();
        let laps = lib.laps(preview).unwrap();
        assert_eq!(laps.len(), lib.laps(ride).unwrap().len());
        assert!(laps.windows(2).all(|w| w[0].end_s == w[1].start_s));
        assert!(
            matches!(&part.alignment, Alignment::Streams { keys, .. } if keys == &[Channel::Hr])
        );
        let hr = setup
            .streams
            .iter()
            .find(|s| s.key == StreamKey::Channel(Channel::Hr))
            .unwrap();
        assert_eq!(hr.parts, vec![ride, strap]);
    }

    #[test]
    fn deleting_sources_and_discarding_previews() {
        harrier_fixtures::require!("activities");
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let ids: Vec<ActivityId> = [RIDE, SKI]
            .iter()
            .map(
                |f| match lib.import_file(&fixture(f), DuplicatePolicy::Ask)[0].outcome {
                    ImportOutcome::Imported { id } => id,
                    ref o => panic!("{o:?}"),
                },
            )
            .collect();
        let setup = lib.suggest_merge(MergeMode::Combine, &ids).unwrap();
        assert_eq!(setup.plan.parts[0].alignment, Alignment::First);
        // A year apart, with nothing in common: placed together.
        assert_eq!(setup.plan.parts[1].alignment, Alignment::Unaligned);
        assert_eq!(setup.plan.parts[1].offset_s, 0);
        assert_eq!(setup.plan.sources.get("hr"), Some(&ids[0]));

        let stale = lib.preview_merge(&setup.plan, None).unwrap();
        assert_eq!(lib.discard_merge_previews().unwrap(), 1);
        assert!(lib.activity(stale).is_err());
        let mut far = setup.plan.clone();
        far.parts[1].offset_s = MAX_MERGED_S + 1;
        assert!(lib.preview_merge(&far, None).is_err());
        let preview = lib.preview_merge(&setup.plan, None).unwrap();
        assert!(lib.discard_merge_preview(ids[0]).is_err());

        lib.commit_merge(preview, &ids, MergeSources::Delete)
            .unwrap();
        let listed = lib.list_activities(&Default::default()).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, preview);
        assert!(ids.iter().all(|id| lib.activity(*id).is_err()));
        assert_eq!(lib.ignored_files().unwrap().len(), 2);
        assert!(
            lib.ignored_files()
                .unwrap()
                .iter()
                .all(|f| f.reason == IgnoreReason::Merged)
        );
    }
}
