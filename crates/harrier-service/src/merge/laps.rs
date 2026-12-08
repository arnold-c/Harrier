//! The laps of a merged activity.

use harrier_core::Lap;

use super::{MergeMode, Part};

/// Combine: the laps of the first part that has some. Join: every part's
/// laps, a part without laps counting as one.
pub(super) fn merged_laps(mode: MergeMode, parts: &[(&Part, usize)]) -> Vec<Lap> {
    let shifted = |p: &Part, offset: usize| -> Vec<Lap> {
        if p.laps.is_empty() {
            let whole = Lap {
                idx: 0,
                start_s: 0.0,
                end_s: p.streams.len() as f64,
                trigger: Some("merge".into()),
            };
            return vec![shift(whole, offset)];
        }
        p.laps.iter().cloned().map(|l| shift(l, offset)).collect()
    };
    let laps: Vec<Lap> = match mode {
        MergeMode::Combine => parts
            .iter()
            .find(|(p, _)| !p.laps.is_empty())
            .map(|(p, o)| shifted(p, *o))
            .unwrap_or_default(),
        MergeMode::Join => parts.iter().flat_map(|(p, o)| shifted(p, *o)).collect(),
    };
    laps.into_iter()
        .enumerate()
        .map(|(i, l)| Lap { idx: i as u32, ..l })
        .collect()
}

fn shift(l: Lap, offset: usize) -> Lap {
    Lap {
        start_s: l.start_s + offset as f64,
        end_s: l.end_s + offset as f64,
        ..l
    }
}
