//! Turns relative targets into the values a device shows on the planned
//! date: zones and percentages through the thresholds and zone sets in
//! effect for the sport.

use chrono::NaiveDate;
use harrier_core::{DerivedRef, Profile, Sport, ThresholdKind, ZoneBound, ZoneKind, ZoneRef};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::model::{StepTarget, TargetKind, ValueRange};

/// What a resolved target measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Measure {
    /// W.
    Power,
    /// bpm.
    HeartRate,
    /// m/s.
    Speed,
    Rpe,
    /// Reps in reserve.
    Rir,
    /// kg.
    Weight,
}

/// A target in absolute units.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
pub struct ResolvedTarget {
    pub measure: Measure,
    pub range: ValueRange,
    pub ramp: bool,
}

/// Where a workout is done: the athlete's profile, sport and date.
#[derive(Debug, Clone, Copy)]
pub struct Context<'a> {
    pub profile: &'a Profile,
    pub sport: Sport,
    pub sub_sport: Option<&'a str>,
    pub date: NaiveDate,
}

impl<'a> Context<'a> {
    pub fn new(profile: &'a Profile, sport: Sport, date: NaiveDate) -> Self {
        Self {
            profile,
            sport,
            sub_sport: None,
            date,
        }
    }

    pub fn threshold(&self, kind: ThresholdKind) -> Option<f64> {
        self.profile
            .threshold_value(kind, self.sport, self.sub_sport, self.date)
            .filter(|v| *v > 0.0)
    }

    /// The power intensity factor is taken against: FTP then CP for most
    /// sports, CP then FTP for runs, as the TSS metric does.
    pub fn threshold_power(&self) -> Option<f64> {
        let (first, second) = match self.sport {
            Sport::Run => (ThresholdKind::Cp, ThresholdKind::Ftp),
            _ => (ThresholdKind::Ftp, ThresholdKind::Cp),
        };
        self.threshold(first).or_else(|| self.threshold(second))
    }

    /// The target in absolute units, or `None` when a threshold or zone
    /// set it needs is missing.
    pub fn resolve(&self, t: &StepTarget) -> Option<ResolvedTarget> {
        let (measure, range) = match t.kind {
            TargetKind::Zone { zone_kind } => {
                (measure_of_zone(zone_kind), self.zones(zone_kind, t.range)?)
            }
            TargetKind::Percent { of } => {
                let v = |p: f64| {
                    self.profile.bound_value(
                        ZoneBound::percent(p, of),
                        self.sport,
                        self.sub_sport,
                        self.date,
                    )
                };
                (
                    measure_of_ref(of),
                    ValueRange {
                        low: v(t.range.low)?,
                        high: v(t.range.high)?,
                    },
                )
            }
            TargetKind::Power => (Measure::Power, t.range),
            TargetKind::HeartRate => (Measure::HeartRate, t.range),
            TargetKind::Speed => (Measure::Speed, t.range),
            TargetKind::Rpe => (Measure::Rpe, t.range),
            TargetKind::Rir => (Measure::Rir, t.range),
            TargetKind::Weight => (Measure::Weight, t.range),
        };
        Some(ResolvedTarget {
            measure,
            range,
            ramp: t.ramp,
        })
    }

    /// How many zones the zone set of `kind` in effect has.
    pub fn zone_count(&self, kind: ZoneKind) -> Option<usize> {
        let set = self
            .profile
            .zones(kind, self.sport, self.sub_sport, self.date)?;
        Some(set.bounds.len())
    }

    /// From the lower edge of zone `low` to the top of zone `high`;
    /// fractional zones interpolate within a zone.
    fn zones(&self, kind: ZoneKind, r: ValueRange) -> Option<ValueRange> {
        let set = self
            .profile
            .zones(kind, self.sport, self.sub_sport, self.date)?;
        let mut edges = self
            .profile
            .zone_bounds(set, self.sport, self.sub_sport, self.date)?;
        let last = *edges.last()?;
        edges.push(self.open_top(kind, last));
        if edges[0] <= 0.0 {
            edges[0] = self.open_bottom(kind, edges[1]);
        }
        let edge = |c: f64| -> f64 {
            let c = c.clamp(0.0, (edges.len() - 1) as f64);
            let i = (c.floor() as usize).min(edges.len() - 2);
            edges[i] + (c - i as f64) * (edges[i + 1] - edges[i])
        };
        Some(ValueRange {
            low: edge(r.low - 1.0),
            high: edge(r.high),
        })
    }

    /// A floor for a first zone that starts at nothing: resting HR, or
    /// half the next edge.
    fn open_bottom(&self, kind: ZoneKind, next: f64) -> f64 {
        match kind {
            ZoneKind::Hr => self
                .threshold(ThresholdKind::RestHr)
                .filter(|r| *r < next)
                .unwrap_or(0.5 * next),
            ZoneKind::Power | ZoneKind::Pace => 0.5 * next,
        }
    }

    /// A ceiling for the open top zone.
    fn open_top(&self, kind: ZoneKind, last: f64) -> f64 {
        match kind {
            ZoneKind::Hr => self
                .threshold(ThresholdKind::MaxHr)
                .filter(|m| *m > last)
                .unwrap_or(last * 1.05),
            ZoneKind::Power => last * 1.25,
            ZoneKind::Pace => last * 1.15,
        }
    }
}

fn measure_of_zone(kind: ZoneKind) -> Measure {
    match kind {
        ZoneKind::Power => Measure::Power,
        ZoneKind::Hr => Measure::HeartRate,
        ZoneKind::Pace => Measure::Speed,
    }
}

/// What a percentage of `r` measures.
pub fn measure_of_ref(r: ZoneRef) -> Measure {
    match r {
        ZoneRef::Derived(DerivedRef::Hrr) => Measure::HeartRate,
        ZoneRef::Derived(DerivedRef::Cp30) => Measure::Power,
        ZoneRef::Threshold(k) => match k {
            ThresholdKind::Lthr
            | ThresholdKind::MaxHr
            | ThresholdKind::RestHr
            | ThresholdKind::AetHr => Measure::HeartRate,
            ThresholdKind::ThresholdPace | ThresholdKind::AetPace => Measure::Speed,
            ThresholdKind::Ftp
            | ThresholdKind::Cp
            | ThresholdKind::WPrime
            | ThresholdKind::AetPower => Measure::Power,
        },
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use harrier_core::{Threshold, ZoneSet};

    pub fn day() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 3, 1).unwrap()
    }

    pub fn profile() -> Profile {
        let t = |sport, kind, value| Threshold {
            id: None,
            sport,
            sub_sport: None,
            kind,
            value,
            valid_from: NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(),
            source: "test".into(),
        };
        let pct = |p: &[f64], of: ThresholdKind| -> Vec<ZoneBound> {
            p.iter().map(|v| ZoneBound::percent(*v, of)).collect()
        };
        Profile {
            sex: None,
            default_weight_kg: Some(70.0),
            height_cm: None,
            thresholds: vec![
                t(Some(Sport::Bike), ThresholdKind::Ftp, 250.0),
                t(Some(Sport::Bike), ThresholdKind::Cp, 260.0),
                t(Some(Sport::Bike), ThresholdKind::WPrime, 18_000.0),
                t(None, ThresholdKind::Lthr, 170.0),
                t(None, ThresholdKind::MaxHr, 190.0),
                t(None, ThresholdKind::RestHr, 50.0),
                t(Some(Sport::Run), ThresholdKind::ThresholdPace, 4.0),
            ],
            zone_sets: vec![
                ZoneSet {
                    id: None,
                    sport: Some(Sport::Bike),
                    sub_sport: None,
                    kind: ZoneKind::Power,
                    bounds: pct(&[0.0, 55.0, 75.0, 90.0, 105.0, 120.0], ThresholdKind::Ftp),
                    names: vec![],
                    valid_from: NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(),
                    source: "test".into(),
                },
                ZoneSet {
                    id: None,
                    sport: None,
                    sub_sport: None,
                    kind: ZoneKind::Hr,
                    bounds: pct(&[0.0, 81.0, 90.0, 94.0, 100.0], ThresholdKind::Lthr),
                    names: vec![],
                    valid_from: NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(),
                    source: "test".into(),
                },
            ],
            weights: vec![],
            trend_weights: vec![],
            zone_priorities: vec![],
        }
    }

    fn target(kind: TargetKind, low: f64, high: f64) -> StepTarget {
        StepTarget {
            kind,
            range: ValueRange { low, high },
            ramp: false,
        }
    }

    #[test]
    fn zones_span_from_the_lower_edge_to_the_top() {
        let p = profile();
        let ctx = Context::new(&p, Sport::Bike, day());
        let z2 = ctx
            .resolve(&target(
                TargetKind::Zone {
                    zone_kind: ZoneKind::Power,
                },
                2.0,
                2.0,
            ))
            .unwrap();
        assert_eq!(z2.measure, Measure::Power);
        assert!((z2.range.low - 137.5).abs() < 1e-9 && (z2.range.high - 187.5).abs() < 1e-9);
        let z6 = ctx
            .resolve(&target(
                TargetKind::Zone {
                    zone_kind: ZoneKind::Power,
                },
                6.0,
                6.0,
            ))
            .unwrap();
        assert!((z6.range.high - 300.0 * 1.25).abs() < 1e-9, "open top");
        let hr5 = ctx
            .resolve(&target(
                TargetKind::Zone {
                    zone_kind: ZoneKind::Hr,
                },
                5.0,
                5.0,
            ))
            .unwrap();
        assert_eq!(hr5.range.high, 190.0, "top HR zone ends at max HR");
        let hr1 = ctx
            .resolve(&target(
                TargetKind::Zone {
                    zone_kind: ZoneKind::Hr,
                },
                1.0,
                1.0,
            ))
            .unwrap();
        assert_eq!(
            hr1.range.low, 50.0,
            "the first HR zone starts at resting HR"
        );
    }

    #[test]
    fn percentages_follow_their_reference() {
        let p = profile();
        let ctx = Context::new(&p, Sport::Bike, day());
        let cp = ctx
            .resolve(&target(
                TargetKind::Percent {
                    of: ZoneRef::Threshold(ThresholdKind::Cp),
                },
                95.0,
                105.0,
            ))
            .unwrap();
        assert!((cp.range.low - 247.0).abs() < 1e-9 && (cp.range.high - 273.0).abs() < 1e-9);
        let hrr = ctx
            .resolve(&target(
                TargetKind::Percent {
                    of: ZoneRef::Derived(DerivedRef::Hrr),
                },
                50.0,
                50.0,
            ))
            .unwrap();
        assert_eq!((hrr.measure, hrr.range.low), (Measure::HeartRate, 120.0));
        let run = Context::new(&p, Sport::Run, day());
        let pace = run
            .resolve(&target(
                TargetKind::Percent {
                    of: ZoneRef::Threshold(ThresholdKind::ThresholdPace),
                },
                90.0,
                90.0,
            ))
            .unwrap();
        assert_eq!(pace.measure, Measure::Speed);
        assert!((pace.range.low - 3.6).abs() < 1e-9);
        assert!(
            run.resolve(&target(
                TargetKind::Zone {
                    zone_kind: ZoneKind::Power
                },
                2.0,
                2.0
            ))
            .is_none(),
            "no run power zones"
        );
    }
}
