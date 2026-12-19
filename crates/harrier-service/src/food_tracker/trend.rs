//! Trend weight: a causal exponentially weighted moving average of daily
//! weights, as the food tracker works it out. The trend moves `smoothing`
//! of the way to the weight on each day with a weigh-in and holds across
//! days without one, so a later weigh-in never rewrites an earlier day.

use chrono::NaiveDate;

/// A tenth of the way each weigh-in day.
pub const DEFAULT_SMOOTHING: f64 = 0.1;

/// The trend on every day from the first weigh-in to the last, given the
/// daily mean weights (oldest first, one per day). Days without a
/// weigh-in carry the trend; nothing is invented after the last one.
pub fn trend(days: &[(NaiveDate, f64)], smoothing: f64) -> Vec<(NaiveDate, f64)> {
    let mut out: Vec<(NaiveDate, f64)> = Vec::new();
    for &(day, kg) in days {
        let next = match out.last() {
            Some(&(last_day, t)) => {
                out.extend(
                    last_day
                        .iter_days()
                        .skip(1)
                        .take_while(|d| *d < day)
                        .map(|d| (d, t)),
                );
                t + smoothing * (kg - t)
            }
            None => kg,
        };
        out.push((day, next));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2025, 1, day).unwrap()
    }

    fn close(got: &[(NaiveDate, f64)], want: &[(NaiveDate, f64)]) {
        assert_eq!(got.len(), want.len());
        for ((gd, gv), (wd, wv)) in got.iter().zip(want) {
            assert_eq!(gd, wd);
            assert!((gv - wv).abs() < 1e-9, "{gd}: {gv} vs {wv}");
        }
    }

    #[test]
    fn moves_a_share_of_the_way_each_weigh_in_day() {
        close(
            &trend(&[(d(1), 80.0), (d(2), 81.0), (d(3), 81.0)], 0.1),
            &[(d(1), 80.0), (d(2), 80.1), (d(3), 80.19)],
        );
        assert!(trend(&[], 0.1).is_empty());
    }

    #[test]
    fn gaps_carry_the_trend() {
        // Days 2 and 3 hold 80; day 4 moves a tenth of the way to 82.
        close(
            &trend(&[(d(1), 80.0), (d(4), 82.0)], 0.1),
            &[(d(1), 80.0), (d(2), 80.0), (d(3), 80.0), (d(4), 80.2)],
        );
    }
}
