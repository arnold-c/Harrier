//! Smoothing of 1 Hz streams, chosen per sport and stream by the user's
//! processing rules. A gap (`NaN`) stays a gap and no window reaches
//! across one; pinned samples (edited by hand) keep their values, though
//! they count in their neighbours' windows.

use serde::{Deserialize, Serialize};
use specta::Type;

/// How a stream is smoothed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum SmoothMethod {
    /// Left as it is.
    #[default]
    None,
    /// The mean of a centred window.
    Mean,
    /// The median of a centred window, which keeps steps sharp.
    Median,
    /// An exponentially weighted mean run forwards then backwards, so it
    /// lags neither way. The window is its time constant.
    Ewma,
}

/// A smoothing method and its window.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
pub struct Smoothing {
    pub method: SmoothMethod,
    /// Seconds the window spans (the time constant, for `ewma`).
    pub window_s: u32,
}

impl Smoothing {
    /// Whether smoothing changes anything.
    pub fn is_none(&self) -> bool {
        self.method == SmoothMethod::None || self.window_s < 2
    }
}

/// `values` smoothed as `s` says, with `pinned` samples (where true)
/// kept as they are. `pinned` may be shorter than `values`, or empty.
pub fn smooth(values: &[f32], s: &Smoothing, pinned: &[bool]) -> Vec<f32> {
    if s.is_none() {
        return values.to_vec();
    }
    let mut out = vec![f32::NAN; values.len()];
    for run in runs(values) {
        let part = &values[run.clone()];
        let smoothed = match s.method {
            SmoothMethod::Mean => centred_mean(part, s.window_s as usize / 2),
            SmoothMethod::Median => centred_median(part, s.window_s as usize / 2),
            SmoothMethod::Ewma => two_way_ewma(part, s.window_s as f64),
            SmoothMethod::None => part.to_vec(),
        };
        out[run].copy_from_slice(&smoothed);
    }
    for (i, keep) in pinned.iter().enumerate().take(values.len()) {
        if *keep {
            out[i] = values[i];
        }
    }
    out
}

/// The index ranges of runs of finite values.
fn runs(values: &[f32]) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, v) in values.iter().enumerate() {
        match (v.is_finite(), start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                out.push(s..i);
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        out.push(s..values.len());
    }
    out
}

/// Mean over `±half` samples of a run with no gaps.
fn centred_mean(run: &[f32], half: usize) -> Vec<f32> {
    let mut prefix = Vec::with_capacity(run.len() + 1);
    prefix.push(0.0f64);
    for v in run {
        prefix.push(prefix.last().unwrap() + *v as f64);
    }
    (0..run.len())
        .map(|i| {
            let (a, b) = (i.saturating_sub(half), (i + half + 1).min(run.len()));
            ((prefix[b] - prefix[a]) / (b - a) as f64) as f32
        })
        .collect()
}

/// Median over `±half` samples of a run with no gaps.
fn centred_median(run: &[f32], half: usize) -> Vec<f32> {
    (0..run.len())
        .map(|i| {
            let (a, b) = (i.saturating_sub(half), (i + half + 1).min(run.len()));
            median(&run[a..b])
        })
        .collect()
}

/// The median of finite values (the mean of the middle two for an even
/// count); `NaN` when there are none.
pub fn median(values: &[f32]) -> f32 {
    let mut v: Vec<f32> = values.iter().copied().filter(|x| x.is_finite()).collect();
    if v.is_empty() {
        return f32::NAN;
    }
    v.sort_by(f32::total_cmp);
    let m = v.len() / 2;
    if v.len() % 2 == 1 {
        v[m]
    } else {
        (v[m - 1] + v[m]) / 2.0
    }
}

/// Exponentially weighted mean with time constant `tau`, run forwards and
/// then backwards over a run with no gaps.
fn two_way_ewma(run: &[f32], tau: f64) -> Vec<f32> {
    let k = 1.0 - (-1.0 / tau).exp();
    let pass = |values: &mut dyn Iterator<Item = f64>| -> Vec<f64> {
        let mut avg = None;
        values
            .map(|v| {
                let next = avg.map_or(v, |a: f64| a + k * (v - a));
                avg = Some(next);
                next
            })
            .collect()
    };
    let forward = pass(&mut run.iter().map(|v| *v as f64));
    let mut back = pass(&mut forward.iter().rev().copied());
    back.reverse();
    back.into_iter().map(|v| v as f32).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn by(method: SmoothMethod, window_s: u32) -> Smoothing {
        Smoothing { method, window_s }
    }

    #[test]
    fn none_or_a_tiny_window_changes_nothing() {
        let v = [1.0, 5.0, 2.0];
        assert_eq!(smooth(&v, &Smoothing::default(), &[]), v);
        assert_eq!(smooth(&v, &by(SmoothMethod::Mean, 1), &[]), v);
    }

    #[test]
    fn the_mean_evens_out_noise_and_keeps_gaps() {
        let v = [10.0, 20.0, 10.0, 20.0, f32::NAN, 30.0, 30.0];
        let s = smooth(&v, &by(SmoothMethod::Mean, 3), &[]);
        assert_eq!(s[1], 40.0 / 3.0);
        assert_eq!(s[0], 15.0, "the window shrinks at the ends");
        assert!(s[4].is_nan());
        // No window reaches across the gap.
        assert_eq!(s[5], 30.0);
    }

    #[test]
    fn the_median_drops_a_spike_and_keeps_a_step() {
        let v = [100.0, 100.0, 250.0, 100.0, 100.0, 200.0, 200.0, 200.0];
        let s = smooth(&v, &by(SmoothMethod::Median, 3), &[]);
        assert_eq!(s[2], 100.0);
        assert_eq!(&s[5..], &[200.0, 200.0, 200.0]);
    }

    #[test]
    fn the_two_way_ewma_does_not_lag() {
        let mut v = vec![0.0f32; 60];
        v[30..].fill(10.0);
        let s = smooth(&v, &by(SmoothMethod::Ewma, 5), &[]);
        // Symmetric about the step.
        assert!((s[29] + s[30] - 10.0).abs() < 0.5, "{} {}", s[29], s[30]);
        assert!(s[0] < 0.1 && s[59] > 9.9, "{} {}", s[0], s[59]);
    }

    #[test]
    fn pinned_samples_keep_their_values() {
        let v = [10.0, 20.0, 10.0, 20.0];
        let s = smooth(&v, &by(SmoothMethod::Mean, 3), &[false, true]);
        assert_eq!(s[1], 20.0);
        assert_eq!(s[2], 50.0 / 3.0);
    }

    #[test]
    fn medians_of_even_counts_and_gaps() {
        assert_eq!(median(&[1.0, 4.0, f32::NAN, 2.0, 3.0]), 2.5);
        assert!(median(&[f32::NAN]).is_nan());
    }
}
