//! Editing an activity's samples by hand. Edits go into a draft that
//! loads in place of the saved edits wherever asked for (the editor's
//! page shows it as it changes); saving makes it the saved edits, which
//! every chart and metric sees, and discarding drops it. The streams as
//! read stay as they are, so any edit can be taken back.

use harrier_core::{ActivityId, Channel, PoolSwim, StreamKey, Streams};
use harrier_metrics::lengths::{LengthFlag, flag_lengths};
use harrier_metrics::processing::Pinned;
use harrier_store::edits::{self as store, EditState, Overlay, Overlays};
use harrier_store::swims::{self, SwimState};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{Library, Result, ServiceError};

/// Which edits streams load with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum EditsView {
    /// The saved edits.
    #[default]
    Saved,
    /// The draft when there is one, else the saved edits.
    Draft,
    /// None: the streams as read from the file.
    None,
}

/// One cell written by an edit.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
pub struct EditCell {
    /// The value it reads (`null`: a gap), when `edited`.
    pub value: Option<f32>,
    /// False takes the cell back to the value read from the file.
    pub edited: bool,
}

/// A change to the draft.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum EditOp {
    /// Writes `cells` into a stream from second `start` on.
    Write {
        stream: StreamKey,
        start: u32,
        cells: Vec<EditCell>,
    },
    /// Works distance out again from speed over seconds `start..end`,
    /// carrying on from the distance before it, and moves the distance
    /// after it by as much, so it keeps adding up.
    DistanceFromSpeed { start: u32, end: u32 },
    /// Makes `swim` a pool swim's lengths, and its speed, distance, stroke
    /// rate and strokes per length follow them.
    Lengths { swim: PoolSwim },
    /// Splits length `index` in two of half its time: a missed turn.
    SplitLength { index: u32 },
    /// Makes lengths `index` and `index + 1` one: a turn counted that was
    /// not.
    MergeLengths { index: u32 },
    /// Makes length `index` swum or a rest at the wall.
    LengthActive { index: u32, active: bool },
    /// Sets the pool's length, in metres.
    PoolLength { metres: f64 },
}

/// A pool swim's lengths in effect, with those that look miscounted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PoolSwimView {
    pub swim: PoolSwim,
    pub flags: Vec<LengthFlag>,
    /// Whether these are not the lengths read from the file.
    pub edited: bool,
}

/// A stretch of a stream edited by hand: seconds `start..end`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct EditedRange {
    pub stream: StreamKey,
    pub start: u32,
    pub end: u32,
}

/// Where an activity's edits stand.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct EditSummary {
    /// Whether a draft is waiting to be saved or discarded.
    pub draft: bool,
    /// The stretches edited, in the draft when there is one.
    pub edited: Vec<EditedRange>,
}

impl Library {
    /// The edits `view` names for activity `id`.
    pub(crate) fn overlays(&self, id: ActivityId, view: EditsView) -> Result<Overlays> {
        let conn = self.conn();
        Ok(match view {
            EditsView::None => Overlays::new(),
            EditsView::Saved => store::load(&conn, id, EditState::Saved)?,
            EditsView::Draft if store::has_draft(&conn, id)? => {
                store::load(&conn, id, EditState::Draft)?
            }
            EditsView::Draft => store::load(&conn, id, EditState::Saved)?,
        })
    }

    /// The pool swim lengths `view` names for activity `id`, if it has any.
    pub fn pool_swim(&self, id: ActivityId, view: EditsView) -> Result<Option<PoolSwim>> {
        let states: &[SwimState] = match view {
            EditsView::None => &[SwimState::Read],
            EditsView::Saved => &[SwimState::Saved, SwimState::Read],
            EditsView::Draft => &[SwimState::Draft, SwimState::Saved, SwimState::Read],
        };
        Ok(swims::first_of(&self.conn(), id, states)?)
    }

    /// The pool swim lengths `view` names, with those that look
    /// miscounted; none for an activity without lengths.
    pub fn pool_swim_view(&self, id: ActivityId, view: EditsView) -> Result<Option<PoolSwimView>> {
        let Some(swim) = self.pool_swim(id, view)? else {
            return Ok(None);
        };
        let read = self.pool_swim(id, EditsView::None)?;
        Ok(Some(PoolSwimView {
            flags: flag_lengths(&swim),
            edited: read.as_ref() != Some(&swim),
            swim,
        }))
    }

    /// Where activity `id`'s edits stand.
    pub fn edit_summary(&self, id: ActivityId) -> Result<EditSummary> {
        let draft = {
            let conn = self.conn();
            store::has_draft(&conn, id)? || swims::load(&conn, id, SwimState::Draft)?.is_some()
        };
        let overlays = self.overlays(id, EditsView::Draft)?;
        Ok(EditSummary {
            draft,
            edited: ranges(&overlays),
        })
    }

    /// Applies `ops` to activity `id`'s draft, starting one from the saved
    /// edits when there is none.
    pub fn edit_draft(&self, id: ActivityId, ops: &[EditOp]) -> Result<EditSummary> {
        let mut overlays = self.overlays(id, EditsView::Draft)?;
        let read = harrier_store::streams::load(&self.conn(), id, &[])?;
        let len = read.len();
        for op in ops {
            match op {
                EditOp::Write {
                    stream,
                    start,
                    cells,
                } => write(&mut overlays, stream, *start as usize, cells, len)?,
                EditOp::DistanceFromSpeed { start, end } => {
                    let mut now = read.clone();
                    store::apply(&mut now, &overlays);
                    let cells = distance_from_speed(&now, *start as usize, *end as usize)?;
                    write(
                        &mut overlays,
                        &Channel::Distance.into(),
                        *start as usize,
                        &cells,
                        len,
                    )?;
                }
                EditOp::Lengths { swim } => {
                    if swim.lengths.windows(2).any(|w| w[1].start_s < w[0].start_s) {
                        return Err(ServiceError::Invalid("lengths must be in order".into()));
                    }
                    self.set_lengths(id, &read, &mut overlays, swim)?;
                }
                change => {
                    let was = self.pool_swim(id, EditsView::Draft)?.ok_or_else(|| {
                        ServiceError::Invalid("the activity has no lengths".into())
                    })?;
                    let swim = match change {
                        EditOp::SplitLength { index } => was.split(*index as usize),
                        EditOp::MergeLengths { index } => was.merge_next(*index as usize),
                        EditOp::LengthActive { index, active } => {
                            was.with_active(*index as usize, *active)
                        }
                        EditOp::PoolLength { metres } => was.with_pool(*metres),
                        _ => unreachable!("handled above"),
                    }
                    .ok_or_else(|| {
                        ServiceError::Invalid("no such length, or pool length".into())
                    })?;
                    self.set_lengths(id, &read, &mut overlays, &swim)?;
                }
            }
        }
        store::save(&self.conn(), id, EditState::Draft, &overlays)?;
        self.edit_summary(id)
    }

    /// Makes `swim` the draft lengths of activity `id`, writing the cells
    /// that make its streams follow them into `overlays`.
    fn set_lengths(
        &self,
        id: ActivityId,
        read: &Streams,
        overlays: &mut Overlays,
        swim: &PoolSwim,
    ) -> Result<()> {
        let was = self.pool_swim(id, EditsView::Draft)?;
        for (stream, start, cells) in length_cells(read, was.as_ref(), swim) {
            write(overlays, &stream, start, &cells, read.len())?;
        }
        Ok(swims::save(&self.conn(), id, SwimState::Draft, swim)?)
    }

    /// Makes activity `id`'s draft its saved edits, then computes its
    /// metrics again.
    pub fn save_edits(&self, id: ActivityId) -> Result<()> {
        if !self.edit_summary(id)?.draft {
            return Ok(());
        }
        {
            let conn = self.conn();
            let tx = conn.unchecked_transaction()?;
            store::commit_draft(&tx, id)?;
            swims::commit_draft(&tx, id)?;
            harrier_store::metrics::mark_activity_stale(&tx, id)?;
            tx.commit()?;
        }
        self.apply_edited_distance(id)
    }

    /// Drops activity `id`'s draft.
    pub fn discard_edits(&self, id: ActivityId) -> Result<()> {
        let conn = self.conn();
        store::discard_draft(&conn, id)?;
        Ok(swims::delete(&conn, id, SwimState::Draft)?)
    }

    /// Gives the activity the distance its edited distance stream reaches,
    /// when distance was edited.
    pub(crate) fn apply_edited_distance(&self, id: ActivityId) -> Result<()> {
        let overlays = self.overlays(id, EditsView::Saved)?;
        if overlays
            .get(&Channel::Distance.into())
            .is_none_or(Overlay::is_empty)
        {
            return Ok(());
        }
        let s = self.stored_streams(id)?;
        let reached = s
            .get(Channel::Distance)
            .and_then(|d| d.iter().copied().filter(|v| v.is_finite()).reduce(f32::max))
            .map(f64::from);
        Ok(harrier_store::activities::set_distance(
            &self.conn(),
            id,
            reached,
        )?)
    }
}

fn write(
    overlays: &mut Overlays,
    stream: &StreamKey,
    start: usize,
    cells: &[EditCell],
    len: usize,
) -> Result<()> {
    if start + cells.len() > len {
        return Err(ServiceError::Invalid(format!(
            "an edit to {} runs past the activity's end",
            serde_json::to_string(stream).unwrap_or_default()
        )));
    }
    if let StreamKey::Channel(c) = stream
        && c.sources().is_some()
    {
        return Err(ServiceError::Invalid(format!(
            "{c} is worked out from other streams; edit those"
        )));
    }
    let o = overlays
        .entry(stream.clone())
        .or_insert_with(|| Overlay::new(len));
    o.grow(len);
    for (i, cell) in cells.iter().enumerate() {
        o.edited[start + i] = cell.edited;
        o.values[start + i] = match (cell.edited, cell.value) {
            (true, Some(v)) => v,
            _ => f32::NAN,
        };
    }
    Ok(())
}

/// The field a pool swim's strokes per length are kept in.
const STROKES_FIELD: &str = "strokes_per_length";

/// The cells that make a pool swim's streams follow `swim`, over every
/// second its lengths (now or as they `was`) cover: speed, stroke rate and
/// strokes per length from the length under way (gaps between lengths),
/// and distance from the first length on, carried through pauses and to
/// the end. Stroke rate and strokes are written where the streams as
/// `read` have them.
fn length_cells(
    read: &Streams,
    was: Option<&PoolSwim>,
    swim: &PoolSwim,
) -> Vec<(StreamKey, usize, Vec<EditCell>)> {
    let len = read.len() as i64;
    let now = swim.seconds();
    let (from, to) = match was.map(PoolSwim::seconds) {
        Some(w) => ((*w.start()).min(*now.start()), (*w.end()).max(*now.end())),
        None => (*now.start(), *now.end()),
    };
    let (from, to) = (from.max(0), to.min(len - 1));
    if swim.lengths.is_empty() || from > to {
        return Vec::new();
    }
    let start = from as usize;
    let cell = |v: Option<f64>| EditCell {
        value: v.map(|v| v as f32),
        edited: true,
    };
    let readings: Vec<_> = (from..=to).map(|t| swim.reading_at(t as f64)).collect();
    let mut out = vec![(
        StreamKey::from(Channel::Speed),
        start,
        readings.iter().map(|r| cell(r.map(|r| r.speed))).collect(),
    )];
    let mut carried: Option<f64> = None;
    let mut distance: Vec<EditCell> = readings
        .iter()
        .map(|r| {
            carried = r.map(|r| r.distance).or(carried);
            cell(carried)
        })
        .collect();
    let total = swim.distance_m();
    distance.extend((to + 1..len).map(|_| cell(Some(total))));
    out.push((Channel::Distance.into(), start, distance));
    if read.has(Channel::Cadence) {
        let rates = readings.iter().map(|r| cell(r.and_then(|r| r.stroke_rate)));
        out.push((Channel::Cadence.into(), start, rates.collect()));
    }
    if read.field(STROKES_FIELD).is_some() {
        let strokes = readings.iter().map(|r| cell(r.and_then(|r| r.strokes)));
        out.push((
            StreamKey::Field(STROKES_FIELD.into()),
            start,
            strokes.collect(),
        ));
    }
    out
}

/// Distance cells from `start` to the end: worked out from speed over
/// `start..end`, the rest moved by as much.
fn distance_from_speed(s: &Streams, start: usize, end: usize) -> Result<Vec<EditCell>> {
    let (Some(speed), len) = (s.get(Channel::Speed), s.len()) else {
        return Err(ServiceError::Invalid("the activity has no speed".into()));
    };
    let end = end.min(len);
    if start >= end {
        return Ok(Vec::new());
    }
    let old = s
        .get(Channel::Distance)
        .map(<[f32]>::to_vec)
        .unwrap_or_else(|| vec![f32::NAN; len]);
    let before = old[..start]
        .iter()
        .rev()
        .find(|v| v.is_finite())
        .copied()
        .unwrap_or(0.0);
    let mut total = before;
    let mut cells = Vec::with_capacity(len - start);
    for v in &speed[start..end] {
        if v.is_finite() {
            total += v.max(0.0);
        }
        cells.push(EditCell {
            value: Some(total),
            edited: true,
        });
    }
    let was = old[..end].iter().rev().find(|v| v.is_finite()).copied();
    let shift = was.map_or(0.0, |w| total - w);
    for v in &old[end..] {
        cells.push(EditCell {
            value: v.is_finite().then_some(v + shift),
            edited: v.is_finite(),
        });
    }
    Ok(cells)
}

/// The samples of each channel `overlays` edit, which processing leaves as
/// they are.
pub(crate) fn pinned(overlays: &Overlays) -> Pinned {
    overlays
        .iter()
        .filter_map(|(k, o)| match k {
            StreamKey::Channel(c) if !o.is_empty() => Some((*c, o.edited.clone())),
            _ => None,
        })
        .collect()
}

/// The edited stretches of `overlays`, by stream then time.
fn ranges(overlays: &Overlays) -> Vec<EditedRange> {
    let mut out = Vec::new();
    for (key, o) in overlays {
        let mut start = None;
        for i in 0..=o.edited.len() {
            match (o.edited.get(i).copied().unwrap_or(false), start) {
                (true, None) => start = Some(i),
                (false, Some(s)) => {
                    out.push(EditedRange {
                        stream: key.clone(),
                        start: s as u32,
                        end: i as u32,
                    });
                    start = None;
                }
                _ => {}
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::processing::StreamProcessing;

    const RIDE: &str = "activities/20260201-110758-activity_21769983496.fit";

    fn ride() -> (tempfile::TempDir, Library, ActivityId) {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let path = harrier_fixtures::path(RIDE);
        let crate::ImportOutcome::Imported { id } =
            lib.import_file(&path, crate::DuplicatePolicy::Ask)[0].outcome
        else {
            panic!()
        };
        (dir, lib, id)
    }

    fn set(stream: Channel, start: u32, values: &[f32]) -> EditOp {
        EditOp::Write {
            stream: stream.into(),
            start,
            cells: values
                .iter()
                .map(|v| EditCell {
                    value: Some(*v),
                    edited: true,
                })
                .collect(),
        }
    }

    fn hr_at(lib: &Library, id: ActivityId, view: EditsView, i: usize) -> f32 {
        let s = lib
            .streams_by_key_as(
                id,
                &[Channel::Hr.into()],
                &crate::processing::StreamView {
                    processing: StreamProcessing::Unprocessed,
                    edits: view,
                },
            )
            .unwrap();
        s.get(Channel::Hr).unwrap()[i]
    }

    #[test]
    fn drafts_show_where_asked_until_saved() {
        harrier_fixtures::require!(RIDE);
        let (_dir, lib, id) = ride();
        let read = hr_at(&lib, id, EditsView::None, 100);
        lib.recompute_stale(&mut |_, _| ()).unwrap();

        let summary = lib
            .edit_draft(id, &[set(Channel::Hr, 100, &[150.0, 151.0])])
            .unwrap();
        assert!(summary.draft);
        assert_eq!(
            summary.edited,
            vec![EditedRange {
                stream: Channel::Hr.into(),
                start: 100,
                end: 102
            }]
        );
        assert_eq!(hr_at(&lib, id, EditsView::Draft, 100), 150.0);
        assert_eq!(hr_at(&lib, id, EditsView::Saved, 100), read);
        assert_eq!(lib.stale_count().unwrap(), 0, "a draft changes no metric");

        lib.save_edits(id).unwrap();
        assert!(!lib.edit_summary(id).unwrap().draft);
        assert_eq!(hr_at(&lib, id, EditsView::Saved, 100), 150.0);
        assert_eq!(hr_at(&lib, id, EditsView::None, 100), read);
        assert_eq!(
            lib.streams(id, &[Channel::Hr])
                .unwrap()
                .get(Channel::Hr)
                .unwrap()[101],
            151.0
        );
        assert_eq!(lib.stale_count().unwrap(), 1);

        // Taking a cell back to the file's value, then discarding it.
        let back = EditOp::Write {
            stream: Channel::Hr.into(),
            start: 100,
            cells: vec![EditCell {
                value: None,
                edited: false,
            }],
        };
        lib.edit_draft(id, &[back]).unwrap();
        assert_eq!(hr_at(&lib, id, EditsView::Draft, 100), read);
        lib.discard_edits(id).unwrap();
        assert_eq!(hr_at(&lib, id, EditsView::Draft, 100), 150.0);
    }

    #[test]
    fn splitting_a_length_adds_a_pools_distance() {
        const SWIM: &str = "20210809-191609-activity_7284381182.fit";
        harrier_fixtures::require!(SWIM);
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let crate::ImportOutcome::Imported { id } =
            lib.import_file(&harrier_fixtures::path(SWIM), crate::DuplicatePolicy::Ask)[0].outcome
        else {
            panic!()
        };
        let view = lib.pool_swim_view(id, EditsView::Draft).unwrap().unwrap();
        assert_eq!(view.swim.lengths.len(), 80);
        assert!(!view.edited);
        assert!(view.flags.is_empty(), "{:?}", view.flags);

        let distance = |lib: &Library, edits| {
            let s = lib
                .streams_by_key_as(
                    id,
                    &[Channel::Distance.into()],
                    &crate::processing::StreamView {
                        processing: StreamProcessing::Unprocessed,
                        edits,
                    },
                )
                .unwrap();
            let d = s.get(Channel::Distance).unwrap();
            d.iter()
                .copied()
                .filter(|v| v.is_finite())
                .fold(0.0f32, f32::max)
        };
        assert_eq!(distance(&lib, EditsView::Saved), 1900.0);

        let summary = lib
            .edit_draft(id, &[EditOp::SplitLength { index: 5 }])
            .unwrap();
        assert!(summary.draft);
        assert_eq!(distance(&lib, EditsView::Draft), 1925.0);
        assert_eq!(distance(&lib, EditsView::Saved), 1900.0);
        let drafted = lib.pool_swim_view(id, EditsView::Draft).unwrap().unwrap();
        assert_eq!((drafted.swim.lengths.len(), drafted.edited), (81, true));

        lib.save_edits(id).unwrap();
        assert!(!lib.edit_summary(id).unwrap().draft);
        assert_eq!(lib.activity(id).unwrap().fields.distance_m, Some(1925.0));
        assert_eq!(
            lib.pool_swim(id, EditsView::Saved)
                .unwrap()
                .unwrap()
                .lengths
                .len(),
            81
        );
        assert_eq!(
            lib.pool_swim(id, EditsView::None)
                .unwrap()
                .unwrap()
                .lengths
                .len(),
            80
        );

        // Merging them back, then discarding, leaves the saved split.
        lib.edit_draft(id, &[EditOp::MergeLengths { index: 5 }])
            .unwrap();
        assert_eq!(distance(&lib, EditsView::Draft), 1900.0);
        // Undoing sends the lengths as they were.
        let undo = EditOp::Lengths {
            swim: drafted.swim.clone(),
        };
        lib.edit_draft(id, &[undo]).unwrap();
        assert_eq!(distance(&lib, EditsView::Draft), 1925.0);
        lib.edit_draft(id, &[EditOp::PoolLength { metres: 50.0 }])
            .unwrap();
        assert_eq!(distance(&lib, EditsView::Draft), 3850.0);
        lib.discard_edits(id).unwrap();
        assert_eq!(
            lib.pool_swim(id, EditsView::Draft)
                .unwrap()
                .unwrap()
                .lengths
                .len(),
            81
        );
        assert_eq!(distance(&lib, EditsView::Draft), 1925.0);
    }

    #[test]
    fn edits_are_checked() {
        harrier_fixtures::require!(RIDE);
        let (_dir, lib, id) = ride();
        let len = lib.stored_streams(id).unwrap().len() as u32;
        assert!(
            lib.edit_draft(id, &[set(Channel::Hr, len - 1, &[1.0, 2.0])])
                .is_err()
        );
        assert!(
            lib.edit_draft(id, &[set(Channel::GapSpeed, 0, &[1.0])])
                .is_err()
        );
    }

    #[test]
    fn a_treadmill_pace_and_its_distance() {
        let mut s = Streams::new(6);
        s.insert(Channel::Speed, vec![3.0; 6]);
        s.insert(Channel::Distance, vec![0.0, 2.0, 5.0, 9.0, 10.0, 12.0]);
        let cells = distance_from_speed(&s, 1, 4).unwrap();
        let values: Vec<f32> = cells.iter().map(|c| c.value.unwrap()).collect();
        // 0 before, then 3 a second to second 3; the rest moved by 0.
        assert_eq!(values, vec![3.0, 6.0, 9.0, 10.0, 12.0]);
    }

    #[test]
    fn edited_distance_becomes_the_activitys() {
        harrier_fixtures::require!(RIDE);
        let (_dir, lib, id) = ride();
        let len = lib.stored_streams(id).unwrap().len() as u32;
        lib.edit_draft(id, &[EditOp::DistanceFromSpeed { start: 0, end: len }])
            .unwrap();
        lib.save_edits(id).unwrap();
        let s = lib.stored_streams(id).unwrap();
        let speed_sum: f64 = s
            .get(Channel::Speed)
            .unwrap()
            .iter()
            .filter(|v| v.is_finite())
            .map(|v| v.max(0.0) as f64)
            .sum();
        let distance = lib.activity(id).unwrap().fields.distance_m.unwrap();
        assert!((distance - speed_sum).abs() < 1.0, "{distance} {speed_sum}");
    }
}
