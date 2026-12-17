//! Performance management chart: daily load, then exponentially weighted
//! fitness (CTL) and fatigue (ATL), and form (TSB).

use std::collections::BTreeMap;

use chrono::NaiveDate;
use harrier_core::Sport;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Time constants in days.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
pub struct PmcConstants {
    pub ctl_days: f64,
    pub atl_days: f64,
}

impl Default for PmcConstants {
    fn default() -> Self {
        Self {
            ctl_days: 42.0,
            atl_days: 7.0,
        }
    }
}

/// One metric summed into a lens, for some sports, times a scale.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct LoadSource {
    pub metric: String,
    /// Empty means every sport.
    pub sports: Vec<Sport>,
    pub scale: f64,
}

/// Which load score the built-in lenses sum for endurance sports.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum LoadModel {
    /// Coggan: TSS, rTSS or hrTSS in the athlete's zone priority (`load`).
    #[default]
    Coggan,
    /// Skiba: GOVSS for foot sports, BikeScore with power, else hrTSS.
    Skiba,
    /// Heart rate only: hrTSS (TRIMP normalised to an hour at LTHR = 100),
    /// even where power or pace is recorded.
    Trimp,
    /// Heart rate only, raw Banister TRIMP.
    TrimpRaw,
}

impl LoadModel {
    pub const ALL: [LoadModel; 4] = [
        LoadModel::Coggan,
        LoadModel::Skiba,
        LoadModel::Trimp,
        LoadModel::TrimpRaw,
    ];

    /// The per-activity metric the model sums.
    pub fn metric(self) -> &'static str {
        match self {
            LoadModel::Coggan => "load",
            LoadModel::Skiba => "load_skiba",
            LoadModel::Trimp => "hrtss",
            LoadModel::TrimpRaw => "trimp",
        }
    }
}

/// What a PMC sums per day.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Lens {
    pub name: String,
    pub sources: Vec<LoadSource>,
}

impl Lens {
    /// The built-in lenses with Coggan's load.
    pub fn builtin(name: &str, lift_scale: f64) -> Option<Lens> {
        Self::builtin_with(name, lift_scale, LoadModel::Coggan)
    }

    /// The built-in lenses: bike, run, lift and combined, summing `model`'s
    /// score for endurance sports. Lifting uses session RPE times
    /// `lift_scale`, since it is not in TSS units.
    pub fn builtin_with(name: &str, lift_scale: f64, model: LoadModel) -> Option<Lens> {
        let load = model.metric();
        let src = |metric: &str, sports: &[Sport], scale| LoadSource {
            metric: metric.into(),
            sports: sports.to_vec(),
            scale,
        };
        let endurance: Vec<Sport> = Sport::ALL
            .iter()
            .copied()
            .filter(|s| *s != Sport::Strength)
            .collect();
        let sources = match name {
            "bike" => vec![src(load, &[Sport::Bike], 1.0)],
            "run" => vec![src(load, &[Sport::Run], 1.0)],
            "lift" => vec![src("session_rpe_load", &[Sport::Strength], lift_scale)],
            "combined" => vec![
                src(load, &endurance, 1.0),
                src("session_rpe_load", &[Sport::Strength], lift_scale),
            ],
            _ => return None,
        };
        Some(Lens {
            name: name.into(),
            sources,
        })
    }
}

/// One day of the chart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PmcPoint {
    pub date: NaiveDate,
    pub load: f64,
    pub ctl: f64,
    pub atl: f64,
    /// Yesterday's CTL minus yesterday's ATL.
    pub tsb: f64,
    /// The load is planned, not done.
    #[serde(default)]
    pub projected: bool,
}

/// Runs the model from the first load (or `from`) through `to`, returning
/// the days from `from` on. Earlier loads still warm the averages up.
pub fn pmc(
    daily: &BTreeMap<NaiveDate, f64>,
    from: NaiveDate,
    to: NaiveDate,
    k: PmcConstants,
) -> Vec<PmcPoint> {
    let start = daily.keys().next().copied().map_or(from, |d| d.min(from));
    let (kc, ka) = (
        1.0 - (-1.0 / k.ctl_days).exp(),
        1.0 - (-1.0 / k.atl_days).exp(),
    );
    let (mut ctl, mut atl) = (0.0, 0.0);
    let mut out = Vec::new();
    for date in start.iter_days().take_while(|d| *d <= to) {
        let load = daily.get(&date).copied().unwrap_or(0.0);
        let tsb = ctl - atl;
        ctl += (load - ctl) * kc;
        atl += (load - atl) * ka;
        if date >= from {
            out.push(PmcPoint {
                date,
                load,
                ctl,
                atl,
                tsb,
                projected: false,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn d(n: u64) -> NaiveDate {
        NaiveDate::from_ymd_opt(2025, 1, 1).unwrap() + chrono::Days::new(n)
    }

    #[test]
    fn constant_load_converges() {
        let daily: BTreeMap<_, _> = (0..400).map(|i| (d(i), 100.0)).collect();
        let p = pmc(&daily, d(0), d(399), PmcConstants::default());
        let last = p.last().unwrap();
        assert!((last.ctl - 100.0).abs() < 0.1 && (last.atl - 100.0).abs() < 1e-6);
        assert!(last.tsb.abs() < 0.2);
        assert!(p[10].atl > p[10].ctl, "fatigue rises faster than fitness");
    }

    #[test]
    fn earlier_loads_warm_up_the_window() {
        let daily: BTreeMap<_, _> = (0..60).map(|i| (d(i), 50.0)).collect();
        let p = pmc(&daily, d(60), d(61), PmcConstants::default());
        assert_eq!(p.len(), 2);
        assert!(p[0].ctl > 30.0);
        assert_eq!(p[0].load, 0.0);
    }

    #[test]
    fn builtin_lenses() {
        assert_eq!(Lens::builtin("lift", 0.5).unwrap().sources[0].scale, 0.5);
        assert_eq!(Lens::builtin("combined", 1.0).unwrap().sources.len(), 2);
        assert!(Lens::builtin("swim", 1.0).is_none());
    }

    #[test]
    fn load_models_swap_the_endurance_metric_only() {
        let lens = Lens::builtin_with("combined", 1.0, LoadModel::Trimp).unwrap();
        assert_eq!(lens.sources[0].metric, "hrtss");
        assert_eq!(lens.sources[1].metric, "session_rpe_load");
        let bike = Lens::builtin_with("bike", 1.0, LoadModel::TrimpRaw).unwrap();
        assert_eq!(bike.sources[0].metric, "trimp");
        assert_eq!(Lens::builtin("run", 1.0).unwrap().sources[0].metric, "load");
        let skiba = Lens::builtin_with("run", 1.0, LoadModel::Skiba).unwrap();
        assert_eq!(skiba.sources[0].metric, "load_skiba");
    }

    proptest! {
        #[test]
        fn stays_finite_and_decays_over_long_empty_periods(gap in 1u64..3000, load in 0.0f64..500.0) {
            let daily: BTreeMap<_, _> = [(d(0), load)].into_iter().collect();
            let p = pmc(&daily, d(0), d(gap), PmcConstants::default());
            let last = p.last().unwrap();
            prop_assert!(last.ctl.is_finite() && last.atl.is_finite());
            prop_assert!(last.ctl >= 0.0 && last.ctl <= load);
            prop_assert!(last.atl <= last.ctl + 1e-9 || gap < 30);
        }
    }
}
