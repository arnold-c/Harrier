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
    #[test]
    fn slugs() {
        assert_eq!(super::slug("Bench Press (Barbell)"), "bench-press-barbell");
        assert_eq!(super::slug("  Squat "), "squat");
    }
}
