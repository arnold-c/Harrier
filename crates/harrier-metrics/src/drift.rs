//! Heart rate drift (aerobic decoupling): how far output per heartbeat
//! falls from the first half of a stretch to the second, as TrainingPeaks'
//! Pw:Hr and Pa:Hr. Output is power where there is power, else
//! grade-adjusted speed.
//!
//! Uphill Athlete's aerobic threshold test is an hour at a steady effort
//! after a warm-up: drift between 3.5 and 5 % puts the aerobic threshold at
//! the heart rate it started at. [`aet_window`] finds the longest steady
//! stretch of 40 to 60 minutes after the first 10 that such a test could
//! be.

use serde::{Deserialize, Serialize};
use specta::Type;

/// What drift is measured against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum DriftBasis {
    Power,
    /// Grade-adjusted speed.
    Pace,
}

/// Drift over a stretch of an activity, with the first half's averages.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Drift {
    /// First half's output per beat minus the second's, over the first's, %.
    pub percent: f64,
    pub basis: DriftBasis,
    /// The stretch, in seconds from the start.
    pub start_s: f64,
    pub end_s: f64,
    /// Mean heart rate over the first half, bpm.
    pub hr: f64,
    /// Mean power over the first half, W, where there is power.
    pub power: Option<f64>,
    /// Mean grade-adjusted speed over the first half, m/s, where there is
    /// speed.
    pub speed: Option<f64>,
}

/// The 1 Hz channels drift is measured on. `speed` is grade-adjusted where
/// the activity has grade.
#[derive(Debug, Clone, Copy)]
pub struct DriftInput<'a> {
    pub hr: &'a [f32],
    pub power: Option<&'a [f32]>,
    pub speed: Option<&'a [f32]>,
    pub moving: &'a [bool],
}

/// Fewest usable samples in each half.
const MIN_HALF: usize = 60;

impl DriftInput<'_> {
    fn len(&self) -> usize {
        self.hr.len()
    }

    /// Power if it has any effort in `a..b`, else speed.
    fn basis(&self, a: usize, b: usize) -> Option<(DriftBasis, &[f32])> {
        let has = |v: &[f32]| {
            v.get(a..b)
                .is_some_and(|w| w.iter().any(|x| x.is_finite() && *x > 0.0))
        };
        match (self.power, self.speed) {
            (Some(p), _) if has(p) => Some((DriftBasis::Power, p)),
            (_, Some(s)) if has(s) => Some((DriftBasis::Pace, s)),
            _ => None,
        }
    }

    /// Mean of `values` over moving samples of `a..b` with a heart rate.
    fn mean(&self, values: &[f32], a: usize, b: usize) -> Option<f64> {
        let (sum, n) = (a..b.min(self.len()))
            .filter(|i| {
                self.moving.get(*i) == Some(&true) && self.hr[*i].is_finite() && self.hr[*i] > 0.0
            })
            .filter_map(|i| values.get(i).filter(|v| v.is_finite()))
            .fold((0.0, 0usize), |(s, n), v| (s + *v as f64, n + 1));
        (n >= MIN_HALF).then(|| sum / n as f64)
    }
}

/// Drift over samples `a..b`, split into halves by time.
pub fn drift(input: &DriftInput, a: usize, b: usize) -> Option<Drift> {
    let b = b.min(input.len());
    let mid = a + (b.saturating_sub(a)) / 2;
    let (basis, output) = input.basis(a, b)?;
    let ratio = |x, y| Some(input.mean(output, x, y)? / input.mean(input.hr, x, y)?);
    let (first, second) = (ratio(a, mid)?, ratio(mid, b)?);
    (first > 0.0).then_some(())?;
    Some(Drift {
        percent: (first - second) / first * 100.0,
        basis,
        start_s: a as f64,
        end_s: b as f64,
        hr: input.mean(input.hr, a, mid)?,
        power: input.power.and_then(|p| input.mean(p, a, mid)),
        speed: input.speed.and_then(|s| input.mean(s, a, mid)),
    })
}

/// Drift over the activity without its first and last 10 minutes (when at
/// least 20 minutes are left).
pub fn activity_drift(input: &DriftInput) -> Option<Drift> {
    let n = input.len();
    (n >= 40 * 60).then(|| drift(input, 600, n - 600))?
}

/// What counts as steady enough for an aerobic threshold test.
#[derive(Debug, Clone, Copy)]
pub struct Steady {
    /// Seconds of warm-up left out at the start.
    pub warm_up_s: usize,
    /// Shortest and longest stretch, minutes.
    pub min_minutes: usize,
    pub max_minutes: usize,
    /// Least share of the stretch spent moving.
    pub moving: f64,
    /// Each minute's mean output within this share of the stretch's…
    pub output_band: f64,
    /// …for at least this share of its minutes.
    pub output_minutes: f64,
    /// The first minutes' heart rates within this many bpm of their mean.
    pub hr_band: f64,
    pub hr_settle_minutes: usize,
}

pub const STEADY: Steady = Steady {
    warm_up_s: 600,
    min_minutes: 40,
    max_minutes: 60,
    moving: 0.98,
    output_band: 0.10,
    output_minutes: 0.90,
    hr_band: 5.0,
    hr_settle_minutes: 5,
};

/// Per-minute means: moving share, output and heart rate.
struct Minute {
    moving: f64,
    output: Option<f64>,
    hr: Option<f64>,
}

fn minutes(input: &DriftInput, output: &[f32]) -> Vec<Minute> {
    let mean = |v: &[f32]| {
        let f: Vec<f64> = v
            .iter()
            .filter(|x| x.is_finite())
            .map(|x| *x as f64)
            .collect();
        (!f.is_empty()).then(|| f.iter().sum::<f64>() / f.len() as f64)
    };
    (0..input.len() / 60)
        .map(|m| {
            let r = m * 60..(m + 1) * 60;
            Minute {
                moving: input.moving[r.clone()].iter().filter(|x| **x).count() as f64 / 60.0,
                output: output.get(r.clone()).and_then(mean),
                hr: mean(&input.hr[r]),
            }
        })
        .collect()
}

fn is_steady(mins: &[Minute], rules: &Steady) -> bool {
    let n = mins.len() as f64;
    if mins.iter().map(|m| m.moving).sum::<f64>() / n < rules.moving {
        return false;
    }
    let outputs: Option<Vec<f64>> = mins.iter().map(|m| m.output).collect();
    let Some(outputs) = outputs else { return false };
    let mean = outputs.iter().sum::<f64>() / n;
    let within = outputs
        .iter()
        .filter(|o| (*o - mean).abs() <= rules.output_band * mean)
        .count();
    if mean <= 0.0 || (within as f64) < rules.output_minutes * n {
        return false;
    }
    let settle: Option<Vec<f64>> = mins
        .iter()
        .take(rules.hr_settle_minutes)
        .map(|m| m.hr)
        .collect();
    let Some(settle) = settle else { return false };
    let hr_mean = settle.iter().sum::<f64>() / settle.len() as f64;
    settle.iter().all(|h| (h - hr_mean).abs() <= rules.hr_band)
}

/// The longest steady stretch for an aerobic threshold test, the earliest
/// of equal length, as samples `start..end`.
pub fn aet_window(input: &DriftInput, rules: &Steady) -> Option<(usize, usize)> {
    let first = rules.warm_up_s.div_ceil(60);
    let (_, output) = input.basis(rules.warm_up_s, input.len())?;
    let mins = minutes(input, output);
    (rules.min_minutes..=rules.max_minutes)
        .rev()
        .find_map(|len| {
            (first..=mins.len().checked_sub(len)?)
                .find(|s| is_steady(&mins[*s..s + len], rules))
                .map(|s| (s * 60, (s + len) * 60))
        })
}

/// Drift over the aerobic threshold test stretch, if there is one.
pub fn aet_test(input: &DriftInput) -> Option<Drift> {
    let (a, b) = aet_window(input, &STEADY)?;
    drift(input, a, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `minutes` of steady power at a heart rate rising linearly by `rise`
    /// bpm, after 10 minutes of warm-up at 100 W and 110 bpm.
    fn ride(minutes: usize, watts: f32, hr: f32, rise: f32) -> (Vec<f32>, Vec<f32>, Vec<bool>) {
        let warm = 600;
        let n = warm + minutes * 60;
        let power = (0..n)
            .map(|i| if i < warm { 100.0 } else { watts })
            .collect();
        let hrs = (0..n)
            .map(|i| {
                if i < warm {
                    110.0
                } else {
                    hr + rise * (i - warm) as f32 / (n - warm) as f32
                }
            })
            .collect();
        (power, hrs, vec![true; n])
    }

    fn input<'a>(p: &'a [f32], hr: &'a [f32], moving: &'a [bool]) -> DriftInput<'a> {
        DriftInput {
            hr,
            power: Some(p),
            speed: None,
            moving,
        }
    }

    #[test]
    fn drift_compares_output_per_beat_between_halves() {
        // HR rises 140 → 147 over an hour at 200 W: about 2.5 % drift.
        let (p, hr, moving) = ride(60, 200.0, 140.0, 7.0);
        let d = drift(&input(&p, &hr, &moving), 600, 4200).unwrap();
        assert_eq!(d.basis, DriftBasis::Power);
        assert!((d.percent - 2.4).abs() < 0.2, "{}", d.percent);
        assert!((d.hr - 141.75).abs() < 0.1);
        assert_eq!(d.power, Some(200.0));
    }

    #[test]
    fn finds_the_longest_steady_stretch_after_the_warm_up() {
        let (p, hr, moving) = ride(75, 200.0, 140.0, 8.0);
        let i = input(&p, &hr, &moving);
        assert_eq!(aet_window(&i, &STEADY), Some((600, 600 + 3600)));
        let d = aet_test(&i).unwrap();
        assert!(d.percent > 2.0 && d.percent < 4.0, "{}", d.percent);
    }

    #[test]
    fn an_unsteady_effort_is_no_test() {
        let (mut p, hr, moving) = ride(60, 200.0, 140.0, 5.0);
        // Hard intervals every other 5 minutes.
        for (i, v) in p.iter_mut().enumerate().skip(600) {
            if (i / 300) % 2 == 0 {
                *v = 320.0;
            }
        }
        assert_eq!(aet_window(&input(&p, &hr, &moving), &STEADY), None);
    }

    #[test]
    fn stops_spoil_a_test() {
        let (p, hr, mut moving) = ride(45, 200.0, 140.0, 5.0);
        moving[1200..1300].iter_mut().for_each(|m| *m = false);
        assert_eq!(aet_window(&input(&p, &hr, &moving), &STEADY), None);
    }

    #[test]
    fn runs_without_power_use_speed() {
        let (_, hr, moving) = ride(50, 0.0, 150.0, 6.0);
        let speed = vec![3.2f32; hr.len()];
        let i = DriftInput {
            hr: &hr,
            power: None,
            speed: Some(&speed),
            moving: &moving,
        };
        let d = aet_test(&i).unwrap();
        assert_eq!(d.basis, DriftBasis::Pace);
        assert!((d.speed.unwrap() - 3.2).abs() < 1e-6);
        assert_eq!(d.end_s - d.start_s, 3000.0);
    }

    #[test]
    fn activity_drift_leaves_out_the_first_and_last_ten_minutes() {
        let (p, hr, moving) = ride(50, 200.0, 140.0, 5.0);
        let d = activity_drift(&input(&p, &hr, &moving)).unwrap();
        assert_eq!((d.start_s, d.end_s), (600.0, (600 + 50 * 60 - 600) as f64));
    }
}
