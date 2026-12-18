//! Censored & sub-maximal observations:
//! - Exact truncated-normal moment-matching Kalman updates (lower & upper bounds)
//! - Student-t robust observation errors (outlier resistance)
//! - Published strength RPE-to-%1RM tables (Tuchscherer RTS default + Helms/Zourdos)
//! - Athlete-learned bike/run RPE-to-margin curve

use nalgebra::Matrix3;
use serde::{Deserialize, Serialize};
use specta::Type;
use statrs::distribution::{Continuous, ContinuousCDF, Normal};

use crate::capacity::kalman::update_exact;
use crate::capacity::state::{KalmanState, StateParams};
use crate::response::ObservationKind;

/// Stable inverse Mills ratio `phi(x) / (1 - Phi(x))` for lower truncation `Z >= x`.
pub fn inverse_mills_lower(x: f64) -> f64 {
    if x > 6.5 {
        // Asymptotic expansion: x + 1/x - 2/x^3 + ...
        x + 1.0 / x - 2.0 / (x * x * x)
    } else if x < -30.0 {
        0.0
    } else {
        let std_n = Normal::new(0.0, 1.0).unwrap();
        let surv = (1.0 - std_n.cdf(x)).max(1e-300);
        std_n.pdf(x) / surv
    }
}

/// Stable inverse Mills ratio `phi(x) / Phi(x)` for upper truncation `Z <= x`.
pub fn inverse_mills_upper(x: f64) -> f64 {
    inverse_mills_lower(-x)
}

/// Truncated-normal moment-matching update for a lower bound `y_obs >= bound`
/// (e.g. completed a test below maximum or hit a high training effort).
///
/// Raises the mean and modestly reduces uncertainty without treating the bound
/// as an exact maximal measurement.
pub fn update_lower_bound(
    state: &KalmanState,
    params: &StateParams,
    bound: f64,
    noise_sd: f64,
) -> (KalmanState, f64, f64) {
    let h = params.obs_vector();
    let m = state.mean_vec();
    let p = state.cov_mat();
    let r = noise_sd.max(1e-4).powi(2);

    let mu = h.dot(&m);
    let s2 = ((h.transpose() * p * h)[0] + r).max(1e-12);
    let s = s2.sqrt();

    let alpha = (bound - mu) / s;
    let lam = inverse_mills_lower(alpha);
    // Posterior moments of Y = H x + eps | Y >= bound:
    let delta_mean = s * lam;
    let var_factor = (1.0 - lam * (lam - alpha)).clamp(1e-4, 1.0);

    // Project moments back onto the 3D state vector x:
    // Cov(x, Y) = P H, so:
    // m_post = m + (P H / s^2) * (E[Y|Y>=b] - mu)
    // P_post = P - (1 - var_factor) * (P H)(P H)^T / s^2
    let ph = p * h;
    let m_new = m + (ph / s2) * delta_mean;
    let reduction = (1.0 - var_factor).clamp(0.0, 0.99);
    let p_new = p - (ph * ph.transpose()) * (reduction / s2);
    let p_sym = ensure_psd(0.5 * (p_new + p_new.transpose()));

    (KalmanState::from_nalgebra(m_new, p_sym), delta_mean, s)
}

/// Truncated-normal moment-matching update for an upper bound `y_obs <= bound`
/// (e.g. failed to hold target power on a test).
pub fn update_upper_bound(
    state: &KalmanState,
    params: &StateParams,
    bound: f64,
    noise_sd: f64,
) -> (KalmanState, f64, f64) {
    let h = params.obs_vector();
    let m = state.mean_vec();
    let p = state.cov_mat();
    let r = noise_sd.max(1e-4).powi(2);

    let mu = h.dot(&m);
    let s2 = ((h.transpose() * p * h)[0] + r).max(1e-12);
    let s = s2.sqrt();

    let beta = (bound - mu) / s;
    let lam = inverse_mills_upper(beta);
    let delta_mean = -s * lam;
    let var_factor = (1.0 - lam * (lam + beta)).clamp(1e-4, 1.0);

    let ph = p * h;
    let m_new = m + (ph / s2) * delta_mean;
    let reduction = (1.0 - var_factor).clamp(0.0, 0.99);
    let p_new = p - (ph * ph.transpose()) * (reduction / s2);
    let p_sym = ensure_psd(0.5 * (p_new + p_new.transpose()));

    (KalmanState::from_nalgebra(m_new, p_sym), delta_mean, s)
}

/// Student-t robust Kalman update for exact observations (scale-mixture of Gaussians
/// with `df` degrees of freedom, e.g. `df = 4.0`).
///
/// Large innovations (such as a power-meter spike or mis-tagged activity) smoothly
/// inflate the effective observation noise variance so a single outlier cannot drag
/// the hidden state.
pub fn update_exact_student_t(
    state: &KalmanState,
    params: &StateParams,
    y: f64,
    noise_sd: f64,
    df: f64,
) -> (KalmanState, f64, f64, f64) {
    let nu = df.max(1.5);
    let (mu, state_sd) = state.predicted_capacity(params);
    let s2 = (state_sd * state_sd + noise_sd.max(1e-4).powi(2)).max(1e-12);
    let innov = y - mu;
    let d2 = (innov * innov) / s2;

    // Posterior expectation of precision weight u = (nu + 1) / (nu + d^2).
    // Clamp at <= 1.0 so inliers keep nominal noise_sd while outliers inflate variance.
    let weight = ((nu + 1.0) / (nu + d2)).clamp(1e-4, 1.0);
    let eff_sd = noise_sd / weight.sqrt();
    let (next, _, s_eff) = update_exact(state, params, y, eff_sd);
    (next, innov, s_eff, weight)
}

/// Student-t negative log density for an exact innovation `y - mu` with scale `scale`.
pub fn student_t_neg_log_pdf(y: f64, mu: f64, scale: f64, df: f64) -> f64 {
    let nu = df.max(1.5);
    let s = scale.max(1e-4);
    let z = (y - mu) / s;
    let log_norm = statrs::function::gamma::ln_gamma(0.5 * (nu + 1.0))
        - statrs::function::gamma::ln_gamma(0.5 * nu)
        - 0.5 * (nu * std::f64::consts::PI).ln()
        - s.ln();
    -(log_norm - 0.5 * (nu + 1.0) * (1.0 + (z * z) / nu).ln())
}

/// Unified observation update dispatching across Exact (Student-t), LowerBound,
/// UpperBound, and SubMaximal observations.
pub fn update_observation(
    state: &KalmanState,
    params: &StateParams,
    value: f64,
    kind: ObservationKind,
    noise_sd: f64,
    student_t_df: Option<f64>,
) -> (KalmanState, f64, f64) {
    match kind {
        ObservationKind::Exact => {
            if let Some(df) = student_t_df {
                let (st, innov, sd, _) = update_exact_student_t(state, params, value, noise_sd, df);
                (st, innov, sd)
            } else {
                update_exact(state, params, value, noise_sd)
            }
        }
        ObservationKind::LowerBound => update_lower_bound(state, params, value, noise_sd),
        ObservationKind::UpperBound => update_upper_bound(state, params, value, noise_sd),
        ObservationKind::SubMaximal => {
            let wide_sd = (noise_sd * 3.0).max(10.0);
            if let Some(df) = student_t_df {
                let (st, innov, sd, _) = update_exact_student_t(state, params, value, wide_sd, df);
                (st, innov, sd)
            } else {
                update_exact(state, params, value, wide_sd)
            }
        }
    }
}

fn ensure_psd(mut m: Matrix3<f64>) -> Matrix3<f64> {
    for i in 0..3 {
        if m[(i, i)] < 1e-9 {
            m[(i, i)] = 1e-9;
        }
    }
    m
}

/// Selectable published RPE-to-%1RM tables for strength e1RM estimation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum RpeTableKind {
    /// Mike Tuchscherer, Reactive Training Systems (RTS) RPE chart (default).
    #[default]
    TuchschererRts,
    /// Helms et al. (2016) / Zourdos et al. (2016) RIR-based RPE chart.
    HelmsZourdos,
}

impl RpeTableKind {
    pub fn citation(self) -> &'static str {
        match self {
            RpeTableKind::TuchschererRts => {
                "Tuchscherer, M. — Reactive Training Systems (RTS) RPE-to-%1RM Table"
            }
            RpeTableKind::HelmsZourdos => {
                "Helms et al. (2016) / Zourdos et al. (2016) — RIR-based RPE Strength Table"
            }
        }
    }
}

/// Returns predicted `% of 1RM` (in `(0.0, 1.0]`) for `reps` (1..=12) and `rpe` (6.0..=10.0).
/// Uses bilinear/linear interpolation across half-RPE steps.
pub fn rpe_to_pct_1rm(table: RpeTableKind, reps: u32, rpe: f64) -> f64 {
    let reps_clamped = reps.clamp(1, 12) as usize;
    let rpe_clamped = rpe.clamp(6.0, 10.0);

    // Rows: reps 1..=12; Columns: RPE 10.0, 9.5, 9.0, 8.5, 8.0, 7.5, 7.0, 6.5, 6.0.
    const RTS_TABLE: [[f64; 9]; 12] = [
        [
            1.000, 0.978, 0.955, 0.939, 0.922, 0.907, 0.892, 0.878, 0.863,
        ], // 1
        [
            0.955, 0.939, 0.922, 0.907, 0.892, 0.878, 0.863, 0.850, 0.837,
        ], // 2
        [
            0.922, 0.907, 0.892, 0.878, 0.863, 0.850, 0.837, 0.824, 0.811,
        ], // 3
        [
            0.892, 0.878, 0.863, 0.850, 0.837, 0.824, 0.811, 0.799, 0.786,
        ], // 4
        [
            0.863, 0.850, 0.837, 0.824, 0.811, 0.799, 0.786, 0.774, 0.762,
        ], // 5
        [
            0.837, 0.824, 0.811, 0.799, 0.786, 0.774, 0.762, 0.751, 0.739,
        ], // 6
        [
            0.811, 0.799, 0.786, 0.774, 0.762, 0.751, 0.739, 0.723, 0.707,
        ], // 7
        [
            0.786, 0.774, 0.762, 0.751, 0.739, 0.723, 0.707, 0.694, 0.680,
        ], // 8
        [
            0.762, 0.751, 0.739, 0.723, 0.707, 0.694, 0.680, 0.667, 0.653,
        ], // 9
        [
            0.739, 0.723, 0.707, 0.694, 0.680, 0.667, 0.653, 0.640, 0.626,
        ], // 10
        [
            0.707, 0.694, 0.680, 0.667, 0.653, 0.640, 0.626, 0.613, 0.599,
        ], // 11
        [
            0.680, 0.667, 0.653, 0.640, 0.626, 0.613, 0.599, 0.586, 0.574,
        ], // 12
    ];

    const HELMS_TABLE: [[f64; 9]; 12] = [
        [
            1.000, 0.980, 0.960, 0.940, 0.920, 0.905, 0.890, 0.875, 0.860,
        ], // 1
        [
            0.950, 0.935, 0.920, 0.905, 0.890, 0.875, 0.860, 0.845, 0.830,
        ], // 2
        [
            0.920, 0.905, 0.890, 0.875, 0.860, 0.845, 0.830, 0.815, 0.800,
        ], // 3
        [
            0.890, 0.875, 0.860, 0.845, 0.830, 0.815, 0.800, 0.785, 0.770,
        ], // 4
        [
            0.860, 0.845, 0.830, 0.815, 0.800, 0.785, 0.770, 0.755, 0.740,
        ], // 5
        [
            0.830, 0.815, 0.800, 0.785, 0.770, 0.755, 0.740, 0.725, 0.710,
        ], // 6
        [
            0.805, 0.790, 0.775, 0.760, 0.745, 0.730, 0.715, 0.700, 0.685,
        ], // 7
        [
            0.780, 0.765, 0.750, 0.735, 0.720, 0.705, 0.690, 0.675, 0.660,
        ], // 8
        [
            0.755, 0.740, 0.725, 0.710, 0.695, 0.680, 0.665, 0.650, 0.635,
        ], // 9
        [
            0.730, 0.715, 0.700, 0.685, 0.670, 0.655, 0.640, 0.625, 0.610,
        ], // 10
        [
            0.705, 0.690, 0.675, 0.660, 0.645, 0.630, 0.615, 0.600, 0.585,
        ], // 11
        [
            0.680, 0.665, 0.650, 0.635, 0.620, 0.605, 0.590, 0.575, 0.560,
        ], // 12
    ];

    let row = match table {
        RpeTableKind::TuchschererRts => &RTS_TABLE[reps_clamped - 1],
        RpeTableKind::HelmsZourdos => &HELMS_TABLE[reps_clamped - 1],
    };

    // Index in [0.0, 8.0] where 0.0 -> RPE 10.0 and 8.0 -> RPE 6.0.
    let pos = ((10.0 - rpe_clamped) * 2.0).clamp(0.0, 8.0);
    let lo = pos.floor() as usize;
    let hi = (lo + 1).min(8);
    let frac = pos - lo as f64;
    row[lo] * (1.0 - frac) + row[hi] * frac
}

/// Converts a strength set `(load_kg, reps, rpe, rir)` into `(e1rm_kg, obs_kind, noise_sd)`.
///
/// Sets to failure (RPE >= 9.75 / RIR <= 0.25) are `Exact`; working sets with RPE >= 7
/// (RIR <= 3) are `SubMaximal` with noise scaling with RIR and rep count. Easier sets,
/// such as openGym's "4+" RIR, say only that the lifter had at least that many reps
/// left, so they become lower bounds: Epley at the reps done plus those in reserve.
/// A set with no effort logged counts as RPE 8.
pub fn strength_set_to_e1rm(
    table: RpeTableKind,
    load_kg: f64,
    reps: u32,
    rpe: Option<f64>,
    rir: Option<f64>,
) -> Option<(f64, ObservationKind, f64)> {
    if load_kg <= 0.0 || reps == 0 {
        return None;
    }
    let eff_rpe = rpe
        .or_else(|| rir.map(|r| 10.0 - r))
        .unwrap_or(8.0)
        .clamp(5.0, 10.0);
    let pct = rpe_to_pct_1rm(table, reps, eff_rpe);
    let e1rm = load_kg / pct.max(0.35);

    let rir_est = (10.0 - eff_rpe).max(0.0);
    let (kind, rel_sd) = if rir_est <= 0.25 && reps <= 8 {
        (ObservationKind::Exact, 0.02 + 0.004 * (reps - 1) as f64)
    } else if eff_rpe >= 7.0 {
        (
            ObservationKind::SubMaximal,
            0.035 + 0.015 * rir_est + 0.004 * (reps.saturating_sub(1)) as f64,
        )
    } else {
        // Easy set: the reps in reserve are a floor, so Epley at reps + RIR
        // is a floor too.
        let in_reserve = rir.unwrap_or(rir_est).max(0.0);
        let floor_e1rm = load_kg * (1.0 + (reps as f64 + in_reserve) / 30.0);
        return Some((floor_e1rm, ObservationKind::LowerBound, floor_e1rm * 0.05));
    };

    Some((e1rm, kind, (e1rm * rel_sd).max(1.5)))
}

/// Athlete-specific RPE-to-margin curve for bike and run efforts completed below maximum.
///
/// Models fractional capacity margin `m(rpe) = max(0, slope * (10 - rpe) + intercept)`
/// so an effort of `value` at `rpe` implies true capacity `value * (1 + m(rpe))`
/// with uncertainty `margin_sd_pct`. Starts wide and is learned from tests where RPE was logged.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct RpeMarginCurve {
    /// Additional fractional headroom per RPE point below 10 (e.g. 0.028 = +2.8% per RPE).
    pub slope_per_rpe: f64,
    /// Constant fractional offset at RPE 10 (bias correction).
    pub intercept: f64,
    /// Fractional SD of the margin estimate (starts wide at 0.04 = 4%).
    pub margin_sd: f64,
    pub n_samples: usize,
}

impl Default for RpeMarginCurve {
    fn default() -> Self {
        Self {
            slope_per_rpe: 0.028,
            intercept: 0.0,
            margin_sd: 0.045,
            n_samples: 0,
        }
    }
}

impl RpeMarginCurve {
    /// Expected fractional headroom above an effort completed at `rpe`.
    pub fn expected_margin_frac(&self, rpe: f64) -> f64 {
        let deficit = (10.0 - rpe.clamp(1.0, 10.0)).max(0.0);
        (self.intercept + self.slope_per_rpe * deficit).clamp(0.0, 0.35)
    }

    /// Converts a sub-maximal or below-max endurance effort `(value, rpe)` into
    /// `(implied_capacity, noise_sd)` using the athlete's learned margin curve.
    pub fn estimate_capacity(&self, effort_value: f64, rpe: f64) -> (f64, f64) {
        let deficit = (10.0 - rpe.clamp(1.0, 10.0)).max(0.0);
        let margin = self.expected_margin_frac(rpe);
        let implied = effort_value * (1.0 + margin);
        // Uncertainty grows with distance from RPE 10.
        let rel_sd = self.margin_sd * (1.0 + 0.35 * deficit);
        (implied, (implied * rel_sd).max(3.0))
    }

    /// Bayesian ridge update of `(intercept, slope_per_rpe)` from paired observations
    /// `(effort_value, reference_max_capacity, rpe)`, shrinking toward population prior.
    pub fn fit_from_pairs(pairs: &[(f64, f64, f64)]) -> Self {
        let prior = Self::default();
        if pairs.is_empty() {
            return prior;
        }
        // Regression target: y_i = (ref_i / effort_i) - 1, predictor x_i = (10 - rpe_i).
        let mut s00 = 4.0; // prior precision on intercept
        let mut s01 = 0.0;
        let mut s11 = 8.0; // prior precision on slope
        let mut b0 = 4.0 * prior.intercept;
        let mut b1 = 8.0 * prior.slope_per_rpe;

        let mut xs = Vec::with_capacity(pairs.len());
        let mut ys = Vec::with_capacity(pairs.len());
        for &(eff, ref_cap, rpe) in pairs {
            if eff <= 0.0 || ref_cap <= 0.0 {
                continue;
            }
            let x = (10.0 - rpe.clamp(1.0, 10.0)).max(0.0);
            let y = (ref_cap / eff - 1.0).clamp(-0.1, 0.4);
            s00 += 1.0;
            s01 += x;
            s11 += x * x;
            b0 += y;
            b1 += x * y;
            xs.push(x);
            ys.push(y);
        }

        let det = s00 * s11 - s01 * s01;
        if det.abs() < 1e-12 || xs.is_empty() {
            return prior;
        }
        let intercept = ((s11 * b0 - s01 * b1) / det).clamp(-0.05, 0.08);
        let slope = ((s00 * b1 - s01 * b0) / det).clamp(0.005, 0.08);

        // Residual SD blended with prior SD.
        let sse: f64 = xs
            .iter()
            .zip(&ys)
            .map(|(&x, &y)| (y - (intercept + slope * x)).powi(2))
            .sum();
        let n = xs.len() as f64;
        let post_var = (sse + 4.0 * prior.margin_sd * prior.margin_sd) / (n + 4.0);

        Self {
            slope_per_rpe: slope,
            intercept,
            margin_sd: post_var.sqrt().clamp(0.015, 0.10),
            n_samples: xs.len(),
        }
    }
}
