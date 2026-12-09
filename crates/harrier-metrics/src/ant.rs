//! The anaerobic threshold from an all-out effort, as in Uphill Athlete's
//! DIY test: the hardest 30 minutes (by power, else grade-adjusted speed)
//! and the mean heart rate, power and speed over it. Worth offering as the
//! anaerobic threshold on a test, or when its heart rate is above the
//! threshold heart rate in effect.

use crate::drift::DriftInput;
use crate::series::{best_window, masked_mean};

/// The test's length, s. Uphill Athlete's test runs 30 to 60 minutes; the
/// hardest 30 is what every such effort has.
pub const ANT_TEST_S: usize = 30 * 60;

/// The hardest stretch of an activity and its means.
#[derive(Debug, Clone, PartialEq)]
pub struct AntTest {
    pub start_s: usize,
    pub hr: f64,
    pub power: Option<f64>,
    pub speed: Option<f64>,
}

/// The hardest [`ANT_TEST_S`] of an activity, if it has heart rate and
/// power or speed for that long.
pub fn ant_test(input: &DriftInput) -> Option<AntTest> {
    let output = input
        .power
        .filter(|p| p.iter().any(|v| *v > 0.0))
        .or(input.speed)?;
    let (start, _) = best_window(output, ANT_TEST_S)?;
    let r = start..start + ANT_TEST_S;
    let moving = &input.moving[r.clone()];
    let mean = |v: &[f32]| masked_mean(&v[r.clone()], moving);
    Some(AntTest {
        start_s: start,
        hr: mean(input.hr).filter(|h| *h > 0.0)?,
        power: input.power.and_then(mean),
        speed: input.speed.and_then(mean),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_hardest_half_hour() {
        // 20 easy minutes, 30 hard, 10 easy.
        let n = 3600;
        let hard = |i: usize| (1200..3000).contains(&i);
        let power: Vec<f32> = (0..n)
            .map(|i| if hard(i) { 280.0 } else { 150.0 })
            .collect();
        let hr: Vec<f32> = (0..n)
            .map(|i| if hard(i) { 168.0 } else { 130.0 })
            .collect();
        let moving = vec![true; n];
        let t = ant_test(&DriftInput {
            hr: &hr,
            power: Some(&power),
            speed: None,
            moving: &moving,
        })
        .unwrap();
        assert_eq!(t.start_s, 1200);
        assert_eq!((t.hr, t.power), (168.0, Some(280.0)));
    }

    #[test]
    fn needs_half_an_hour() {
        let v = vec![200.0f32; 1000];
        let moving = vec![true; 1000];
        assert_eq!(
            ant_test(&DriftInput {
                hr: &v,
                power: Some(&v),
                speed: None,
                moving: &moving
            }),
            None
        );
    }
}
