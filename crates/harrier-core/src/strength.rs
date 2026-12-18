//! Strength training: canonical exercises and stored sets.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{ActivityId, RawSet};

/// A canonical exercise. Imported names are matched against `key`, `name`
/// and `aliases`, ignoring case.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Exercise {
    pub id: Option<i64>,
    /// Stable slug, e.g. "back-squat".
    pub key: String,
    pub name: String,
    pub aliases: Vec<String>,
    pub primary_muscles: Vec<String>,
    pub equipment: Option<String>,
}

/// A stored set with its exercise resolved.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct StrengthSet {
    pub activity_id: ActivityId,
    pub exercise_key: String,
    pub exercise_name: String,
    pub set_idx: u32,
    pub reps: Option<u32>,
    pub load_kg: Option<f64>,
    pub rpe: Option<f64>,
    pub rir: Option<f64>,
    pub warmup: bool,
    pub duration_s: Option<f64>,
}

impl StrengthSet {
    /// The set as metrics see it, keyed by exercise key.
    pub fn to_raw(&self) -> RawSet {
        RawSet {
            exercise: self.exercise_key.clone(),
            set_idx: self.set_idx,
            reps: self.reps,
            load_kg: self.load_kg,
            rpe: self.rpe,
            rir: self.rir,
            warmup: self.warmup,
            duration_s: self.duration_s,
        }
    }
}

/// RPE for reps in reserve: RPE 10 is no reps left (the RIR-based RPE
/// scale), clamped to 1–10.
pub fn rpe_from_rir(rir: f64) -> f64 {
    (10.0 - rir).clamp(1.0, 10.0)
}

/// A set's effort as RPE: its RPE, else its RIR as RPE.
pub fn set_rpe(rpe: Option<f64>, rir: Option<f64>) -> Option<f64> {
    rpe.or_else(|| rir.map(rpe_from_rir))
}

/// Reps in reserve from which a logged RIR says only "at least this many":
/// openGym's scale stops at 4, meaning 4 or more, and estimates further
/// from failure are rough anyway.
pub const RIR_CEILING: f64 = 4.0;

/// A set's reps in reserve: its RIR, else its RPE as RIR.
pub fn set_rir(rpe: Option<f64>, rir: Option<f64>) -> Option<f64> {
    rir.or_else(|| rpe.map(|r| 10.0 - r)).map(|r| r.max(0.0))
}

/// The reps a set could have gone to: its reps plus its reps in reserve.
/// A set with no effort logged counts as taken to failure. At
/// [`RIR_CEILING`] or more it is a floor.
pub fn reps_to_failure(reps: u32, rpe: Option<f64>, rir: Option<f64>) -> f64 {
    reps as f64 + set_rir(rpe, rir).unwrap_or(0.0)
}

fn rated_work(sets: &[RawSet]) -> impl Iterator<Item = f64> + '_ {
    sets.iter()
        .filter(|s| !s.warmup)
        .filter_map(|s| set_rpe(s.rpe, s.rir))
}

/// A session's RPE from its rated working sets (RPE, or RIR as RPE): their
/// mean, for session-RPE load when the session itself was not rated.
pub fn session_rpe_from_sets(sets: &[RawSet]) -> Option<f64> {
    let (sum, n) = rated_work(sets).fold((0.0, 0usize), |(s, n), r| (s + r, n + 1));
    (n > 0).then(|| sum / n as f64)
}

/// The hardest working set's RPE (RPE, or RIR as RPE): how near failure
/// the session went.
pub fn peak_rpe_from_sets(sets: &[RawSet]) -> Option<f64> {
    rated_work(sets).reduce(f64::max)
}

/// Lower-case, hyphen-separated slug of a name.
pub fn slug(name: &str) -> String {
    name.trim()
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(rpe: Option<f64>, rir: Option<f64>, warmup: bool) -> RawSet {
        RawSet {
            rpe,
            rir,
            warmup,
            ..RawSet::default()
        }
    }

    #[test]
    fn reps_in_reserve_add_to_the_reps() {
        assert_eq!(reps_to_failure(8, None, Some(4.0)), 12.0);
        assert_eq!(
            reps_to_failure(8, Some(8.0), None),
            10.0,
            "RPE 8 is 2 in reserve"
        );
        assert_eq!(
            reps_to_failure(8, Some(8.0), Some(1.0)),
            9.0,
            "RIR as logged wins"
        );
        assert_eq!(reps_to_failure(8, None, None), 8.0, "no effort: to failure");
        assert_eq!(set_rir(Some(10.5), None), Some(0.0));
    }

    #[test]
    fn rir_counts_as_rpe() {
        assert_eq!(rpe_from_rir(0.0), 10.0);
        assert_eq!(rpe_from_rir(2.0), 8.0);
        assert_eq!(rpe_from_rir(12.0), 1.0);
        assert_eq!(
            set_rpe(Some(7.5), Some(0.0)),
            Some(7.5),
            "a logged RPE wins"
        );
        let sets = [
            set(None, None, true),
            set(Some(9.0), None, true),
            set(None, Some(3.0), false),
            set(Some(9.0), None, false),
            set(None, None, false),
        ];
        assert_eq!(
            session_rpe_from_sets(&sets),
            Some(8.0),
            "warm-ups and unrated sets aside"
        );
        assert_eq!(peak_rpe_from_sets(&sets), Some(9.0));
        assert_eq!(session_rpe_from_sets(&sets[..1]), None);
    }

    #[test]
    fn slugs() {
        assert_eq!(super::slug("Bench Press (Barbell)"), "bench-press-barbell");
        assert_eq!(super::slug("  Squat "), "squat");
    }
}
