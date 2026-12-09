//! Zone templates, stored as data so users can add their own, and
//! proposals of dated zone sets from them.

use chrono::NaiveDate;
use harrier_core::{Sport, ThresholdKind, ZoneBound, ZoneKind, ZoneSet};
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ZoneTemplate {
    pub id: String,
    pub name: String,
    pub sport: Option<Sport>,
    pub kind: ZoneKind,
    /// Lower bound of each zone.
    pub bounds: Vec<ZoneBound>,
    pub names: Vec<String>,
}

/// A template whose zones start at percentages of one threshold; a 0 is
/// the open bottom of the first zone.
fn template(
    id: &str,
    name: &str,
    sport: Option<Sport>,
    kind: ZoneKind,
    anchor: ThresholdKind,
    percents: &[f64],
    names: &[&str],
) -> ZoneTemplate {
    ZoneTemplate {
        id: id.into(),
        name: name.into(),
        sport,
        kind,
        bounds: percents
            .iter()
            .map(|p| match p {
                0.0 => ZoneBound::FLOOR,
                p => ZoneBound::percent(*p, anchor),
            })
            .collect(),
        names: names.iter().map(|n| n.to_string()).collect(),
    }
}

/// Built-in templates: the plan's 5-zone CP sets for bike (Coggan levels
/// 1–4 with 5–7 merged) and run (Stryd), a 5-zone run pace set (Coggan's
/// run pace zones, with the time percentages turned into speed ones), and
/// a 5-zone LTHR set (Coggan).
pub fn builtin_templates() -> Vec<ZoneTemplate> {
    vec![
        template(
            "bike-cp-5",
            "Bike power, 5 zones (% CP)",
            Some(Sport::Bike),
            ZoneKind::Power,
            ThresholdKind::Cp,
            &[0.0, 55.0, 75.0, 90.0, 105.0],
            &[
                "Z1 Recovery",
                "Z2 Endurance",
                "Z3 Tempo",
                "Z4 Threshold",
                "Z5 VO2max+",
            ],
        ),
        template(
            "run-cp-5",
            "Run power, 5 zones (% CP, Stryd)",
            Some(Sport::Run),
            ZoneKind::Power,
            ThresholdKind::Cp,
            &[0.0, 80.0, 90.0, 100.0, 115.0],
            &[
                "Z1 Easy",
                "Z2 Moderate",
                "Z3 Threshold",
                "Z4 Interval",
                "Z5 Repetition",
            ],
        ),
        template(
            "run-pace-5",
            "Run pace, 5 zones (% threshold pace)",
            Some(Sport::Run),
            ZoneKind::Pace,
            ThresholdKind::ThresholdPace,
            &[0.0, 78.0, 88.0, 95.0, 101.0],
            &[
                "Z1 Recovery",
                "Z2 Endurance",
                "Z3 Tempo",
                "Z4 Threshold",
                "Z5 VO2max+",
            ],
        ),
        template(
            "hr-lthr-5",
            "Heart rate, 5 zones (% LTHR)",
            None,
            ZoneKind::Hr,
            ThresholdKind::Lthr,
            &[0.0, 69.0, 84.0, 95.0, 106.0],
            &[
                "Z1 Recovery",
                "Z2 Aerobic",
                "Z3 Tempo",
                "Z4 Threshold",
                "Z5 VO2max",
            ],
        ),
    ]
}

/// A zone set from a template, valid from `valid_from`, for the template's
/// sport unless `sport` overrides it.
pub fn propose(
    t: &ZoneTemplate,
    sport: Option<Sport>,
    sub_sport: Option<String>,
    valid_from: NaiveDate,
    source: &str,
) -> ZoneSet {
    ZoneSet {
        id: None,
        sport: sport.or(t.sport),
        sub_sport,
        kind: t.kind,
        bounds: t.bounds.clone(),
        names: t.names.clone(),
        valid_from,
        source: source.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use harrier_core::{Profile, Threshold, zone_index};

    fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2025, 1, 1).unwrap()
    }

    /// Every threshold a template can name, at typical values.
    fn profile() -> Profile {
        let t = |kind, value| Threshold {
            id: None,
            sport: None,
            sub_sport: None,
            kind,
            value,
            valid_from: day(),
            source: "test".into(),
        };
        use ThresholdKind::*;
        Profile {
            thresholds: vec![
                t(RestHr, 50.0),
                t(MaxHr, 190.0),
                t(Lthr, 165.0),
                t(AetHr, 145.0),
                t(Ftp, 250.0),
                t(Cp, 260.0),
                t(WPrime, 20_000.0),
                t(AetPower, 190.0),
                t(ThresholdPace, 4.0),
                t(AetPace, 3.3),
            ],
            ..Default::default()
        }
    }

    #[test]
    fn templates_are_well_formed() {
        let p = profile();
        for t in builtin_templates() {
            assert_eq!(t.bounds.len(), t.names.len(), "{}", t.id);
            let z = propose(&t, None, None, day(), "test");
            let b = p.zone_bounds(&z, Sport::Run, None, day()).unwrap();
            assert!(b.windows(2).all(|w| w[0] < w[1]), "{}: {b:?}", t.id);
        }
    }

    #[test]
    fn proposal_places_cp_in_the_right_zone() {
        let t = &builtin_templates()[1];
        let z = propose(t, None, None, day(), "cp_fit:1");
        assert_eq!(z.sport, Some(Sport::Run));
        let b = profile().zone_bounds(&z, Sport::Run, None, day()).unwrap();
        assert_eq!(z.names[zone_index(&b, 259.0).unwrap()], "Z3 Threshold");
        assert_eq!(z.names[zone_index(&b, 260.0).unwrap()], "Z4 Interval");
    }
}
