//! Derived channels, worked out from stored ones when asked for: grade-
//! adjusted speed, NP's 30 s rolling power and Skiba's xPower. A gap in the
//! source stays a gap.

use harrier_core::{Channel, Streams};

use crate::formulas::grade_adjusted_speed;
use crate::series::{finite_or_zero, rolling_mean_zero_filled};

/// xPower's time constant, s.
const XPOWER_TAU: f64 = 25.0;

/// Power averaged over a trailing 30 s, gaps counted as zero.
pub fn np_power(power: &[f32]) -> Vec<f32> {
    keep_gaps(power, rolling_mean_zero_filled(power, 30))
}

/// Power with a 25 s exponentially weighted average, gaps counted as zero.
pub fn xpower(power: &[f32]) -> Vec<f32> {
    let k = 1.0 - (-1.0 / XPOWER_TAU).exp();
    let mut avg = 0.0;
    let smoothed = power
        .iter()
        .map(|p| {
            avg += k * (finite_or_zero(*p) - avg);
            avg
        })
        .collect();
    keep_gaps(power, smoothed)
}

fn keep_gaps(source: &[f32], values: Vec<f64>) -> Vec<f32> {
    source
        .iter()
        .zip(values)
        .map(|(s, v)| if s.is_finite() { v as f32 } else { f32::NAN })
        .collect()
}

/// A derived channel from the streams that hold its sources, or `None`
/// when they are missing or the channel is stored.
pub fn derive(s: &Streams, c: Channel) -> Option<Vec<f32>> {
    match c {
        Channel::GapSpeed => Some(grade_adjusted_speed(
            s.get(Channel::Speed)?,
            Some(s.get(Channel::Grade)?),
        )),
        Channel::NpPower => Some(np_power(s.get(Channel::Power)?)),
        Channel::Xpower => Some(xpower(s.get(Channel::Power)?)),
        _ => None,
    }
}

/// Adds the derived channels in `wanted` whose sources `s` holds.
pub fn add_derived(s: &mut Streams, wanted: &[Channel]) {
    for c in wanted {
        if let Some(v) = derive(s, *c) {
            s.insert(*c, v);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn np_power_is_the_rolling_mean_and_keeps_gaps() {
        let mut p = vec![300.0f32; 60];
        p[45] = f32::NAN;
        let np = np_power(&p);
        assert_eq!(np[29], 300.0);
        assert!(np[45].is_nan());
        // The gap counts as zero in the windows after it.
        assert!((np[50] - 290.0).abs() < 1e-3);
    }

    #[test]
    fn xpower_approaches_a_steady_power() {
        let x = xpower(&[200.0; 300]);
        assert!(x[0] < 10.0);
        assert!((x[24] - 200.0 * (1.0 - (-1.0f64).exp() as f32)).abs() < 2.0);
        assert!((x[299] - 200.0).abs() < 0.01);
    }

    #[test]
    fn derives_only_from_present_sources() {
        let mut s = Streams::new(3);
        s.insert(Channel::Speed, vec![3.0; 3]);
        assert!(derive(&s, Channel::GapSpeed).is_none(), "needs grade");
        s.insert(Channel::Grade, vec![0.0, 5.0, -5.0]);
        let gap = derive(&s, Channel::GapSpeed).unwrap();
        assert_eq!(gap[0], 3.0);
        assert!(gap[1] > 3.0 && gap[2] < 3.0);
        add_derived(&mut s, &[Channel::NpPower, Channel::GapSpeed]);
        assert!(s.has(Channel::GapSpeed) && !s.has(Channel::NpPower));
    }
}
