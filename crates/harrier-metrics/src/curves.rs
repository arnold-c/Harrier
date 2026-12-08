//! Mean-max (best effort) curves on a fixed duration grid, so curves from
//! many activities combine by taking the maximum at each grid point.

use std::sync::OnceLock;

use harrier_core::Channel;

use crate::series;

/// Durations in seconds: every second to 1 min, 5 s to 10 min, 30 s to
/// 1 h, 1 min to 4 h, then 5 min to 12 h.
pub fn grid() -> &'static [usize] {
    static GRID: OnceLock<Vec<usize>> = OnceLock::new();
    GRID.get_or_init(|| {
        let mut g: Vec<usize> = (1..=60).collect();
        g.extend((65..=600).step_by(5));
        g.extend((630..=3600).step_by(30));
        g.extend((3660..=14_400).step_by(60));
        g.extend((14_700..=43_200).step_by(300));
        g
    })
}

/// Channels that get a stored curve.
pub const CURVE_CHANNELS: &[Channel] = &[Channel::Power, Channel::Hr, Channel::Speed];

/// Best average for each grid duration (`NaN` where the activity is too
/// short). Power gaps count as zero; other channels skip windows with gaps.
pub fn mean_max(values: &[f32], channel: Channel) -> Vec<f32> {
    let g = grid();
    let usable = g.partition_point(|d| *d <= values.len());
    let mut out: Vec<f32> = series::best_averages(values, &g[..usable], channel == Channel::Power)
        .into_iter()
        .map(|v| v.map_or(f32::NAN, |v| v as f32))
        .collect();
    out.resize(g.len(), f32::NAN);
    out
}

/// Point-wise maximum of curves, ignoring `NaN`.
pub fn combine<'a>(curves: impl IntoIterator<Item = &'a [f32]>) -> Vec<f32> {
    let mut out = vec![f32::NAN; grid().len()];
    for c in curves {
        for (o, v) in out.iter_mut().zip(c) {
            if v.is_finite() && !(o.is_finite() && *o >= *v) {
                *o = *v;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_is_increasing() {
        assert!(grid().windows(2).all(|w| w[0] < w[1]));
        assert_eq!(grid()[0], 1);
        assert_eq!(*grid().last().unwrap(), 43_200);
    }

    #[test]
    fn curve_is_non_increasing_and_padded() {
        let p: Vec<f32> = (0..900).map(|i| 400.0 - (i as f32) * 0.3).collect();
        let c = mean_max(&p, Channel::Power);
        assert_eq!(c.len(), grid().len());
        assert_eq!(c[0], 400.0);
        let finite: Vec<f32> = c.iter().copied().filter(|v| v.is_finite()).collect();
        assert!(finite.windows(2).all(|w| w[0] >= w[1]));
        assert!(c[grid().partition_point(|d| *d <= 900)].is_nan());
    }

    #[test]
    fn combines_by_maximum() {
        let a = vec![300.0, f32::NAN];
        let b = vec![250.0, 200.0];
        let c = combine([a.as_slice(), b.as_slice()]);
        assert_eq!(&c[..2], &[300.0, 200.0]);
    }
}
