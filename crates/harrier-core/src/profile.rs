//! Athlete profile: dated body metrics, thresholds and zone sets, and the
//! rules for which values apply to an activity.
//!
//! Every metric uses the values in effect on the activity's local date, so a
//! new FTP in March does not rewrite January.

use chrono::{NaiveDate, NaiveTime};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{AthleteId, Channel, Sport};

/// Athlete settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Athlete {
    pub id: AthleteId,
    pub name: String,
    pub sex: Option<String>,
    pub birth_year: Option<i32>,
    pub height_cm: Option<f64>,
    /// Used when no weight entry exists on or before a date.
    pub default_weight_kg: Option<f64>,
    /// Which zones each sport uses first; see [`Profile::zone_order`].
    pub zone_priorities: Vec<ZonePriority>,
}

/// Kinds of threshold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ThresholdKind {
    /// Functional threshold power, W.
    Ftp,
    /// Critical power, W (bike or run by sport).
    Cp,
    /// W′, J.
    WPrime,
    /// Lactate threshold heart rate, bpm.
    Lthr,
    MaxHr,
    RestHr,
    /// Threshold pace as speed, m/s.
    ThresholdPace,
    /// Aerobic threshold heart rate (top of Uphill Athlete's Zone 2), bpm.
    AetHr,
    /// Power at the aerobic threshold heart rate, W.
    AetPower,
    /// Pace at the aerobic threshold heart rate as speed, m/s.
    AetPace,
}

crate::string_enum!(ThresholdKind, "threshold kind", {
    Ftp => "ftp",
    Cp => "cp",
    WPrime => "w_prime",
    Lthr => "lthr",
    MaxHr => "max_hr",
    RestHr => "rest_hr",
    ThresholdPace => "threshold_pace",
    AetHr => "aet_hr",
    AetPower => "aet_power",
    AetPace => "aet_pace",
});

/// A dated threshold. `sport: None` applies to every sport.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Threshold {
    pub id: Option<i64>,
    pub sport: Option<Sport>,
    pub sub_sport: Option<String>,
    pub kind: ThresholdKind,
    pub value: f64,
    pub valid_from: NaiveDate,
    /// "manual", "cp_fit:<id>", "import", ...
    pub source: String,
}

/// What a zone set divides.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ZoneKind {
    Hr,
    Power,
    Pace,
}

crate::string_enum!(ZoneKind, "zone kind", {
    Hr => "hr",
    Power => "power",
    Pace => "pace",
});

impl ZoneKind {
    /// The channel a zone set of this kind divides: speed for pace, whose
    /// zones are percentages of threshold pace as a speed.
    pub fn channel(self) -> Channel {
        match self {
            ZoneKind::Hr => Channel::Hr,
            ZoneKind::Power => Channel::Power,
            ZoneKind::Pace => Channel::Speed,
        }
    }
}

/// The zone kinds an activity's time in zones and training load use, most
/// preferred first: the first kind the activity has data and zones for.
/// Kinds left out are not used. `sport: None` applies to every sport.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ZonePriority {
    pub sport: Option<Sport>,
    pub sub_sport: Option<String>,
    pub kinds: Vec<ZoneKind>,
}

/// The order where no [`ZonePriority`] applies.
pub const DEFAULT_ZONE_ORDER: [ZoneKind; 3] = [ZoneKind::Power, ZoneKind::Pace, ZoneKind::Hr];

/// A dated set of zones. Zone `i` starts at `bounds[i]` percent of the
/// anchor threshold and runs to the next bound; the last zone is open.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ZoneSet {
    pub id: Option<i64>,
    pub sport: Option<Sport>,
    pub sub_sport: Option<String>,
    pub kind: ZoneKind,
    pub anchor: ThresholdKind,
    pub bounds: Vec<f64>,
    pub names: Vec<String>,
    pub valid_from: NaiveDate,
    pub source: String,
}

impl ZoneSet {
    /// Absolute lower bounds given the anchor's value.
    pub fn absolute_bounds(&self, anchor_value: f64) -> Vec<f64> {
        self.bounds
            .iter()
            .map(|b| b / 100.0 * anchor_value)
            .collect()
    }

    /// Index of the zone holding `value`, or `None` below the first bound.
    pub fn zone_of(&self, value: f64, anchor_value: f64) -> Option<usize> {
        self.absolute_bounds(anchor_value)
            .iter()
            .rposition(|b| value >= *b)
    }
}

/// A dated body measurement such as weight. One value per kind per day.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct BodyMetric {
    pub id: Option<i64>,
    pub date: NaiveDate,
    pub time: Option<NaiveTime>,
    /// "weight", "body_fat", "resting_hr", "hrv", "sleep_h" or user-defined.
    pub kind: String,
    /// In the kind's canonical unit (kg for weight).
    pub value: f64,
    pub unit: String,
    /// "manual" or the CSV file it came from.
    pub source: String,
}

/// Built-in body metric kinds and their units.
pub const BODY_METRIC_KINDS: &[(&str, &str)] = &[
    ("weight", "kg"),
    ("body_fat", "%"),
    ("resting_hr", "bpm"),
    ("hrv", "ms"),
    ("sleep_h", "h"),
];

/// Where a weight came from, so W/kg can be traced to its source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct WeightUsed {
    pub kg: f64,
    /// The entry's date (the activity's, for its own weight), or `None`
    /// for the profile default.
    pub date: Option<NaiveDate>,
}

/// Everything dated about an athlete, loaded once and queried per activity.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Profile {
    /// "male", "female" or unset; selects TRIMP constants.
    pub sex: Option<String>,
    pub default_weight_kg: Option<f64>,
    pub thresholds: Vec<Threshold>,
    pub zone_sets: Vec<ZoneSet>,
    /// Weight entries only.
    pub weights: Vec<BodyMetric>,
    pub zone_priorities: Vec<ZonePriority>,
}

/// How well a dated record's sport fits an activity: 2 for sport and
/// sub-sport, 1 for the sport alone, 0 for an all-sport record, `None` if it
/// does not apply.
fn specificity(
    rec_sport: Option<Sport>,
    rec_sub: Option<&str>,
    sport: Sport,
    sub: Option<&str>,
) -> Option<u8> {
    match (rec_sport, rec_sub) {
        (None, _) => Some(0),
        (Some(s), _) if s != sport => None,
        (Some(_), None) => Some(1),
        (Some(_), Some(rs)) if Some(rs) == sub => Some(2),
        _ => None,
    }
}

/// Picks the most specific record valid on `date`, latest first among
/// equally specific ones.
fn pick<'a, T>(
    items: impl Iterator<Item = &'a T>,
    key: impl Fn(&T) -> (Option<Sport>, Option<&str>, NaiveDate),
    sport: Sport,
    sub: Option<&str>,
    date: NaiveDate,
) -> Option<&'a T>
where
    T: 'a,
{
    items
        .filter_map(|t| {
            let (s, ss, from) = key(t);
            (from <= date).then_some(())?;
            Some((specificity(s, ss, sport, sub)?, from, t))
        })
        .max_by_key(|(spec, from, _)| (*spec, *from))
        .map(|(_, _, t)| t)
}

impl Profile {
    /// The threshold of `kind` in effect for an activity.
    pub fn threshold(
        &self,
        kind: ThresholdKind,
        sport: Sport,
        sub: Option<&str>,
        date: NaiveDate,
    ) -> Option<&Threshold> {
        pick(
            self.thresholds.iter().filter(|t| t.kind == kind),
            |t| (t.sport, t.sub_sport.as_deref(), t.valid_from),
            sport,
            sub,
            date,
        )
    }

    pub fn threshold_value(
        &self,
        kind: ThresholdKind,
        sport: Sport,
        sub: Option<&str>,
        date: NaiveDate,
    ) -> Option<f64> {
        self.threshold(kind, sport, sub, date).map(|t| t.value)
    }

    /// The zone set of `kind` in effect for an activity.
    pub fn zones(
        &self,
        kind: ZoneKind,
        sport: Sport,
        sub: Option<&str>,
        date: NaiveDate,
    ) -> Option<&ZoneSet> {
        pick(
            self.zone_sets.iter().filter(|z| z.kind == kind),
            |z| (z.sport, z.sub_sport.as_deref(), z.valid_from),
            sport,
            sub,
            date,
        )
    }

    /// The zone kinds to try for a sport, most preferred first: the most
    /// specific [`ZonePriority`], else [`DEFAULT_ZONE_ORDER`].
    pub fn zone_order(&self, sport: Sport, sub: Option<&str>) -> &[ZoneKind] {
        self.zone_priorities
            .iter()
            .filter_map(|p| Some((specificity(p.sport, p.sub_sport.as_deref(), sport, sub)?, p)))
            .max_by_key(|(spec, _)| *spec)
            .map_or(&DEFAULT_ZONE_ORDER, |(_, p)| p.kinds.as_slice())
    }

    /// The latest weight on or before `date`, else the profile default.
    pub fn weight(&self, date: NaiveDate) -> Option<WeightUsed> {
        self.weights
            .iter()
            .filter(|w| w.date <= date)
            .max_by_key(|w| (w.date, w.time))
            .map(|w| WeightUsed {
                kg: w.value,
                date: Some(w.date),
            })
            .or(self
                .default_weight_kg
                .map(|kg| WeightUsed { kg, date: None }))
    }

    /// The weight for an activity on `date`: its own weight if it has one,
    /// else [`Profile::weight`].
    pub fn activity_weight(&self, own_kg: Option<f64>, date: NaiveDate) -> Option<WeightUsed> {
        own_kg
            .map(|kg| WeightUsed {
                kg,
                date: Some(date),
            })
            .or_else(|| self.weight(date))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2025, m, day).unwrap()
    }

    fn ftp(sport: Option<Sport>, sub: Option<&str>, value: f64, from: NaiveDate) -> Threshold {
        Threshold {
            id: None,
            sport,
            sub_sport: sub.map(str::to_string),
            kind: ThresholdKind::Ftp,
            value,
            valid_from: from,
            source: "manual".into(),
        }
    }

    #[test]
    fn threshold_changes_on_its_valid_from_date() {
        let p = Profile {
            thresholds: vec![
                ftp(Some(Sport::Bike), None, 250.0, d(1, 1)),
                ftp(Some(Sport::Bike), None, 270.0, d(3, 1)),
            ],
            ..Default::default()
        };
        let v = |date| p.threshold_value(ThresholdKind::Ftp, Sport::Bike, None, date);
        assert_eq!(v(d(2, 28)), Some(250.0));
        assert_eq!(v(d(3, 1)), Some(270.0));
        assert_eq!(v(NaiveDate::from_ymd_opt(2024, 12, 31).unwrap()), None);
        assert_eq!(
            p.threshold_value(ThresholdKind::Ftp, Sport::Run, None, d(3, 1)),
            None
        );
    }

    #[test]
    fn sub_sport_beats_sport_beats_all_sports() {
        let p = Profile {
            thresholds: vec![
                ftp(None, None, 200.0, d(5, 1)),
                ftp(Some(Sport::Bike), None, 250.0, d(1, 1)),
                ftp(Some(Sport::Bike), Some("indoor_cycling"), 240.0, d(1, 1)),
            ],
            ..Default::default()
        };
        let v = |sub| p.threshold_value(ThresholdKind::Ftp, Sport::Bike, sub, d(6, 1));
        assert_eq!(v(Some("indoor_cycling")), Some(240.0));
        assert_eq!(v(None), Some(250.0));
        assert_eq!(
            p.threshold_value(ThresholdKind::Ftp, Sport::Run, None, d(6, 1)),
            Some(200.0)
        );
    }

    #[test]
    fn weight_uses_latest_entry_then_default() {
        let w = |date, kg| BodyMetric {
            id: None,
            date,
            time: None,
            kind: "weight".into(),
            value: kg,
            unit: "kg".into(),
            source: "manual".into(),
        };
        let p = Profile {
            default_weight_kg: Some(80.0),
            weights: vec![w(d(2, 1), 78.0), w(d(3, 1), 77.0)],
            ..Default::default()
        };
        assert_eq!(
            p.weight(d(1, 15)),
            Some(WeightUsed {
                kg: 80.0,
                date: None
            })
        );
        assert_eq!(
            p.weight(d(2, 20)),
            Some(WeightUsed {
                kg: 78.0,
                date: Some(d(2, 1))
            })
        );
        assert_eq!(p.weight(d(3, 1)).unwrap().kg, 77.0);
        assert_eq!(p.activity_weight(None, d(3, 1)).unwrap().kg, 77.0);
        assert_eq!(
            p.activity_weight(Some(75.5), d(3, 1)),
            Some(WeightUsed {
                kg: 75.5,
                date: Some(d(3, 1))
            })
        );
    }

    #[test]
    fn zone_order_uses_the_most_specific_priority() {
        let priority = |sport, sub: Option<&str>, kinds: &[ZoneKind]| ZonePriority {
            sport,
            sub_sport: sub.map(str::to_string),
            kinds: kinds.to_vec(),
        };
        let mut p = Profile::default();
        assert_eq!(p.zone_order(Sport::Run, None), DEFAULT_ZONE_ORDER);
        p.zone_priorities = vec![
            priority(None, None, &[ZoneKind::Hr, ZoneKind::Power]),
            priority(Some(Sport::Run), None, &[ZoneKind::Pace, ZoneKind::Hr]),
            priority(Some(Sport::Run), Some("trail"), &[ZoneKind::Hr]),
        ];
        assert_eq!(
            p.zone_order(Sport::Run, None),
            [ZoneKind::Pace, ZoneKind::Hr]
        );
        assert_eq!(p.zone_order(Sport::Run, Some("trail")), [ZoneKind::Hr]);
        assert_eq!(
            p.zone_order(Sport::Bike, None),
            [ZoneKind::Hr, ZoneKind::Power]
        );
    }

    #[test]
    fn zone_lookup() {
        let z = ZoneSet {
            id: None,
            sport: Some(Sport::Bike),
            sub_sport: None,
            kind: ZoneKind::Power,
            anchor: ThresholdKind::Cp,
            bounds: vec![0.0, 55.0, 75.0, 90.0, 105.0],
            names: vec![
                "Z1".into(),
                "Z2".into(),
                "Z3".into(),
                "Z4".into(),
                "Z5".into(),
            ],
            valid_from: d(1, 1),
            source: "manual".into(),
        };
        assert_eq!(z.zone_of(100.0, 300.0), Some(0));
        assert_eq!(z.zone_of(165.0, 300.0), Some(1));
        assert_eq!(z.zone_of(400.0, 300.0), Some(4));
    }
}
