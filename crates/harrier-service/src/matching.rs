//! Matching imported activities to library activities. Time comes first:
//! recordings whose starts or ends agree within a tolerance are of one
//! session, and one that starts where the other ends continues it.
//! Recordings of one session are then compared on the streams they share
//! and on their metadata. Within the tolerances, the imported recording is
//! stacked onto the library activity: merged with it, taking what it adds
//! and replacing nothing, with both kept hidden so the merge can be undone
//! like any other, and the verdict kept with the merge.

use std::collections::BTreeMap;

use harrier_core::{Activity, ActivityId, Channel, NewActivity, SourceFormat, Sport, Streams};
use harrier_import::Normalised;
use harrier_store::activities::{self, Stage};
use harrier_store::imports::{ImportMatch, MatchKind, MatchStream, MatchVerdict, StreamDiff};
use harrier_store::{Connection, merges, streams};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::import::{insert, missing_streams};
use crate::merge::{
    Alignment, LapSource, MergeField, MergeFieldChoice, MergeMode, MergePart, MergePlan,
    MergeSources, field_value_of,
};
use crate::{ImportOutcome, Library, Result, ServiceError};

pub const SETTING: &str = "import_match";

/// The default time tolerance, in seconds.
pub const DEFAULT_TIME_TOLERANCE_S: i64 = 60;
/// GoldenCheetah may save a start in the computer's time zone rather than
/// the recording's: up to this far apart, starts a whole number of half
/// hours apart (within the time tolerance) can be one session.
const TZ_SLIP_MAX_S: i64 = 14 * 3600;
/// How far back an activity the imported one continues may have started.
const LOOKBACK_S: i64 = 2 * 86_400;
/// Relative difference within which durations or distances agree, for
/// the time-zone check.
const CLOSE: f64 = 0.05;
/// Seconds between samples while searching for the best offset.
const SEARCH_STEP: usize = 5;

/// How imported activities are matched to library ones.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct MatchOptions {
    /// Fold an imported activity that matches a library one within the
    /// tolerances into it, instead of importing it or offering it for
    /// review.
    pub auto: bool,
    /// Seconds within which starts, ends, or one's end and the other's
    /// start count as the same time.
    pub time_tolerance_s: i64,
    /// Tolerance for every stream: the mean difference as a percentage of
    /// the library stream's spread.
    pub stream_tolerance_pct: f64,
    /// Tolerances replacing the global one for some streams.
    pub overrides: BTreeMap<MatchStream, f64>,
}

impl Default for MatchOptions {
    fn default() -> Self {
        Self {
            auto: true,
            time_tolerance_s: DEFAULT_TIME_TOLERANCE_S,
            stream_tolerance_pct: 1.0,
            overrides: BTreeMap::new(),
        }
    }
}

impl MatchOptions {
    pub fn tolerance(&self, s: MatchStream) -> f64 {
        self.overrides
            .get(&s)
            .copied()
            .unwrap_or(self.stream_tolerance_pct)
    }

    /// Whether the imported activity is close enough to fold into the
    /// library one: of the same session, adding no time, no metadata in
    /// conflict, and every shared stream within its tolerance.
    pub fn accepts(&self, m: &ImportMatch) -> bool {
        m.kind == MatchKind::Same
            && !m.streams.is_empty()
            && m.conflicts.is_empty()
            && m.extends_s <= self.time_tolerance_s
            && m.streams
                .iter()
                .all(|d| d.diff_pct <= self.tolerance(d.stream))
    }

    fn verdict(&self, measured: ImportMatch, added: Vec<String>) -> MatchVerdict {
        MatchVerdict {
            tolerances: measured
                .streams
                .iter()
                .map(|d| (d.stream, self.tolerance(d.stream)))
                .collect(),
            time_tolerance_s: self.time_tolerance_s,
            measured,
            added,
        }
    }

    fn check(&self) -> Result<()> {
        let pcts =
            std::iter::once(self.stream_tolerance_pct).chain(self.overrides.values().copied());
        if self.time_tolerance_s < 0 || pcts.into_iter().any(|p| !(p.is_finite() && p >= 0.0)) {
            return Err(ServiceError::Invalid(
                "tolerances must be zero or more".into(),
            ));
        }
        Ok(())
    }
}

// ---- time ------------------------------------------------------------------

/// A library activity matching an imported one by time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TimeMatch<'a> {
    pub existing: &'a Activity,
    pub kind: MatchKind,
    /// Seconds from the library activity's start to the imported one's,
    /// by the clocks (less any time-zone slip).
    pub offset_s: i64,
}

/// Seconds either side of an imported activity's start that a library
/// activity it matches can start.
fn window_s(a: &NewActivity, tol: i64) -> i64 {
    LOOKBACK_S.max(a.duration_s as i64) + tol
}

/// The library activities, sorted by start, that may match `a` by time.
pub(crate) fn near<'a>(sorted: &'a [Activity], a: &NewActivity, tol: i64) -> &'a [Activity] {
    let (t, w) = (a.start_utc.timestamp(), window_s(a, tol));
    let lo = sorted.partition_point(|b| b.fields.start_utc.timestamp() < t - w);
    let hi = sorted.partition_point(|b| b.fields.start_utc.timestamp() <= t + w);
    &sorted[lo..hi]
}

/// The library activity `a` matches best by time: one of the same session
/// before one it continues, then the closest.
pub(crate) fn match_by_time<'a>(
    library: &'a [Activity],
    a: &NewActivity,
    tol: i64,
) -> Option<TimeMatch<'a>> {
    library
        .iter()
        .filter_map(|e| {
            relation(&e.fields, a, tol).map(|(kind, offset_s, gap)| {
                (
                    TimeMatch {
                        existing: e,
                        kind,
                        offset_s,
                    },
                    gap,
                )
            })
        })
        .min_by_key(|(m, gap)| (m.kind != MatchKind::Same, *gap))
        .map(|(m, _)| m)
}

/// How `a` lies in time against `e`: the kind, the offset of their starts,
/// and how far off the agreeing times are.
fn relation(e: &NewActivity, a: &NewActivity, tol: i64) -> Option<(MatchKind, i64, i64)> {
    let start = (a.start_utc - e.start_utc).num_seconds();
    let (e_len, a_len) = (e.duration_s as i64, a.duration_s as i64);
    let end = start + a_len - e_len;
    if start.abs() <= tol || end.abs() <= tol {
        return Some((MatchKind::Same, start, start.abs().min(end.abs())));
    }
    if let Some(slip) = tz_slip(e, a, start, tol) {
        let offset = start - slip;
        return Some((MatchKind::Same, offset, offset.abs()));
    }
    let after = start - e_len;
    let before = start + a_len;
    (after.abs() <= tol || before.abs() <= tol)
        .then(|| (MatchKind::Continues, start, after.abs().min(before.abs())))
}

/// The time-zone slip between a GoldenCheetah file and another recording
/// of the same session: starts a whole number of half hours apart, with
/// durations and the sport or distance agreeing.
fn tz_slip(e: &NewActivity, a: &NewActivity, start: i64, tol: i64) -> Option<i64> {
    let gc = a.format == SourceFormat::GoldenCheetah || e.format == SourceFormat::GoldenCheetah;
    if !gc || start.abs() > TZ_SLIP_MAX_S + tol {
        return None;
    }
    let slip = (start as f64 / 1800.0).round() as i64 * 1800;
    (slip != 0
        && (start - slip).abs() <= tol
        && close(a.duration_s, e.duration_s)
        && (a.sport == e.sport || distances_close(a.distance_m, e.distance_m)))
    .then_some(slip)
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() / a.max(b).max(1.0) <= CLOSE
}

fn distances_close(a: Option<f64>, b: Option<f64>) -> bool {
    matches!((a, b), (Some(a), Some(b)) if a > 50.0 && b > 50.0 && close(a, b))
}

/// Whether two sports can be one session's: the same, the same sub-sport
/// (GoldenCheetah maps some differently, e.g. FIT `other/yoga` and GC
/// `strength/yoga`), other and strength, or the same distance.
fn sports_compatible(a: &NewActivity, b: &NewActivity) -> bool {
    let same_sub = a
        .sub_sport
        .as_deref()
        .zip(b.sub_sport.as_deref())
        .is_some_and(|(x, y)| x.eq_ignore_ascii_case(y));
    a.sport == b.sport
        || same_sub
        || matches!(
            (a.sport, b.sport),
            (Sport::Other, Sport::Strength) | (Sport::Strength, Sport::Other)
        )
        || distances_close(a.distance_m, b.distance_m)
}

// ---- streams ---------------------------------------------------------------

/// One stream to compare: values per second, or positions.
enum Series<'a> {
    Scalar(&'a [f32]),
    Position(&'a [f32], &'a [f32]),
}

impl Series<'_> {
    fn of(s: &Streams, m: MatchStream) -> Option<Series<'_>> {
        let one = |c: Channel| s.get(c).map(Series::Scalar);
        match m {
            MatchStream::Hr => one(Channel::Hr),
            MatchStream::Speed => one(Channel::Speed),
            MatchStream::Power => one(Channel::Power),
            MatchStream::Cadence => one(Channel::Cadence),
            MatchStream::Alt => one(Channel::Alt),
            MatchStream::Position => {
                Some(Series::Position(s.get(Channel::Lat)?, s.get(Channel::Lon)?))
            }
        }
    }

    fn len(&self) -> usize {
        match self {
            Series::Scalar(v) => v.len(),
            Series::Position(lat, lon) => lat.len().min(lon.len()),
        }
    }

    /// How far apart sample `i` of this series and sample `j` of `other`
    /// are, if both are recorded.
    fn gap(&self, i: usize, other: &Series, j: usize) -> Option<f64> {
        match (self, other) {
            (Series::Scalar(a), Series::Scalar(b)) => {
                let (x, y) = (a[i], b[j]);
                (x.is_finite() && y.is_finite()).then(|| f64::from((x - y).abs()))
            }
            (Series::Position(la, oa), Series::Position(lb, ob)) => {
                let p = [la[i], oa[i], lb[j], ob[j]];
                p.iter()
                    .all(|v| v.is_finite())
                    .then(|| metres(p[0], p[1], p[2], p[3]))
            }
            _ => None,
        }
    }

    /// The spread of the values (5th to 95th percentile); for positions,
    /// the diagonal of that box in metres.
    fn spread(&self) -> f64 {
        match self {
            Series::Scalar(v) => range(v),
            Series::Position(lat, lon) => {
                let mid = percentile(lat, 0.5).unwrap_or(0.0);
                let dy = range(lat) * 110_540.0;
                let dx = range(lon) * 111_320.0 * mid.to_radians().cos();
                dx.hypot(dy)
            }
        }
    }
}

/// Metres between two positions, flat-earth (fine for metres apart).
fn metres(lat_a: f32, lon_a: f32, lat_b: f32, lon_b: f32) -> f64 {
    let lat = f64::from(lat_a).to_radians();
    let dy = f64::from(lat_a - lat_b) * 110_540.0;
    let dx = f64::from(lon_a - lon_b) * 111_320.0 * lat.cos();
    dx.hypot(dy)
}

fn percentile(v: &[f32], q: f64) -> Option<f64> {
    let mut finite: Vec<f32> = v.iter().copied().filter(|x| x.is_finite()).collect();
    if finite.is_empty() {
        return None;
    }
    finite.sort_by(f32::total_cmp);
    Some(f64::from(
        finite[((finite.len() - 1) as f64 * q).round() as usize],
    ))
}

fn range(v: &[f32]) -> f64 {
    percentile(v, 0.95).unwrap_or(0.0) - percentile(v, 0.05).unwrap_or(0.0)
}

/// The smallest spread a stream is measured against, so a flat stream
/// does not make small differences look large.
fn spread_floor(m: MatchStream) -> f64 {
    match m {
        MatchStream::Hr | MatchStream::Cadence | MatchStream::Alt => 5.0,
        MatchStream::Speed => 0.5,
        MatchStream::Power => 20.0,
        MatchStream::Position => 50.0,
    }
}

/// The mean gap of `other` placed `offset` seconds into `base`, looking at
/// every `step`th second, and the seconds compared.
fn mean_gap(base: &Series, other: &Series, offset: i64, step: usize) -> (f64, usize) {
    let from = offset.max(0) as usize;
    let to = (other.len() as i64 + offset).clamp(0, base.len() as i64) as usize;
    let (sum, n) = (from..to)
        .step_by(step)
        .filter_map(|i| base.gap(i, other, (i as i64 - offset) as usize))
        .fold((0.0, 0usize), |(s, n), g| (s + g, n + 1));
    (
        if n == 0 {
            f64::INFINITY
        } else {
            sum / n as f64
        },
        n * step,
    )
}

/// A stream both recordings have, ready to compare.
struct Shared<'a> {
    stream: MatchStream,
    base: Series<'a>,
    other: Series<'a>,
    spread: f64,
}

impl Shared<'_> {
    fn pct(&self, offset: i64, step: usize) -> (f64, usize) {
        let (gap, n) = mean_gap(&self.base, &self.other, offset, step);
        (gap / self.spread * 100.0, n)
    }
}

/// Places `other` against `base` where their shared streams agree best,
/// searching `search_s` seconds either side of `clock_offset`, and measures
/// each shared stream there. Streams with too little overlap are left out.
pub(crate) fn compare_streams(
    base: &Streams,
    other: &Streams,
    clock_offset: i64,
    search_s: i64,
) -> (i64, Vec<StreamDiff>) {
    let shared: Vec<Shared> = MatchStream::ALL
        .into_iter()
        .filter_map(|m| {
            let (b, o) = (Series::of(base, m)?, Series::of(other, m)?);
            Some(Shared {
                stream: m,
                spread: b.spread().max(spread_floor(m)),
                base: b,
                other: o,
            })
        })
        .collect();
    if shared.is_empty() {
        return (clock_offset, Vec::new());
    }
    let score = |offset: i64, step: usize| -> f64 {
        let pcts: Vec<f64> = shared
            .iter()
            .map(|s| s.pct(offset, step).0)
            .filter(|p| p.is_finite())
            .collect();
        if pcts.is_empty() {
            f64::INFINITY
        } else {
            pcts.iter().sum::<f64>() / pcts.len() as f64
        }
    };
    let best = |offsets: &mut dyn Iterator<Item = i64>, step: usize| -> i64 {
        offsets
            .map(|o| (score(o, step), o))
            .min_by(|a, b| {
                a.0.total_cmp(&b.0)
                    .then((a.1 - clock_offset).abs().cmp(&(b.1 - clock_offset).abs()))
            })
            .map_or(clock_offset, |(_, o)| o)
    };
    let search = search_s.max(SEARCH_STEP as i64);
    let rough = best(
        &mut (clock_offset - search..=clock_offset + search).step_by(SEARCH_STEP),
        SEARCH_STEP,
    );
    let reach = SEARCH_STEP as i64;
    let offset = best(&mut (rough - reach..=rough + reach), 1);

    let shorter = base.len().min(other.len());
    let enough = (shorter / 4).max(30);
    let diffs = shared
        .iter()
        .filter_map(|s| {
            let (pct, seconds) = s.pct(offset, 1);
            (seconds >= enough && pct.is_finite()).then(|| StreamDiff {
                stream: s.stream,
                diff_pct: (pct * 1000.0).round() / 1000.0,
                seconds: seconds as u32,
            })
        })
        .collect();
    (offset, diffs)
}

// ---- metadata --------------------------------------------------------------

/// Metadata both hold with different values, by edit key. Sports that can
/// be one session's do not conflict.
fn conflicts(existing: &Activity, incoming: &NewActivity) -> Vec<String> {
    let inc = unstored(incoming);
    MergeField::ALL
        .into_iter()
        .filter(|f| *f != MergeField::Sport || !sports_compatible(&existing.fields, incoming))
        .filter(|f| {
            let ((a, na), (b, nb)) = (field_value_of(existing, *f), field_value_of(&inc, *f));
            !a.empty && !b.empty && na != nb
        })
        .map(|f| f.edit_key().to_string())
        .collect()
}

/// An imported activity as an unstored one, to compare its fields.
fn unstored(incoming: &NewActivity) -> Activity {
    Activity {
        id: 0,
        equipment_ids: Vec::new(),
        hidden: false,
        fields: incoming.clone(),
    }
}

/// The metadata sections stacking takes from `incoming`: those the library
/// activity leaves empty and `incoming` fills, never the sport.
fn filled_fields(existing: &Activity, incoming: &NewActivity) -> Vec<MergeField> {
    let inc = unstored(incoming);
    MergeField::ALL
        .into_iter()
        .filter(|f| {
            *f != MergeField::Sport
                && field_value_of(existing, *f).0.empty
                && !field_value_of(&inc, *f).0.empty
        })
        .collect()
}

/// How stacking merges `incoming` onto `existing`, `offset_s` after its
/// start: every stream both have, the laps and every metadata section but
/// the `filled` ones from `existing`; the rest from `incoming`.
fn stacking_plan(
    existing: ActivityId,
    incoming: ActivityId,
    offset_s: i64,
    have: &Streams,
    from: &Streams,
    filled: &[MergeField],
) -> MergePlan {
    let keys = have
        .channels()
        .map(|(c, _)| c.as_str().to_string())
        .chain(have.fields().map(|(k, _)| k.to_string()));
    let sources = keys
        .filter(|k| {
            from.channels().any(|(c, _)| c.as_str() == k) || from.fields().any(|(f, _)| f == k)
        })
        .map(|k| (k, existing))
        .collect();
    let field_choices = MergeField::ALL
        .into_iter()
        .map(|f| {
            let activity = if filled.contains(&f) {
                incoming
            } else {
                existing
            };
            (f, MergeFieldChoice::Part { activity })
        })
        .collect();
    MergePlan {
        mode: MergeMode::Combine,
        parts: vec![
            MergePart {
                activity: existing,
                offset_s: 0,
                alignment: Alignment::First,
            },
            MergePart {
                activity: incoming,
                offset_s,
                alignment: Alignment::Clock,
            },
        ],
        sources,
        laps: LapSource::Part { activity: existing },
        field_choices,
    }
}

/// Compares an imported activity with the library one it matches by time.
pub(crate) fn compare(
    t: &TimeMatch,
    have: &Streams,
    incoming: &NewActivity,
    from: &Streams,
    tol: i64,
) -> ImportMatch {
    let existing = t.existing;
    if t.kind == MatchKind::Continues {
        return ImportMatch {
            existing: existing.id,
            kind: t.kind,
            offset_s: t.offset_s,
            extends_s: incoming.duration_s as i64,
            streams: Vec::new(),
            conflicts: Vec::new(),
        };
    }
    let (offset_s, streams) = compare_streams(have, from, t.offset_s, tol);
    let (base_len, len) = if have.is_empty() || from.is_empty() {
        (
            existing.fields.duration_s as i64,
            incoming.duration_s as i64,
        )
    } else {
        (have.len() as i64, from.len() as i64)
    };
    ImportMatch {
        existing: existing.id,
        kind: t.kind,
        offset_s,
        extends_s: (-offset_s).max(0) + (offset_s + len - base_len).max(0),
        streams,
        conflicts: conflicts(existing, incoming),
    }
}

/// What an imported activity comes to against the library.
pub(crate) enum Resolution {
    /// It matched a library activity within the tolerances and was folded
    /// into it.
    Folded(ImportOutcome),
    /// It matches no library activity by time.
    Unmatched,
    /// It matches one by time, but not closely enough to fold in.
    Candidate(ImportMatch),
}

impl Library {
    pub fn match_options(&self) -> Result<MatchOptions> {
        Ok(match self.setting(SETTING)? {
            Some(v) => {
                serde_json::from_value(v).map_err(|e| ServiceError::Invalid(e.to_string()))?
            }
            None => MatchOptions::default(),
        })
    }

    pub fn set_match_options(&self, options: &MatchOptions) -> Result<()> {
        options.check()?;
        let value =
            serde_json::to_value(options).map_err(|e| ServiceError::Invalid(e.to_string()))?;
        self.set_setting(SETTING, &value)
    }

    /// How `a` with streams `from` compares with the library activity it
    /// matches by time, if any.
    pub(crate) fn measure(
        &self,
        conn: &Connection,
        a: &NewActivity,
        from: &Streams,
        tol: i64,
    ) -> Result<Option<ImportMatch>> {
        let near = activities::find_near(conn, self.athlete(), a.start_utc, window_s(a, tol))?;
        let Some(t) = match_by_time(&near, a, tol) else {
            return Ok(None);
        };
        let have = streams::load(conn, t.existing.id, &[])?;
        Ok(Some(compare(&t, &have, a, from, tol)))
    }

    /// Matches an imported activity to the library; with `fold`, folds it
    /// into the library activity it matches within the tolerances.
    pub(crate) fn resolve(&self, n: &Normalised, fold: bool) -> Result<Resolution> {
        let options = self.match_options()?;
        let measured = self.measure(
            &self.conn(),
            &n.activity,
            &n.streams,
            options.time_tolerance_s,
        )?;
        Ok(match measured {
            None => Resolution::Unmatched,
            Some(m) if fold && options.auto && options.accepts(&m) => {
                let incoming = insert(&mut self.conn(), n, Stage::Review)?;
                Resolution::Folded(self.stack(incoming, m, &options)?)
            }
            Some(m) => Resolution::Candidate(m),
        })
    }

    /// Stacks activity `incoming` (waiting for review, or in the library)
    /// onto the library activity `m` matched: merges the two, adding what
    /// `incoming` has that the library one lacks (streams, fields and
    /// metadata) and replacing nothing, as a merge that hides both so it
    /// can be undone, keeping the verdict with it. Returns the merged
    /// activity as `existing`, with what was added.
    pub(crate) fn stack(
        &self,
        incoming: ActivityId,
        m: ImportMatch,
        options: &MatchOptions,
    ) -> Result<ImportOutcome> {
        let existing = m.existing;
        let (kept, other) = (self.activity(existing)?, self.activity(incoming)?);
        let (have, from) = (
            self.stored_streams(existing)?,
            self.stored_streams(incoming)?,
        );
        let (channels, fields) = missing_streams(&have, &from);
        let filled = filled_fields(&kept, &other.fields);
        let plan = stacking_plan(existing, incoming, m.offset_s, &have, &from, &filled);
        let added: Vec<String> = channels
            .iter()
            .map(|c| c.as_str().to_string())
            .chain(fields)
            .chain(filled.iter().map(|f| f.edit_key().to_string()))
            .collect();
        let merged = self.preview_merge(&plan, None)?;
        self.commit_merge(merged, &[existing, incoming], MergeSources::Hide)?;
        let verdict = serde_json::to_string(&options.verdict(m, added.clone()))
            .map_err(harrier_store::StoreError::from)?;
        merges::save_verdict(&self.conn(), merged, &verdict)?;
        Ok(ImportOutcome::Matched {
            existing: merged,
            added,
        })
    }

    /// Why the merged activity `id` was stacked on import, if it was.
    pub fn merge_verdict(&self, id: ActivityId) -> Result<Option<MatchVerdict>> {
        let json = merges::verdict(&self.conn(), id)?;
        json.map(|j| serde_json::from_str(&j).map_err(|e| ServiceError::Invalid(e.to_string())))
            .transpose()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};

    fn activity(id: i64, start_s: i64, duration_s: f64) -> Activity {
        Activity {
            id,
            equipment_ids: Vec::new(),
            hidden: false,
            fields: NewActivity {
                athlete_id: 1,
                start_utc: Utc.timestamp_opt(1_700_000_000 + start_s, 0).unwrap(),
                tz_offset_s: 0,
                sport: Sport::Bike,
                sub_sport: None,
                custom_sport: None,
                name: String::new(),
                duration_s,
                moving_s: duration_s,
                distance_m: None,
                ascent_m: None,
                device: None,
                format: SourceFormat::Fit,
                file_hash: None,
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
        }
    }

    fn streams(channels: &[(Channel, Vec<f32>)]) -> Streams {
        let mut s = Streams::new(channels[0].1.len());
        for (c, v) in channels {
            s.insert(*c, v.clone());
        }
        s
    }

    /// A wandering signal, like heart rate, from a fixed seed.
    fn wander(len: usize, seed: u64) -> Vec<f32> {
        let mut x = seed;
        let mut v = 140.0f32;
        (0..len)
            .map(|_| {
                x = x
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                v = (v + ((x >> 33) % 7) as f32 - 3.0).clamp(90.0, 190.0);
                v
            })
            .collect()
    }

    #[test]
    fn matches_by_starts_ends_or_one_continuing_the_other() {
        let library = [activity(1, 0, 3600.0), activity(2, 10_000, 1800.0)];
        let m = |start, len| {
            match_by_time(&library, &activity(9, start, len).fields, 60)
                .map(|t| (t.existing.id, t.kind, t.offset_s))
        };
        assert_eq!(
            m(30, 3000.0),
            Some((1, MatchKind::Same, 30)),
            "starts agree"
        );
        assert_eq!(
            m(600, 3000.0),
            Some((1, MatchKind::Same, 600)),
            "ends agree"
        );
        assert_eq!(
            m(3620, 900.0),
            Some((1, MatchKind::Continues, 3620)),
            "starts as it ends"
        );
        assert_eq!(
            m(10_000 - 1210, 1200.0),
            Some((2, MatchKind::Continues, -1210)),
            "ends as it starts"
        );
        assert_eq!(m(1200, 1200.0), None, "inside, but neither end agrees");
        assert_eq!(m(5000, 600.0), None);
    }

    #[test]
    fn a_goldencheetah_time_zone_slip_is_the_same_session() {
        let mut fit = activity(1, 0, 3600.0);
        fit.fields.format = SourceFormat::Fit;
        let mut gc = activity(9, 6 * 3600 + 20, 3610.0).fields;
        gc.format = SourceFormat::GoldenCheetah;
        let t = match_by_time(std::slice::from_ref(&fit), &gc, 60).unwrap();
        assert_eq!((t.kind, t.offset_s), (MatchKind::Same, 20));
        // Not for two device files, nor for a different duration.
        gc.format = SourceFormat::Fit;
        assert!(match_by_time(std::slice::from_ref(&fit), &gc, 60).is_none());
        gc.format = SourceFormat::GoldenCheetah;
        gc.duration_s = 1800.0;
        assert!(match_by_time(std::slice::from_ref(&fit), &gc, 60).is_none());
    }

    #[test]
    fn identical_streams_line_up_and_measure_nothing() {
        let hr = wander(3000, 3);
        let base = streams(&[(Channel::Hr, hr.clone())]);
        // The same data starting 12 s later, though the clocks say 5 s.
        let other = streams(&[(Channel::Hr, hr[12..].to_vec())]);
        let (offset, diffs) = compare_streams(&base, &other, 5, 60);
        assert_eq!(offset, 12);
        assert_eq!(diffs.len(), 1);
        assert_eq!(diffs[0].diff_pct, 0.0);
        assert_eq!(diffs[0].seconds, 2988);
    }

    #[test]
    fn different_streams_measure_their_difference() {
        let hr = wander(3000, 3);
        let base = streams(&[(Channel::Hr, hr.clone()), (Channel::Speed, vec![8.0; 3000])]);
        // An optical sensor reading 4 bpm high, and no speed.
        let other = streams(&[(Channel::Hr, hr.iter().map(|v| v + 4.0).collect())]);
        let (_, diffs) = compare_streams(&base, &other, 0, 60);
        assert_eq!(diffs.len(), 1);
        let spread = range(&hr);
        assert!(
            (diffs[0].diff_pct - 4.0 / spread * 100.0).abs() < 0.01,
            "{diffs:?}"
        );
        // Nothing shared, nothing measured.
        let gps = streams(&[
            (Channel::Lat, vec![51.0; 3000]),
            (Channel::Lon, vec![0.0; 3000]),
        ]);
        assert_eq!(compare_streams(&base, &gps, 7, 60), (7, vec![]));
    }

    #[test]
    fn positions_differ_in_metres_of_the_track() {
        let n = 2000;
        let lat: Vec<f32> = (0..n).map(|i| 51.0 + i as f32 * 1e-4).collect();
        let lon = vec![0.0f32; n];
        let base = streams(&[(Channel::Lat, lat.clone()), (Channel::Lon, lon.clone())]);
        // Ten metres east all the way.
        let east = 10.0 / (111_320.0 * 51.1f32.to_radians().cos());
        let other = streams(&[(Channel::Lat, lat), (Channel::Lon, vec![east; n])]);
        let (_, diffs) = compare_streams(&base, &other, 0, 0);
        let track_m = 0.9 * (n as f64 - 1.0) * 1e-4 * 110_540.0;
        assert!(
            (diffs[0].diff_pct - 10.0 / track_m * 100.0).abs() < 0.02,
            "{diffs:?}"
        );
    }

    fn same(streams: Vec<StreamDiff>, extends_s: i64, conflicts: Vec<String>) -> ImportMatch {
        ImportMatch {
            existing: 1,
            kind: MatchKind::Same,
            offset_s: 0,
            extends_s,
            streams,
            conflicts,
        }
    }

    fn diff(stream: MatchStream, diff_pct: f64) -> StreamDiff {
        StreamDiff {
            stream,
            diff_pct,
            seconds: 3600,
        }
    }

    #[test]
    fn accepts_only_close_recordings_of_one_session() {
        let mut o = MatchOptions::default();
        let close = || vec![diff(MatchStream::Hr, 0.5), diff(MatchStream::Speed, 0.9)];
        assert!(o.accepts(&same(close(), 0, vec![])));
        assert!(!o.accepts(&same(vec![], 0, vec![])), "nothing compared");
        assert!(!o.accepts(&same(close(), 600, vec![])), "adds time");
        assert!(
            !o.accepts(&same(close(), 0, vec!["name".into()])),
            "metadata differ"
        );
        assert!(!o.accepts(&same(vec![diff(MatchStream::Hr, 1.5)], 0, vec![])));
        o.overrides.insert(MatchStream::Hr, 2.0);
        assert!(o.accepts(&same(vec![diff(MatchStream::Hr, 1.5)], 0, vec![])));
        let mut continues = same(close(), 0, vec![]);
        continues.kind = MatchKind::Continues;
        assert!(!o.accepts(&continues));
        o.auto = false;
        assert!(
            o.accepts(&same(close(), 0, vec![])),
            "auto only decides whether to fold"
        );
    }

    #[test]
    fn only_differing_metadata_conflicts_and_blanks_are_filled() {
        let mut existing = activity(1, 0, 3600.0);
        existing.fields.name = "Hill reps".into();
        existing.fields.rpe = Some(7.0);
        let mut gc = activity(2, 0, 3600.0).fields;
        gc.name = "Hill reps".into();
        gc.rpe = Some(7.0);
        gc.weight_kg = Some(70.5);
        gc.notes_md = "Windy".into();
        assert!(conflicts(&existing, &gc).is_empty());
        assert_eq!(
            filled_fields(&existing, &gc),
            vec![MergeField::Weight, MergeField::Notes]
        );

        // Stacking takes those from the import, and the rest, and shared
        // streams, from the library activity.
        let mut have = Streams::new(10);
        have.insert(Channel::Hr, vec![120.0; 10]);
        let mut from = Streams::new(10);
        from.insert(Channel::Hr, vec![121.0; 10]);
        from.insert(Channel::Power, vec![200.0; 10]);
        let plan = stacking_plan(1, 2, 5, &have, &from, &[MergeField::Notes]);
        assert_eq!(plan.sources.get("hr"), Some(&1));
        assert_eq!(plan.sources.get("power"), None, "only the import has it");
        assert_eq!(plan.parts[1].offset_s, 5);
        assert_eq!(
            plan.field_choices[&MergeField::Notes],
            MergeFieldChoice::Part { activity: 2 }
        );
        assert_eq!(
            plan.field_choices[&MergeField::Name],
            MergeFieldChoice::Part { activity: 1 }
        );

        gc.rpe = Some(8.0);
        gc.sport = Sport::Run;
        assert_eq!(conflicts(&existing, &gc), vec!["sport", "rpe"]);
    }
}
