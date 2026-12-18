use serde::{Deserialize, Serialize};
use specta::Type;

/// The sport of an activity. Sub-sports (indoor trainer, trail, ...) are kept
/// as free text next to it.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, Type,
)]
#[serde(rename_all = "lowercase")]
pub enum Sport {
    Bike,
    Run,
    Swim,
    Walk,
    Hike,
    Row,
    Ski,
    Strength,
    Other,
}

crate::string_enum!(Sport, "sport", {
    Bike => "bike",
    Run => "run",
    Swim => "swim",
    Walk => "walk",
    Hike => "hike",
    Row => "row",
    Ski => "ski",
    Strength => "strength",
    Other => "other",
});

impl Sport {
    /// Maps the sport names used by FIT, GPX, TCX and other apps onto a sport.
    pub fn from_label(label: &str) -> Sport {
        let l = label
            .trim()
            .to_ascii_lowercase()
            .replace(['_', '-', ' '], "");
        match l.as_str() {
            "cycling" | "biking" | "bike" | "ride" | "virtualride" | "ebikeride"
            | "mountainbiking" | "gravelcycling" | "roadbiking" | "indoorcycling" => Sport::Bike,
            "running" | "run" | "trailrunning" | "treadmillrunning" | "virtualrun" => Sport::Run,
            "swimming" | "swim" | "lapswimming" | "openwaterswimming" => Sport::Swim,
            "walking" | "walk" => Sport::Walk,
            "hiking" | "hike" => Sport::Hike,
            "rowing" | "row" | "indoorrowing" | "erg" => Sport::Row,
            "crosscountryskiing" | "xcskiing" | "skiing" | "ski" | "nordicski" | "alpineskiing" => {
                Sport::Ski
            }
            "training" | "strength" | "strengthtraining" | "weighttraining" | "weights" | "gym" => {
                Sport::Strength
            }
            _ => Sport::Other,
        }
    }

    /// Upper bound on plausible speed in m/s, used to drop GPS jumps.
    pub fn max_speed_mps(self) -> f64 {
        match self {
            Sport::Bike => 30.0,
            Sport::Run => 12.0,
            Sport::Swim => 4.0,
            Sport::Walk | Sport::Hike => 5.0,
            Sport::Row => 8.0,
            Sport::Ski => 40.0,
            Sport::Strength | Sport::Other => 50.0,
        }
    }

    /// Speed below which a sample counts as stopped, in m/s.
    pub fn moving_threshold_mps(self) -> f64 {
        match self {
            Sport::Bike => 1.0,
            Sport::Swim => 0.1,
            _ => 0.5,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_strings() {
        for s in Sport::ALL {
            assert_eq!(s.as_str().parse::<Sport>().unwrap(), *s);
        }
        assert!("cycling".parse::<Sport>().is_err());
    }

    #[test]
    fn maps_app_labels() {
        assert_eq!(Sport::from_label("cycling"), Sport::Bike);
        assert_eq!(Sport::from_label("Trail_Running"), Sport::Run);
        assert_eq!(Sport::from_label("training"), Sport::Strength);
        assert_eq!(Sport::from_label("kitesurfing"), Sport::Other);
    }

    #[test]
    fn serialises_lowercase() {
        assert_eq!(serde_json::to_string(&Sport::Bike).unwrap(), "\"bike\"");
    }
}
