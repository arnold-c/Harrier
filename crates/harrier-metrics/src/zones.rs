//! Zone templates: the published zone systems as starting points, and
//! proposals of dated zone sets from them. Zones are numbered from 1 at
//! the bottom in every system; where a system numbers or names them
//! otherwise, its own name follows in brackets (see docs/zones.md).

use chrono::NaiveDate;
use harrier_core::{DerivedRef, Sport, ThresholdKind, ZoneBound, ZoneKind, ZoneRef, ZoneSet};
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ZoneTemplate {
    pub id: String,
    /// The system and what it is based on, such as "Friel (run) · LTHR".
    pub name: String,
    /// Who published the zones, such as "Friel" or "Uphill Athlete".
    pub system: String,
    /// What the zones are worked out from, such as "LTHR" or "AeT and AnT".
    pub basis: String,
    /// Where the zones come from.
    pub reference: String,
    pub sport: Option<Sport>,
    pub kind: ZoneKind,
    /// Lower bound of each zone.
    pub bounds: Vec<ZoneBound>,
    pub names: Vec<String>,
}

/// Bounds at percentages of one reference; a 0 is the open bottom of the
/// first zone.
fn percents(of: impl Into<ZoneRef> + Copy, percents: &[f64]) -> Vec<ZoneBound> {
    percents
        .iter()
        .map(|p| match p {
            0.0 => ZoneBound::FLOOR,
            p => ZoneBound::percent(*p, of),
        })
        .collect()
}

/// Uphill Athlete's zones, from the aerobic threshold `aet` and the
/// anaerobic threshold `ant`: recovery below AeT − 20 %, then AeT − 20 %,
/// AeT − 10 %, AeT and AnT. Power and pace use the same percentages.
fn uphill(aet: ThresholdKind, ant: impl Into<ZoneRef>) -> Vec<ZoneBound> {
    vec![
        ZoneBound::FLOOR,
        ZoneBound::percent(80.0, aet),
        ZoneBound::percent(90.0, aet),
        ZoneBound::percent(100.0, aet),
        ZoneBound::percent(100.0, ant),
    ]
}

struct Spec {
    id: &'static str,
    system: &'static str,
    basis: &'static str,
    reference: &'static str,
    sport: Option<Sport>,
    kind: ZoneKind,
    bounds: Vec<ZoneBound>,
    names: &'static [&'static str],
}

impl From<Spec> for ZoneTemplate {
    fn from(s: Spec) -> Self {
        ZoneTemplate {
            id: s.id.into(),
            name: format!("{} · {}", s.system, s.basis),
            system: s.system.into(),
            basis: s.basis.into(),
            reference: s.reference.into(),
            sport: s.sport,
            kind: s.kind,
            bounds: s.bounds,
            names: s.names.iter().map(|n| n.to_string()).collect(),
        }
    }
}

const FRIEL: &str = "Joe Friel, Quick guide to setting zones (TrainingPeaks)";
const COGGAN: &str = "Allen and Coggan, Training and Racing with a Power Meter";
const EIGHTY_TWENTY: &str = "80/20 Endurance zone calculator";
const UPHILL: &str = "Uphill Athlete training zones (Training for the Uphill Athlete)";

const FRIEL_NAMES: &[&str] = &[
    "Z1 Recovery",
    "Z2 Aerobic",
    "Z3 Tempo",
    "Z4 Subthreshold",
    "Z5 Superthreshold (Friel 5a)",
    "Z6 Aerobic capacity (Friel 5b)",
    "Z7 Anaerobic capacity (Friel 5c)",
];
const EIGHTY_TWENTY_NAMES: &[&str] = &[
    "Z1 Low aerobic",
    "Z2 Moderate aerobic",
    "Z3 (80/20 X)",
    "Z4 Threshold (80/20 3)",
    "Z5 (80/20 Y)",
    "Z6 VO2max (80/20 4)",
    "Z7 Speed (80/20 5)",
];
const UPHILL_NAMES: &[&str] = &[
    "Z1 Recovery (UA recovery)",
    "Z2 Easy aerobic (UA 1)",
    "Z3 Aerobic, up to AeT (UA 2)",
    "Z4 AeT to AnT (UA 3)",
    "Z5 Above AnT (UA 4)",
];
const FIVE_NAMES: &[&str] = &[
    "Z1 Recovery",
    "Z2 Endurance",
    "Z3 Tempo",
    "Z4 Threshold",
    "Z5 VO2max+",
];

/// The built-in zone systems for heart rate, power and pace.
pub fn builtin_templates() -> Vec<ZoneTemplate> {
    use ThresholdKind::*;
    use ZoneKind::{Hr, Pace, Power};
    let spec = |id, system, basis, reference, sport, kind, bounds, names| Spec {
        id,
        system,
        basis,
        reference,
        sport,
        kind,
        bounds,
        names,
    };
    vec![
        // Heart rate.
        spec(
            "hr-lthr-5",
            "Coggan",
            "LTHR",
            COGGAN,
            None,
            Hr,
            percents(Lthr, &[0.0, 69.0, 84.0, 95.0, 106.0]),
            &[
                "Z1 Recovery",
                "Z2 Aerobic",
                "Z3 Tempo",
                "Z4 Threshold",
                "Z5 VO2max",
            ],
        ),
        spec(
            "hr-friel-run-7",
            "Friel (run)",
            "LTHR",
            FRIEL,
            Some(Sport::Run),
            Hr,
            percents(Lthr, &[0.0, 85.0, 90.0, 95.0, 100.0, 103.0, 106.0]),
            FRIEL_NAMES,
        ),
        spec(
            "hr-friel-bike-7",
            "Friel (bike)",
            "LTHR",
            FRIEL,
            Some(Sport::Bike),
            Hr,
            percents(Lthr, &[0.0, 81.0, 90.0, 94.0, 100.0, 103.0, 106.0]),
            FRIEL_NAMES,
        ),
        spec(
            "hr-8020-7",
            "80/20",
            "LTHR",
            EIGHTY_TWENTY,
            None,
            Hr,
            percents(Lthr, &[0.0, 81.0, 90.0, 95.0, 100.0, 102.0, 105.0]),
            EIGHTY_TWENTY_NAMES,
        ),
        spec(
            "hr-hrr-5",
            "Karvonen",
            "Heart rate reserve",
            "Karvonen: resting HR + % of (max − resting)",
            None,
            Hr,
            percents(DerivedRef::Hrr, &[0.0, 60.0, 70.0, 80.0, 90.0]),
            FIVE_NAMES,
        ),
        spec(
            "hr-max-5",
            "% max HR",
            "Max HR",
            "Five zones of 10 % of max HR, as on most watches",
            None,
            Hr,
            percents(MaxHr, &[0.0, 60.0, 70.0, 80.0, 90.0]),
            FIVE_NAMES,
        ),
        spec(
            "hr-ua-5",
            "Uphill Athlete",
            "AeT and AnT (LTHR)",
            UPHILL,
            None,
            Hr,
            uphill(AetHr, Lthr),
            UPHILL_NAMES,
        ),
        // Power.
        spec(
            "bike-cp-5",
            "Coggan, levels 5–7 merged",
            "CP",
            COGGAN,
            Some(Sport::Bike),
            Power,
            percents(Cp, &[0.0, 55.0, 75.0, 90.0, 105.0]),
            FIVE_NAMES,
        ),
        spec(
            "bike-coggan-7",
            "Coggan",
            "FTP",
            COGGAN,
            Some(Sport::Bike),
            Power,
            percents(Ftp, &[0.0, 56.0, 76.0, 91.0, 106.0, 121.0, 151.0]),
            &[
                "Z1 Active recovery",
                "Z2 Endurance",
                "Z3 Tempo",
                "Z4 Lactate threshold",
                "Z5 VO2max",
                "Z6 Anaerobic capacity",
                "Z7 Neuromuscular",
            ],
        ),
        spec(
            "bike-8020-7",
            "80/20 (bike)",
            "FTP",
            EIGHTY_TWENTY,
            Some(Sport::Bike),
            Power,
            percents(Ftp, &[0.0, 70.0, 83.0, 91.0, 100.0, 102.0, 110.0]),
            EIGHTY_TWENTY_NAMES,
        ),
        // Stryd's bounds as its help centre and power manual give them. Its
        // Easy zone starts at 65 % of CP; here Z1 starts at 0, as every
        // template's first zone does.
        spec(
            "run-cp-5",
            "Stryd",
            "CP",
            "Stryd running power zones",
            Some(Sport::Run),
            Power,
            percents(Cp, &[0.0, 80.0, 90.0, 100.0, 115.0]),
            &[
                "Z1 Easy",
                "Z2 Moderate",
                "Z3 Threshold",
                "Z4 Interval",
                "Z5 Repetition",
            ],
        ),
        spec(
            "run-power-8020-7",
            "80/20 (run)",
            "FTP",
            EIGHTY_TWENTY,
            Some(Sport::Run),
            Power,
            percents(Ftp, &[0.0, 76.0, 88.0, 94.0, 100.0, 103.0, 120.0]),
            EIGHTY_TWENTY_NAMES,
        ),
        spec(
            "power-ua-ftp-5",
            "Uphill Athlete",
            "AeT and AnT (FTP)",
            UPHILL,
            None,
            Power,
            uphill(AetPower, Ftp),
            UPHILL_NAMES,
        ),
        spec(
            "power-ua-cp30-5",
            "Uphill Athlete",
            "AeT and AnT (CP30)",
            UPHILL,
            None,
            Power,
            uphill(AetPower, DerivedRef::Cp30),
            UPHILL_NAMES,
        ),
        // Pace, as percentages of threshold speed.
        spec(
            "run-pace-5",
            "Friel, 5a–c merged",
            "Threshold pace",
            FRIEL,
            Some(Sport::Run),
            Pace,
            percents(ThresholdPace, &[0.0, 78.0, 88.0, 95.0, 101.0]),
            FIVE_NAMES,
        ),
        spec(
            "run-pace-friel-7",
            "Friel",
            "Threshold pace",
            FRIEL,
            Some(Sport::Run),
            Pace,
            percents(ThresholdPace, &[0.0, 78.0, 88.0, 95.0, 101.0, 104.0, 111.0]),
            FRIEL_NAMES,
        ),
        spec(
            "run-pace-8020-7",
            "80/20 (run)",
            "Threshold pace",
            EIGHTY_TWENTY,
            Some(Sport::Run),
            Pace,
            percents(ThresholdPace, &[0.0, 76.0, 87.0, 93.0, 100.0, 102.0, 115.0]),
            EIGHTY_TWENTY_NAMES,
        ),
        spec(
            "swim-pace-8020-7",
            "80/20 (swim)",
            "Threshold pace",
            EIGHTY_TWENTY,
            Some(Sport::Swim),
            Pace,
            percents(ThresholdPace, &[0.0, 84.0, 91.0, 96.0, 100.0, 102.0, 106.0]),
            EIGHTY_TWENTY_NAMES,
        ),
        spec(
            "pace-ua-5",
            "Uphill Athlete",
            "AeT and AnT (threshold pace)",
            UPHILL,
            None,
            Pace,
            uphill(AetPace, ThresholdPace),
            UPHILL_NAMES,
        ),
    ]
    .into_iter()
    .map(ZoneTemplate::from)
    .collect()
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

    fn template(id: &str) -> ZoneTemplate {
        builtin_templates()
            .into_iter()
            .find(|t| t.id == id)
            .unwrap()
    }

    #[test]
    fn uphill_athlete_zones_follow_aet_and_ant() {
        let t = template("hr-ua-5");
        let z = propose(&t, None, None, day(), "test");
        // AeT 145, LTHR (AnT) 165.
        let b = profile().zone_bounds(&z, Sport::Run, None, day()).unwrap();
        assert_eq!(b, vec![0.0, 116.0, 130.5, 145.0, 165.0]);
        assert_eq!(z.names[2], "Z3 Aerobic, up to AeT (UA 2)");
        // AnT power from the CP curve at 30 minutes: 260 + 20000 / 1800.
        let p = propose(&template("power-ua-cp30-5"), None, None, day(), "test");
        let b = profile().zone_bounds(&p, Sport::Bike, None, day()).unwrap();
        assert!((b[4] - (260.0 + 20_000.0 / 1800.0)).abs() < 1e-9);
    }

    #[test]
    fn template_ids_are_unique() {
        let mut ids: Vec<String> = builtin_templates().into_iter().map(|t| t.id).collect();
        let n = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), n);
    }

    #[test]
    fn proposal_places_cp_in_the_right_zone() {
        let t = &template("run-cp-5");
        let z = propose(t, None, None, day(), "cp_fit:1");
        assert_eq!(z.sport, Some(Sport::Run));
        let b = profile().zone_bounds(&z, Sport::Run, None, day()).unwrap();
        assert_eq!(z.names[zone_index(&b, 259.0).unwrap()], "Z3 Threshold");
        assert_eq!(z.names[zone_index(&b, 260.0).unwrap()], "Z4 Interval");
    }
}
