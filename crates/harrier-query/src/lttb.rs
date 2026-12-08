//! Largest-Triangle-Three-Buckets downsampling that respects gaps.
//!
//! Each run of finite values is downsampled on its own, with a share of the
//! point budget proportional to its length, and always keeps its first,
//! last, minimum and maximum points. Runs are separated by a gap marker so
//! charts draw breaks, never drops to zero.

/// Selected sample indices; `None` marks a gap between runs.
pub fn downsample(x: &[f64], y: &[f32], budget: usize) -> Vec<Option<usize>> {
    let finite = |i: usize| x[i].is_finite() && y[i].is_finite();
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut start = None;
    for i in 0..y.len().min(x.len()) {
        match (finite(i), start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                runs.push((s, i));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        runs.push((s, y.len().min(x.len())));
    }
    let total: usize = runs.iter().map(|(a, b)| b - a).sum();
    let mut out = Vec::new();
    for (k, &(a, b)) in runs.iter().enumerate() {
        if k > 0 {
            out.push(None);
        }
        let len = b - a;
        let share = if total <= budget {
            len
        } else {
            ((budget as f64 * len as f64 / total as f64).round() as usize).max(2)
        };
        out.extend(
            lttb_run(&x[a..b], &y[a..b], share)
                .into_iter()
                .map(|i| Some(a + i)),
        );
    }
    out
}

fn lttb_run(x: &[f64], y: &[f32], threshold: usize) -> Vec<usize> {
    let n = y.len();
    if threshold >= n || threshold < 3 {
        return if threshold >= n {
            (0..n).collect()
        } else {
            vec![0, n - 1].into_iter().take(n).collect()
        };
    }
    let every = (n - 2) as f64 / (threshold - 2) as f64;
    let mut picked = Vec::with_capacity(threshold + 2);
    picked.push(0);
    let mut a = 0usize;
    for i in 0..threshold - 2 {
        let avg_start = ((i + 1) as f64 * every) as usize + 1;
        let avg_end = (((i + 2) as f64 * every) as usize + 1).min(n);
        let span = (avg_end - avg_start).max(1) as f64;
        let (avg_x, avg_y) = (avg_start..avg_end.max(avg_start + 1).min(n))
            .fold((0.0, 0.0), |(sx, sy), j| (sx + x[j], sy + y[j] as f64));
        let (avg_x, avg_y) = (avg_x / span, avg_y / span);
        let range_start = (i as f64 * every) as usize + 1;
        let range_end = ((i + 1) as f64 * every) as usize + 1;
        let (ax, ay) = (x[a], y[a] as f64);
        let mut best = (range_start, -1.0);
        for j in range_start..range_end.min(n - 1) {
            let area = ((ax - avg_x) * (y[j] as f64 - ay) - (ax - x[j]) * (avg_y - ay)).abs();
            if area > best.1 {
                best = (j, area);
            }
        }
        picked.push(best.0);
        a = best.0;
    }
    picked.push(n - 1);
    // Guarantee the extremes survive.
    let (min_i, max_i) = (0..n).fold((0, 0), |(lo, hi), i| {
        (
            if y[i] < y[lo] { i } else { lo },
            if y[i] > y[hi] { i } else { hi },
        )
    });
    picked.extend([min_i, max_i]);
    picked.sort_unstable();
    picked.dedup();
    picked
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn xs(n: usize) -> Vec<f64> {
        (0..n).map(|i| i as f64).collect()
    }

    #[test]
    fn small_inputs_pass_through() {
        let y = [1.0, 2.0, 3.0];
        assert_eq!(downsample(&xs(3), &y, 10), vec![Some(0), Some(1), Some(2)]);
    }

    #[test]
    fn gaps_become_markers() {
        let y = [1.0, 2.0, f32::NAN, f32::NAN, 5.0, 6.0];
        assert_eq!(
            downsample(&xs(6), &y, 100),
            vec![Some(0), Some(1), None, Some(4), Some(5)]
        );
    }

    proptest! {
        #[test]
        fn keeps_first_last_and_extremes(
            y in proptest::collection::vec(-1000.0f32..1000.0, 3..3000),
            budget in 3usize..500,
        ) {
            let picked: Vec<usize> = downsample(&xs(y.len()), &y, budget).into_iter().flatten().collect();
            let max_i = (0..y.len()).fold(0, |m, i| if y[i] > y[m] { i } else { m });
            let min_i = (0..y.len()).fold(0, |m, i| if y[i] < y[m] { i } else { m });
            prop_assert_eq!(picked[0], 0);
            prop_assert_eq!(*picked.last().unwrap(), y.len() - 1);
            prop_assert!(picked.contains(&max_i) && picked.contains(&min_i));
            prop_assert!(picked.windows(2).all(|w| w[0] < w[1]));
            prop_assert!(picked.len() <= budget.max(y.len().min(budget)) + 2);
        }
    }
}
