//! The laps of a merged activity.
//!
//! Laps a device made every so many metres or seconds (auto-lap) are
//! rebuilt over the whole merged activity, so no short lap is left where
//! the recordings meet. Other laps (pressed by hand, workout steps) are
//! kept: for a Join each part's in turn; for a Combine the chosen part's,
//! and where another recording runs on well before or after it, that
//! recording's laps there, with a lap ending at each junction.

use harrier_core::{ActivityId, Channel, Lap, Streams};
use serde::{Deserialize, Serialize};
use specta::Type;

use super::{MergeMode, Part};

/// How a device split laps regularly.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "by", rename_all = "snake_case")]
pub enum LapRule {
    Distance {
        metres: f64,
    },
    /// Every so many seconds of recording.
    Time {
        seconds: f64,
    },
}

/// Where the merged activity's laps come from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LapSource {
    /// Rebuilt over the whole merged activity.
    Regular { rule: LapRule },
    /// One part's laps (Combine). Where other recordings run on well
    /// before or after it, the longest one's laps there, with a lap
    /// ending at each junction.
    Part { activity: ActivityId },
    /// Each part's own laps in turn (Join).
    Each,
}

/// A part's laps, as the merge view describes them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PartLaps {
    pub count: u32,
    /// The rule its laps follow, if they are regular.
    pub rule: Option<LapRule>,
}

/// The trigger of a lap ending where two recordings meet.
pub const JUNCTION: &str = "merge";

/// Lap distances within this much of each other count as the same.
fn distance_tolerance(metres: f64) -> f64 {
    (metres * 0.02).max(15.0)
}

/// Lap times within this much of each other count as the same.
fn time_tolerance(seconds: f64) -> f64 {
    (seconds * 0.005).max(2.0)
}

/// Another recording must run this much longer than the chosen part's,
/// before or after it, for its laps to be used there; otherwise the
/// chosen part's first or last lap is stretched.
fn junction_margin(part_len: usize) -> f64 {
    (part_len as f64 * 0.1).max(120.0)
}

/// Common auto-lap distances, which a measured one snaps to.
fn snap_distance(metres: f64) -> f64 {
    let common = [100.0, 200.0, 250.0, 400.0, 500.0]
        .into_iter()
        .chain((1..=50).map(|k| f64::from(k) * 1000.0))
        .chain((1..=30).map(|k| f64::from(k) * 1609.344));
    common
        .filter(|c| (c - metres).abs() <= distance_tolerance(*c))
        .min_by(|a, b| (a - metres).abs().total_cmp(&(b - metres).abs()))
        .unwrap_or_else(|| (metres / 10.0).round() * 10.0)
}

fn snap_time(seconds: f64) -> f64 {
    let minutes = (seconds / 60.0).round() * 60.0;
    if minutes > 0.0 && (minutes - seconds).abs() <= time_tolerance(minutes) {
        minutes
    } else {
        seconds.round()
    }
}

/// The last finite distance at or before second `t`, else the first after.
fn distance_at(d: &[f32], t: f64) -> Option<f64> {
    let i = (t.max(0.0) as usize).min(d.len().checked_sub(1)?);
    d[..=i]
        .iter()
        .rev()
        .chain(d[i..].iter())
        .find(|v| v.is_finite())
        .map(|v| f64::from(*v))
}

/// The common size of laps when all but the last match it and the last is
/// no bigger, with at least two laps of that size.
fn common_size(sizes: &[f64], tolerance: fn(f64) -> f64) -> Option<f64> {
    let (last, full) = sizes.split_last()?;
    let mut sorted = full.to_vec();
    sorted.sort_by(f64::total_cmp);
    let reference = *sorted.get(sorted.len() / 2)?;
    let tol = tolerance(reference);
    let same = |s: f64| (s - reference).abs() <= tol;
    let count = full.len() + usize::from(same(*last));
    (reference > 0.0 && full.iter().all(|s| same(*s)) && *last <= reference + tol && count >= 2)
        .then_some(reference)
}

/// The rule a recording's laps follow, if they are regular: by distance
/// when its distance stream shows equal laps, else by time.
pub fn detect_rule(laps: &[Lap], streams: &Streams) -> Option<LapRule> {
    let by_distance = streams.get(Channel::Distance).and_then(|d| {
        let sizes = laps
            .iter()
            .map(|l| Some(distance_at(d, l.end_s)? - distance_at(d, l.start_s)?))
            .collect::<Option<Vec<f64>>>()?;
        common_size(&sizes, distance_tolerance).map(|m| LapRule::Distance {
            metres: snap_distance(m),
        })
    });
    by_distance.or_else(|| {
        let sizes: Vec<f64> = laps.iter().map(|l| l.end_s - l.start_s).collect();
        common_size(&sizes, time_tolerance).map(|s| LapRule::Time {
            seconds: snap_time(s),
        })
    })
}

/// Whether two rules split laps the same way.
pub fn same_rule(a: &LapRule, b: &LapRule) -> bool {
    match (a, b) {
        (LapRule::Distance { metres: x }, LapRule::Distance { metres: y }) => {
            (x - y).abs() <= distance_tolerance(*x)
        }
        (LapRule::Time { seconds: x }, LapRule::Time { seconds: y }) => {
            (x - y).abs() <= time_tolerance(*x)
        }
        _ => false,
    }
}

pub fn part_laps(p: &Part) -> PartLaps {
    PartLaps {
        count: p.laps.len() as u32,
        rule: detect_rule(&p.laps, &p.streams),
    }
}

/// The source a merge starts with. Combine: rebuilt by the first part's
/// rule that is regular, else the first part with laps. Join: rebuilt
/// when every part with laps follows the same rule, else each part's own.
pub fn default_source(mode: MergeMode, parts: &[Part]) -> LapSource {
    let rules: Vec<(&Part, Option<LapRule>)> = parts
        .iter()
        .filter(|p| !p.laps.is_empty())
        .map(|p| (p, detect_rule(&p.laps, &p.streams)))
        .collect();
    match mode {
        MergeMode::Combine => rules
            .iter()
            .find_map(|(_, r)| r.map(|rule| LapSource::Regular { rule }))
            .or_else(|| {
                rules.first().map(|(p, _)| LapSource::Part {
                    activity: p.activity.id,
                })
            })
            .unwrap_or(LapSource::Part {
                activity: parts[0].activity.id,
            }),
        MergeMode::Join => match rules.first() {
            Some((_, Some(first)))
                if rules
                    .iter()
                    .all(|(_, r)| r.is_some_and(|r| same_rule(first, &r))) =>
            {
                LapSource::Regular { rule: *first }
            }
            _ => LapSource::Each,
        },
    }
}

/// Laps ending at each of `ends` (seconds, with their triggers), the first
/// starting at zero. Ends out of order or too close are dropped.
fn laps_ending_at(ends: Vec<(f64, Option<String>)>) -> Vec<Lap> {
    let mut laps: Vec<Lap> = Vec::with_capacity(ends.len());
    let mut start = 0.0;
    for (end, trigger) in ends {
        if end - start < 1.0 {
            continue;
        }
        laps.push(Lap {
            idx: laps.len() as u32,
            start_s: start,
            end_s: end,
            trigger,
        });
        start = end;
    }
    laps
}

/// Laps by `rule` over the merged streams; time counts only seconds some
/// part recorded (`covered`), so a pause between parts is not a lap.
/// Empty when distance laps are asked of streams without distance.
fn regular_laps(rule: &LapRule, streams: &Streams, covered: &[bool]) -> Vec<Lap> {
    let len = streams.len();
    let (trigger, crossings): (&str, Vec<usize>) = match rule {
        LapRule::Time { seconds } => {
            let mut counted = 0.0;
            let mut next = *seconds;
            let ends = (0..len)
                .filter(|i| {
                    counted += f64::from(u8::from(covered[*i]));
                    let crossed = counted >= next;
                    if crossed {
                        next += seconds;
                    }
                    crossed
                })
                .map(|i| i + 1)
                .collect();
            ("time", ends)
        }
        LapRule::Distance { metres } => {
            let Some(d) = streams.get(Channel::Distance) else {
                return vec![];
            };
            let Some(first) = d.iter().find(|v| v.is_finite()).map(|v| f64::from(*v)) else {
                return vec![];
            };
            let mut next = first + metres;
            let ends = (0..len)
                .filter(|i| {
                    let v = f64::from(d[*i]);
                    let crossed = v.is_finite() && v >= next;
                    while v.is_finite() && v >= next {
                        next += metres;
                    }
                    crossed
                })
                .collect();
            ("distance", ends)
        }
    };
    let mut ends: Vec<(f64, Option<String>)> = crossings
        .into_iter()
        .filter(|e| *e < len)
        .map(|e| (e as f64, Some(trigger.to_string())))
        .collect();
    ends.push((len as f64, Some("session_end".into())));
    laps_ending_at(ends)
}

/// Seconds of `[from, to)` a part covers.
fn coverage((p, o): (&Part, usize), from: f64, to: f64) -> f64 {
    let (s, e) = (o as f64, (o + p.streams.len()) as f64);
    (e.min(to) - s.max(from)).max(0.0)
}

/// The part other than `chosen` that covers most of `[from, to)`.
fn longest_other<'a>(
    parts: &[(&'a Part, usize)],
    chosen: ActivityId,
    from: f64,
    to: f64,
) -> Option<(&'a Part, usize)> {
    parts
        .iter()
        .copied()
        .filter(|(p, _)| p.activity.id != chosen)
        .filter(|pair| coverage(*pair, from, to) > 0.0)
        .max_by(|a, b| coverage(*a, from, to).total_cmp(&coverage(*b, from, to)))
}

/// A part's lap ends placed in the merge, within `(from, to)`.
fn ends_within((p, o): (&Part, usize), from: f64, to: f64) -> Vec<(f64, Option<String>)> {
    p.laps
        .iter()
        .map(|l| (l.end_s + o as f64, l.trigger.clone()))
        .filter(|(e, _)| *e > from + 0.5 && *e < to - 0.5)
        .collect()
}

/// The chosen part's laps, and where another recording runs on well
/// before or after it, that one's laps there with a junction lap.
fn part_laps_with_junctions(parts: &[(&Part, usize)], chosen: ActivityId, len: usize) -> Vec<Lap> {
    let Some(&(p, o)) = parts.iter().find(|(p, _)| p.activity.id == chosen) else {
        return vec![];
    };
    let (start, end, len) = (o as f64, (o + p.streams.len()) as f64, len as f64);
    let margin = junction_margin(p.streams.len());
    let mut ends: Vec<(f64, Option<String>)> = Vec::new();
    if start > margin {
        if let Some(other) = longest_other(parts, chosen, 0.0, start) {
            ends.extend(ends_within(other, 0.0, start));
        }
        ends.push((start, Some(JUNCTION.into())));
    }
    ends.extend(ends_within((p, o), start, end));
    let last_trigger = p.laps.last().and_then(|l| l.trigger.clone());
    if len - end > margin {
        ends.push((end, Some(JUNCTION.into())));
        let other = longest_other(parts, chosen, end, len);
        if let Some(other) = other {
            ends.extend(ends_within(other, end, len));
        }
        let trigger = other.and_then(|(q, _)| q.laps.last().and_then(|l| l.trigger.clone()));
        ends.push((len, trigger));
    } else {
        ends.push((len, last_trigger));
    }
    laps_ending_at(ends)
}

/// Each part's laps in turn, a part without laps counting as one.
fn each_part_laps(parts: &[(&Part, usize)]) -> Vec<Lap> {
    parts
        .iter()
        .flat_map(|(p, o)| {
            let own: Vec<Lap> = if p.laps.is_empty() {
                vec![Lap {
                    idx: 0,
                    start_s: 0.0,
                    end_s: p.streams.len() as f64,
                    trigger: Some(JUNCTION.into()),
                }]
            } else {
                p.laps.clone()
            };
            own.into_iter().map(move |l| Lap {
                start_s: l.start_s + *o as f64,
                end_s: l.end_s + *o as f64,
                ..l
            })
        })
        .enumerate()
        .map(|(i, l)| Lap { idx: i as u32, ..l })
        .collect()
}

/// The merged activity's laps from `source`, over the merged `streams`.
/// A source that cannot apply falls back to keeping recorded laps.
pub(super) fn merged_laps(
    mode: MergeMode,
    parts: &[(&Part, usize)],
    source: &LapSource,
    streams: &Streams,
) -> Vec<Lap> {
    if parts.iter().all(|(p, _)| p.laps.is_empty()) && !matches!(source, LapSource::Regular { .. })
    {
        return match mode {
            MergeMode::Combine => vec![],
            MergeMode::Join => each_part_laps(parts),
        };
    }
    let recorded = || match mode {
        MergeMode::Combine => {
            let first = parts.iter().find(|(p, _)| !p.laps.is_empty());
            first.map_or_else(Vec::new, |(p, _)| {
                part_laps_with_junctions(parts, p.activity.id, streams.len())
            })
        }
        MergeMode::Join => each_part_laps(parts),
    };
    match (mode, source) {
        (_, LapSource::Regular { rule }) => {
            let mut covered = vec![false; streams.len()];
            for (p, o) in parts {
                covered
                    .iter_mut()
                    .skip(*o)
                    .take(p.streams.len())
                    .for_each(|c| *c = true);
            }
            let laps = regular_laps(rule, streams, &covered);
            if laps.is_empty() { recorded() } else { laps }
        }
        (MergeMode::Combine, LapSource::Part { activity }) => {
            part_laps_with_junctions(parts, *activity, streams.len())
        }
        (MergeMode::Join, LapSource::Each) => each_part_laps(parts),
        _ => recorded(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lap(start_s: f64, end_s: f64, trigger: &str) -> Lap {
        Lap {
            idx: 0,
            start_s,
            end_s,
            trigger: Some(trigger.into()),
        }
    }

    fn spans(laps: &[Lap]) -> Vec<(f64, f64)> {
        laps.iter().map(|l| (l.start_s, l.end_s)).collect()
    }

    /// Distance at a steady `mps` for `len` seconds.
    fn steady(len: usize, mps: f32) -> Streams {
        let mut s = Streams::new(len);
        s.insert(
            Channel::Distance,
            (0..len).map(|i| i as f32 * mps).collect(),
        );
        s
    }

    #[test]
    fn detects_laps_by_distance_and_by_time() {
        // Auto-lap every km at 8 m/s, measured a few metres long; the last
        // lap is short.
        let s = steady(400, 8.0);
        let by_km = [
            lap(0.0, 126.0, "distance"),
            lap(126.0, 251.0, "distance"),
            lap(251.0, 376.0, "distance"),
            lap(376.0, 399.0, "session_end"),
        ];
        assert_eq!(
            detect_rule(&by_km, &s),
            Some(LapRule::Distance { metres: 1000.0 })
        );

        // Every 5 min, at changing speed: equal times, unequal distances.
        let mut s = Streams::new(1000);
        s.insert(
            Channel::Distance,
            (0..1000).map(|i| (i * i) as f32 / 100.0).collect(),
        );
        let by_time = [
            lap(0.0, 300.0, "time"),
            lap(300.0, 601.0, "time"),
            lap(601.0, 900.0, "time"),
            lap(900.0, 1000.0, "session_end"),
        ];
        assert_eq!(
            detect_rule(&by_time, &s),
            Some(LapRule::Time { seconds: 300.0 })
        );
    }

    #[test]
    fn laps_pressed_by_hand_are_not_regular() {
        let s = steady(1000, 5.0);
        let manual = [
            lap(0.0, 600.0, "manual"),
            lap(600.0, 780.0, "manual"),
            lap(780.0, 1000.0, "manual"),
        ];
        assert_eq!(detect_rule(&manual, &s), None);
        // One full lap is not enough to tell.
        assert_eq!(
            detect_rule(&[lap(0.0, 200.0, "distance"), lap(200.0, 300.0, "x")], &s),
            None
        );
        assert_eq!(detect_rule(&[], &s), None);
    }

    #[test]
    fn regular_laps_are_rebuilt_over_the_merged_activity() {
        let s = steady(450, 8.0);
        let laps = regular_laps(&LapRule::Distance { metres: 1000.0 }, &s, &[true; 450]);
        assert_eq!(
            spans(&laps),
            vec![(0.0, 125.0), (125.0, 250.0), (250.0, 375.0), (375.0, 450.0)]
        );
        assert_eq!(laps[3].trigger.as_deref(), Some("session_end"));

        // Time laps skip the pause between two parts.
        let mut covered = vec![true; 450];
        covered[100..200].iter_mut().for_each(|c| *c = false);
        let laps = regular_laps(&LapRule::Time { seconds: 150.0 }, &s, &covered);
        assert_eq!(
            spans(&laps),
            vec![(0.0, 250.0), (250.0, 400.0), (400.0, 450.0)]
        );
        assert!(
            regular_laps(
                &LapRule::Distance { metres: 1000.0 },
                &Streams::new(10),
                &[true; 10]
            )
            .is_empty()
        );
    }

    fn part(id: ActivityId, len: usize, laps: Vec<Lap>) -> Part {
        use chrono::TimeZone;
        let start = chrono::Utc.with_ymd_and_hms(2025, 6, 1, 8, 0, 0).unwrap();
        Part {
            activity: harrier_core::Activity {
                id,
                equipment_ids: Vec::new(),
                hidden: false,
                fields: harrier_core::NewActivity {
                    athlete_id: 1,
                    start_utc: start,
                    tz_offset_s: 0,
                    sport: harrier_core::Sport::Bike,
                    sub_sport: None,
                    custom_sport: None,
                    name: String::new(),
                    duration_s: len as f64,
                    moving_s: len as f64,
                    distance_m: None,
                    ascent_m: None,
                    device: None,
                    format: harrier_core::SourceFormat::Fit,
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
            },
            streams: steady(len, 8.0),
            laps,
            sets: vec![],
            test_intervals: vec![],
        }
    }

    #[test]
    fn a_short_chosen_part_hands_over_to_the_longer_recording_at_a_junction() {
        // Intervals pressed by hand on a watch worn for 20 of 60 minutes,
        // starting 10 minutes in; the bike computer laps every 10 minutes.
        let watch = part(
            1,
            1200,
            vec![
                lap(0.0, 300.0, "manual"),
                lap(300.0, 900.0, "manual"),
                lap(900.0, 1200.0, "manual"),
            ],
        );
        let every_10 = (0..6)
            .map(|k| lap(k as f64 * 600.0, (k + 1) as f64 * 600.0, "time"))
            .collect();
        let computer = part(2, 3600, every_10);
        let parts = [(&watch, 600), (&computer, 0)];
        let laps = part_laps_with_junctions(&parts, 1, 3600);
        assert_eq!(
            spans(&laps),
            vec![
                (0.0, 600.0),
                (600.0, 900.0),
                (900.0, 1500.0),
                (1500.0, 1800.0),
                (1800.0, 2400.0),
                (2400.0, 3000.0),
                (3000.0, 3600.0)
            ]
        );
        let triggers: Vec<&str> = laps
            .iter()
            .map(|l| l.trigger.as_deref().unwrap_or(""))
            .collect();
        assert_eq!(
            triggers,
            ["merge", "manual", "manual", "merge", "time", "time", "time"]
        );

        // Run on only briefly: the chosen part's laps stretch to the ends.
        let parts = [(&watch, 60), (&computer, 0)];
        let laps = part_laps_with_junctions(&parts, 1, 1300);
        assert_eq!(
            spans(&laps),
            vec![(0.0, 360.0), (360.0, 960.0), (960.0, 1300.0)]
        );
    }

    #[test]
    fn defaults_prefer_regular_laps() {
        let manual = part(
            1,
            1200,
            vec![lap(0.0, 300.0, "manual"), lap(300.0, 1200.0, "manual")],
        );
        let regular = part(
            2,
            1200,
            (0..4)
                .map(|k| lap(k as f64 * 300.0, (k + 1) as f64 * 300.0, "time"))
                .collect(),
        );
        let bare = part(3, 600, vec![]);
        // At a steady speed, equal by distance as much as by time.
        let rule = detect_rule(&regular.laps, &regular.streams).unwrap();
        assert_eq!(rule, LapRule::Distance { metres: 2400.0 });
        assert_eq!(
            default_source(MergeMode::Combine, &[manual.clone(), regular.clone()]),
            LapSource::Regular { rule }
        );
        assert_eq!(
            default_source(MergeMode::Combine, &[manual.clone(), bare.clone()]),
            LapSource::Part { activity: 1 }
        );
        assert_eq!(
            default_source(
                MergeMode::Join,
                &[regular.clone(), bare.clone(), regular.clone()]
            ),
            LapSource::Regular { rule }
        );
        assert_eq!(
            default_source(MergeMode::Join, &[regular, manual]),
            LapSource::Each
        );
    }

    #[test]
    fn join_rebuilds_regular_laps_without_a_short_lap_at_the_seam() {
        // Two halves lapped every 1000 m at 8 m/s, distance carried on.
        let first = part(
            1,
            300,
            vec![
                lap(0.0, 125.0, "distance"),
                lap(125.0, 250.0, "distance"),
                lap(250.0, 300.0, "session_end"),
            ],
        );
        let mut merged = Streams::new(600);
        merged.insert(
            Channel::Distance,
            (0..600).map(|i| i as f32 * 8.0).collect(),
        );
        let second = part(2, 300, first.laps.clone());
        let parts = [(&first, 0), (&second, 300)];
        let rule = LapRule::Distance { metres: 1000.0 };
        let laps = merged_laps(
            MergeMode::Join,
            &parts,
            &LapSource::Regular { rule },
            &merged,
        );
        assert_eq!(laps.len(), 5);
        assert_eq!((laps[2].start_s, laps[2].end_s), (250.0, 375.0));
        let kept = merged_laps(MergeMode::Join, &parts, &LapSource::Each, &merged);
        assert_eq!(
            spans(&kept)[2],
            (250.0, 300.0),
            "each part's own: a short lap at the seam"
        );
    }
}
