//! Pool lengths that look miscounted. A watch that misses a turn records
//! two lengths as one, taking about twice as long with about twice the
//! strokes; one that counts a turn that was not there splits a length in
//! two short ones. Each swum length is compared with the swum lengths
//! around it, of the same stroke where there are enough.

use harrier_core::{PoolSwim, SwimLength};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::smoothing::median;

/// How a length looks miscounted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum LengthFlagKind {
    /// About twice as long as its neighbours: two lengths, to split.
    MissedTurn,
    /// About half as long: part of a length, to merge with a neighbour.
    ExtraTurn,
}

/// A length that looks miscounted, by its place in the swim.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct LengthFlag {
    pub index: u32,
    pub kind: LengthFlagKind,
    /// Its time over its neighbours' median.
    pub ratio: f64,
}

/// Swum lengths either side compared with each one.
const NEIGHBOURS: usize = 6;
/// Fewest neighbours to compare with.
const MIN_NEIGHBOURS: usize = 3;
/// A length taking this many times its neighbours' median time (and, when
/// strokes were counted, [`MISSED_STROKES`] times their strokes) hides a
/// missed turn. A slow length with its usual strokes is a pause, not two
/// lengths.
const MISSED_TIME: f64 = 1.7;
const MISSED_STROKES: f64 = 1.5;
/// A length taking this share of its neighbours' median time (and
/// [`EXTRA_STROKES`] of their strokes, when counted) is part of one split
/// by a turn that was not there.
const EXTRA_TIME: f64 = 0.6;
const EXTRA_STROKES: f64 = 0.65;

/// The lengths of `swim` that look miscounted, in order.
pub fn flag_lengths(swim: &PoolSwim) -> Vec<LengthFlag> {
    let active: Vec<(usize, &SwimLength)> = swim
        .lengths
        .iter()
        .enumerate()
        .filter(|(_, l)| l.active && l.duration_s > 0.0)
        .collect();
    active
        .iter()
        .enumerate()
        .filter_map(|(p, &(index, l))| {
            let around: Vec<&SwimLength> = active
                [p.saturating_sub(NEIGHBOURS)..(p + NEIGHBOURS + 1).min(active.len())]
                .iter()
                .filter(|(j, _)| *j != index)
                .map(|(_, x)| *x)
                .collect();
            let same: Vec<&SwimLength> = around
                .iter()
                .copied()
                .filter(|x| x.stroke.is_some() && x.stroke == l.stroke)
                .collect();
            let peers = if same.len() >= MIN_NEIGHBOURS {
                same
            } else {
                around
            };
            if peers.len() < MIN_NEIGHBOURS {
                return None;
            }
            let durations: Vec<f32> = peers.iter().map(|x| x.duration_s as f32).collect();
            let ratio = l.duration_s / median(&durations) as f64;
            let counted: Vec<f32> = peers
                .iter()
                .filter_map(|x| x.strokes)
                .map(|s| s as f32)
                .collect();
            let strokes = l
                .strokes
                .zip((!counted.is_empty()).then(|| median(&counted) as f64))
                .filter(|(_, m)| *m > 0.0)
                .map(|(s, m)| s / m);
            let kind = if ratio >= MISSED_TIME && strokes.is_none_or(|r| r >= MISSED_STROKES) {
                LengthFlagKind::MissedTurn
            } else if ratio <= EXTRA_TIME && strokes.is_none_or(|r| r <= EXTRA_STROKES) {
                LengthFlagKind::ExtraTurn
            } else {
                return None;
            };
            Some(LengthFlag {
                index: index as u32,
                kind,
                ratio,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn swim(lengths: &[(f64, f64, bool)]) -> PoolSwim {
        let mut start = 0.0;
        PoolSwim {
            pool_m: Some(25.0),
            lengths: lengths
                .iter()
                .map(|&(duration_s, strokes, active)| {
                    let l = SwimLength {
                        start_s: start,
                        duration_s,
                        active,
                        stroke: active.then(|| "freestyle".into()),
                        strokes: active.then_some(strokes),
                        stroke_rate: None,
                        speed: None,
                    };
                    start += duration_s;
                    l
                })
                .collect(),
        }
    }

    #[test]
    fn steady_lengths_and_rests_are_not_flagged() {
        let s = swim(&[
            (27.0, 11.0, true),
            (29.0, 12.0, true),
            (26.0, 11.0, true),
            (60.0, 0.0, false),
            (28.0, 12.0, true),
            (30.0, 12.0, true),
        ]);
        assert!(flag_lengths(&s).is_empty());
    }

    #[test]
    fn a_missed_turn_and_an_extra_one() {
        let s = swim(&[
            (27.0, 11.0, true),
            (55.0, 23.0, true),
            (28.0, 12.0, true),
            (12.0, 5.0, true),
            (15.0, 6.0, true),
            (27.0, 11.0, true),
            (29.0, 12.0, true),
        ]);
        let flags: Vec<_> = flag_lengths(&s).iter().map(|f| (f.index, f.kind)).collect();
        assert_eq!(
            flags,
            vec![
                (1, LengthFlagKind::MissedTurn),
                (3, LengthFlagKind::ExtraTurn),
                (4, LengthFlagKind::ExtraTurn)
            ]
        );
    }

    #[test]
    fn a_slow_length_with_its_usual_strokes_is_a_pause_not_a_missed_turn() {
        let s = swim(&[
            (27.0, 11.0, true),
            (28.0, 12.0, true),
            (55.0, 12.0, true),
            (27.0, 11.0, true),
            (29.0, 12.0, true),
        ]);
        assert!(flag_lengths(&s).is_empty());
    }
}
