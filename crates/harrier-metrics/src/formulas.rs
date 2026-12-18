//! The physiology formulas behind the built-in metrics.

use crate::series;

/// Seconds-weighted TSS: `s · NP · IF / (threshold · 3600) · 100`.
pub fn tss(seconds: f64, np: f64, threshold: f64) -> f64 {
    let intensity = np / threshold;
    seconds * np * intensity / (threshold * 3600.0) * 100.0
}

/// W′ balance in joules per second (the Froncioni–Skiba differential
/// model): spend above CP, recover exponentially below it.
pub fn w_prime_balance(power: &[f32], cp: f64, w_prime: f64) -> Vec<f64> {
    let mut bal = w_prime;
    power
        .iter()
        .map(|p| {
            let p = series::finite_or_zero(*p);
            if p > cp {
                bal -= p - cp;
            } else {
                bal += (w_prime - bal) * (cp - p) / w_prime;
            }
            bal
        })
        .collect()
}

/// Banister TRIMP weighting for one second at heart-rate reserve fraction
/// `hrr`, in minutes.
pub fn trimp_weight(hrr: f64, female: bool) -> f64 {
    let (a, b) = if female { (0.86, 1.67) } else { (0.64, 1.92) };
    hrr * a * (b * hrr).exp() / 60.0
}

/// Heart-rate reserve fraction, clamped to 0..=1.
pub fn hrr(hr: f64, rest: f64, max: f64) -> f64 {
    ((hr - rest) / (max - rest)).clamp(0.0, 1.0)
}

/// Banister TRIMP over a heart-rate channel.
pub fn trimp(hr: &[f32], rest: f64, max: f64, female: bool) -> f64 {
    hr.iter()
        .filter(|h| h.is_finite())
        .map(|h| trimp_weight(hrr(*h as f64, rest, max), female))
        .sum()
}

/// hrTSS: TRIMP relative to an hour at LTHR, times 100.
pub fn hrtss(trimp: f64, lthr: f64, rest: f64, max: f64, female: bool) -> f64 {
    let hour_at_lthr = 3600.0 * trimp_weight(hrr(lthr, rest, max), female);
    trimp / hour_at_lthr * 100.0
}

/// Minetti et al. (2002) energy cost of running on grade `i` (fraction), in
/// J/kg/m.
pub fn minetti_cost(i: f64) -> f64 {
    let i = i.clamp(-0.45, 0.45);
    155.4 * i.powi(5) - 30.4 * i.powi(4) - 43.3 * i.powi(3) + 46.3 * i.powi(2) + 19.5 * i + 3.6
}

/// Speed adjusted to the flat-ground equivalent for the grade (percent).
pub fn grade_adjusted_speed(speed: &[f32], grade: Option<&[f32]>) -> Vec<f32> {
    let flat = minetti_cost(0.0);
    speed
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let g = grade
                .and_then(|g| g.get(i))
                .filter(|g| g.is_finite())
                .map_or(0.0, |g| *g as f64 / 100.0);
            (*s as f64 * minetti_cost(g) / flat) as f32
        })
        .collect()
}

/// A runner's frontal area, m²: 0.266 × the Du Bois body surface area
/// (Skiba's GOVSS).
pub fn runner_frontal_area(weight_kg: f64, height_m: f64) -> f64 {
    0.266 * 0.2025 * height_m.powf(0.725) * weight_kg.powf(0.425)
}

/// Skiba's running power for GOVSS, W: Minetti's energy cost of running on
/// `grade` (fraction) scaled by running efficiency at `speed` (m/s), plus
/// air resistance. The kinetic term for accelerating is left out.
pub fn running_power(speed: f64, grade: f64, weight_kg: f64, height_m: f64) -> f64 {
    if !(speed > 0.0) || weight_kg <= 0.0 {
        return 0.0;
    }
    let aero =
        0.5 * 1.2 * 0.9 * runner_frontal_area(weight_kg, height_m) * speed * speed / weight_kg;
    let efficiency = (0.25 + 0.054 * speed) * (1.0 - 0.5 * speed / 8.33);
    (aero + minetti_cost(grade) * efficiency) * speed * weight_kg
}

/// Epley estimated one-rep max.
pub fn e1rm(load_kg: f64, reps: u32) -> f64 {
    epley(load_kg, reps as f64)
}

/// Epley estimated one-rep max of a set from the reps it could have gone
/// to: its reps plus its reps in reserve (RPE as RIR where only RPE was
/// logged), so a set left 4 short of failure counts for more than the same
/// set taken to failure. A set with no effort logged counts as taken to
/// failure.
pub fn e1rm_set(load_kg: f64, reps: u32, rpe: Option<f64>, rir: Option<f64>) -> f64 {
    epley(
        load_kg,
        harrier_core::strength::reps_to_failure(reps, rpe, rir),
    )
}

fn epley(load_kg: f64, reps: f64) -> f64 {
    if reps <= 1.0 {
        load_kg
    } else {
        load_kg * (1.0 + reps / 30.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_hour_at_threshold_is_100_tss() {
        assert!((tss(3600.0, 250.0, 250.0) - 100.0).abs() < 1e-9);
        assert!((tss(1800.0, 250.0, 250.0) - 50.0).abs() < 1e-9);
    }

    #[test]
    fn an_hour_at_lthr_is_100_hrtss() {
        let hr = vec![170.0f32; 3600];
        let t = trimp(&hr, 50.0, 190.0, false);
        assert!((hrtss(t, 170.0, 50.0, 190.0, false) - 100.0).abs() < 1e-6);
    }

    #[test]
    fn w_prime_drains_above_cp_and_recovers_below() {
        let mut p = vec![350.0f32; 60];
        p.extend(vec![100.0f32; 600]);
        let bal = w_prime_balance(&p, 250.0, 20_000.0);
        assert!((bal[59] - 14_000.0).abs() < 1e-6);
        assert!(bal[659] > 19_000.0 && bal[659] < 20_000.0);
    }

    #[test]
    fn uphill_running_costs_more() {
        assert!(minetti_cost(0.1) > minetti_cost(0.0));
        let adj = grade_adjusted_speed(&[3.0, 3.0], Some(&[0.0, 10.0]));
        assert!((adj[0] - 3.0).abs() < 1e-6 && adj[1] > 3.0);
    }

    #[test]
    fn running_power_rises_with_speed_and_grade() {
        let flat = running_power(4.0, 0.0, 70.0, 1.75);
        assert!(flat > 330.0 && flat < 420.0, "{flat}");
        assert!(running_power(4.5, 0.0, 70.0, 1.75) > flat);
        assert!(running_power(4.0, 0.05, 70.0, 1.75) > flat);
        assert_eq!(running_power(0.0, 0.0, 70.0, 1.75), 0.0);
    }

    #[test]
    fn epley() {
        assert_eq!(e1rm(100.0, 1), 100.0);
        assert!((e1rm(100.0, 10) - 133.333).abs() < 0.01);
        assert_eq!(e1rm_set(100.0, 6, None, Some(4.0)), e1rm(100.0, 10));
        assert_eq!(e1rm_set(100.0, 8, Some(8.0), None), e1rm(100.0, 10));
        assert_eq!(e1rm_set(100.0, 10, None, None), e1rm(100.0, 10));
        assert!(e1rm_set(100.0, 8, None, Some(4.0)) > e1rm_set(100.0, 8, None, Some(0.0)));
    }
}
