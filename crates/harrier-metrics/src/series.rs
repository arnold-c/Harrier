//! Numeric helpers over 1 Hz channels. `NaN` marks a gap.

/// Trailing moving average over `window` samples, treating gaps as zero (the
/// convention for power, where a gap is coasting or a pause).
pub fn rolling_mean_zero_filled(values: &[f32], window: usize) -> Vec<f64> {
    let mut out = Vec::with_capacity(values.len());
    let mut sum = 0.0f64;
    for i in 0..values.len() {
        sum += finite_or_zero(values[i]);
        if i >= window {
            sum -= finite_or_zero(values[i - window]);
        }
        out.push(sum / window.min(i + 1) as f64);
    }
    out
}

pub fn finite_or_zero(v: f32) -> f64 {
    if v.is_finite() { v as f64 } else { 0.0 }
}

/// Normalised power style average: 30 s rolling mean, fourth-power mean,
/// fourth root. Only recorded samples (`recorded[i]`) count.
pub fn normalised(values: &[f32], recorded: &[bool]) -> Option<f64> {
    if values.len() < 30 {
        return None;
    }
    let rolled = rolling_mean_zero_filled(values, 30);
    let (sum, n) = rolled
        .iter()
        .zip(recorded)
        .skip(29)
        .filter(|(_, r)| **r)
        .fold((0.0, 0usize), |(s, n), (v, _)| (s + v.powi(4), n + 1));
    (n > 0).then(|| (sum / n as f64).powf(0.25))
}

/// Mean of finite values.
pub fn mean(values: &[f32]) -> Option<f64> {
    harrier_core::streams::finite_mean(values)
}

/// Mean of values over samples where `mask` is true and the value is finite.
pub fn masked_mean(values: &[f32], mask: &[bool]) -> Option<f64> {
    let (s, n) = values
        .iter()
        .zip(mask)
        .filter(|(v, m)| **m && v.is_finite())
        .fold((0.0, 0usize), |(s, n), (v, _)| (s + *v as f64, n + 1));
    (n > 0).then(|| s / n as f64)
}

pub fn max(values: &[f32]) -> Option<f64> {
    harrier_core::streams::finite_max(values)
}

/// Best average over any `window` consecutive samples. For `zero_gaps`
/// channels (power) gaps count as zero; otherwise windows with a gap are
/// skipped.
pub fn best_average(values: &[f32], window: usize, zero_gaps: bool) -> Option<f64> {
    best_averages(values, &[window], zero_gaps)[0]
}

/// [`best_average`] for many windows, sharing one prefix sum.
pub fn best_averages(values: &[f32], windows: &[usize], zero_gaps: bool) -> Vec<Option<f64>> {
    let n = values.len();
    let mut sum = vec![0.0f64; n + 1];
    let mut gaps = vec![0u32; n + 1];
    for i in 0..n {
        let finite = values[i].is_finite();
        sum[i + 1] = sum[i] + if finite { values[i] as f64 } else { 0.0 };
        gaps[i + 1] = gaps[i] + u32::from(!finite);
    }
    windows
        .iter()
        .map(|&w| {
            if w == 0 || w > n {
                return None;
            }
            let mut best: Option<f64> = None;
            for start in 0..=n - w {
                let end = start + w;
                let gap_count = gaps[end] - gaps[start];
                if gap_count == w as u32 || (!zero_gaps && gap_count > 0) {
                    continue;
                }
                let avg = (sum[end] - sum[start]) / w as f64;
                if best.is_none_or(|b| avg > b) {
                    best = Some(avg);
                }
            }
            best
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constant_power_normalises_to_itself() {
        let p = vec![200.0f32; 600];
        let rec = vec![true; 600];
        assert!((normalised(&p, &rec).unwrap() - 200.0).abs() < 1e-9);
    }

    #[test]
    fn variable_power_normalises_above_average() {
        let p: Vec<f32> = (0..1200)
            .map(|i| if (i / 60) % 2 == 0 { 300.0 } else { 100.0 })
            .collect();
        let np = normalised(&p, &vec![true; 1200]).unwrap();
        assert!(np > 200.0 && np < 300.0, "{np}");
    }

    #[test]
    fn best_averages_respect_gaps() {
        let v = [100.0, 300.0, f32::NAN, 400.0, 400.0];
        assert_eq!(best_average(&v, 2, false), Some(400.0));
        assert_eq!(best_average(&v, 3, false), None);
        assert_eq!(best_average(&v, 3, true), Some(800.0 / 3.0));
        assert_eq!(best_average(&v, 6, true), None);
    }
}
