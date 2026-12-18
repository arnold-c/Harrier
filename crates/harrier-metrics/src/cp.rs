//! Critical power fitting.
//!
//! Supports both:
//! - **Upper-envelope fitting** ([`fit_envelope`]), used when fitting to a
//!   mean-max power (MMP) curve from everyday training & racing: every observed
//!   mean-max point is a lower bound on true capability, so the fitted curve
//!   rests on top of the maximal efforts (`P_model(t) >= P_obs(t)`) rather than
//!   cutting below them, matching GoldenCheetah's CP envelope behaviour.
//! - **Least-squares fitting** ([`fit`]), used for dedicated maximal test efforts
//!   that carry two-sided measurement noise.
//!
//! Both 2-parameter (`P(t) = CP + W′/t`) and 3-parameter Morton
//! (`P(t) = CP + W′ / (t + τ)` with `τ = W′ / (Pmax − CP)`) models use exact
//! variable projection in `τ` so `(CP, W′)` is solved in closed form for each `τ`,
//! guaranteeing positive, well-conditioned estimates without Levenberg–Marquardt
//! divergence.
//!
//! The **Extended CP (`eCP`)** model (`CpModel::Extended`, OmniPD / exponential-anaerobic
//! formulation) uses `P(t) = CP + W′·(1 − exp(−t/τ))/t − A·ln(max(1, t/1800))`
//! with an **outlier-resistant soft upper envelope**: steep bounded-influence penalty
//! for under-predicting legitimate efforts so the curve hugs the upper hull, while
//! redescending on extreme single-point power-meter spikes or cross-era anomalies.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum CpModel {
    TwoParam,
    ThreeParam,
    Extended,
}

/// One maximal effort: a duration and the average power held for it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Effort {
    /// Stable id for exclusion: "curve:<seconds>" or "test:<interval id>".
    pub key: String,
    pub duration_s: f64,
    pub power: f64,
    pub activity_id: Option<i64>,
    pub date: Option<NaiveDate>,
    /// Left out of the fit (clicked off by the user).
    pub excluded: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct CpFit {
    pub model: CpModel,
    pub cp: f64,
    pub w_prime: f64,
    pub pmax: Option<f64>,
    /// Extended CP aerobic decay rate beyond 30 min (W per e-fold of time), if fitted.
    #[serde(default)]
    pub aerobic_decay: Option<f64>,
    /// Of power predictions over the efforts used.
    pub r2: f64,
    /// Standard error of the power estimate, W.
    pub see: f64,
    pub cp_se: Option<f64>,
    pub w_prime_se: Option<f64>,
    pub efforts: Vec<Effort>,
    pub warnings: Vec<String>,
    /// Model power at durations from 1 s to 1 h, for plotting.
    pub curve: Vec<(f64, f64)>,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum CpError {
    #[error("need at least {0} efforts to fit this model")]
    TooFewEfforts(usize),
    #[error("the fit did not produce plausible values")]
    Implausible,
}

/// Shortest effort counted as long enough to pin CP down.
pub const LONG_EFFORT_S: f64 = 720.0;

/// Duration (30 min) above which the Extended CP model applies aerobic fatigue decay.
pub const ECP_DECAY_ONSET_S: f64 = 1800.0;

impl CpModel {
    pub fn predict(self, cp: f64, w_prime: f64, pmax: Option<f64>, t: f64) -> f64 {
        self.predict_with_decay(cp, w_prime, pmax, None, t)
    }

    pub fn predict_with_decay(
        self,
        cp: f64,
        w_prime: f64,
        pmax: Option<f64>,
        aerobic_decay: Option<f64>,
        t: f64,
    ) -> f64 {
        match (self, pmax) {
            (CpModel::ThreeParam, Some(pmax)) if pmax > cp => {
                cp + w_prime / (t + w_prime / (pmax - cp))
            }
            (CpModel::Extended, Some(pmax)) if pmax > cp => {
                let tau = w_prime / (pmax - cp);
                let anaer = w_prime * (1.0 - (-t / tau).exp()) / t;
                let decay = if t > ECP_DECAY_ONSET_S {
                    aerobic_decay.unwrap_or(0.0).max(0.0) * (t / ECP_DECAY_ONSET_S).ln()
                } else {
                    0.0
                };
                (cp + anaer - decay).max(0.0)
            }
            _ => cp + w_prime / t,
        }
    }
}

/// Fits CP by least squares (best for explicit maximal test intervals with
/// two-sided measurement noise).
pub fn fit(efforts: &[Effort], model: CpModel) -> Result<CpFit, CpError> {
    let used = usable_efforts(efforts, model)?;
    let (cp, w_prime, pmax, decay, cp_se, w_prime_se) = match model {
        CpModel::TwoParam => {
            let (cp, w, cp_se, w_se) = linear(&used);
            (cp, w, None, None, Some(cp_se), Some(w_se))
        }
        CpModel::ThreeParam => {
            let (cp, w, pmax) = morton_least_squares(&used).ok_or(CpError::Implausible)?;
            (cp, w, Some(pmax), None, None, None)
        }
        CpModel::Extended => {
            let (cp, w, pmax, a) = ecp_fit(&used, false).ok_or(CpError::Implausible)?;
            (cp, w, Some(pmax), a, None, None)
        }
    };
    build_fit(
        efforts, &used, model, cp, w_prime, pmax, decay, cp_se, w_prime_se,
    )
}

/// Fits CP as a tight upper envelope over a mean-max curve:
/// - For `TwoParam` and `ThreeParam`: strict upper envelope (`P_model(t) >= P_obs(t)`),
///   minimising excess energy `∫ (P_model − P_obs) dt`.
/// - For `Extended` (`eCP`): **outlier-resistant soft upper envelope** using a steep
///   bounded-influence (redescending) penalty for under-predictions so legitimate peak
///   efforts anchor the upper hull while isolated power-meter spikes or cross-era
///   anomalies are down-weighted and flagged in `warnings`.
pub fn fit_envelope(efforts: &[Effort], model: CpModel) -> Result<CpFit, CpError> {
    let used = usable_efforts(efforts, model)?;
    let (cp, w_prime, pmax, decay) = match model {
        CpModel::TwoParam => {
            let (cp, w, _) = solve_linear_envelope(&used, 0.0).ok_or(CpError::Implausible)?;
            (cp, w, None, None)
        }
        CpModel::ThreeParam => {
            let (cp, w, pmax) = morton_envelope(&used).ok_or(CpError::Implausible)?;
            (cp, w, Some(pmax), None)
        }
        CpModel::Extended => {
            let (cp, w, pmax, a) = ecp_fit(&used, true).ok_or(CpError::Implausible)?;
            (cp, w, Some(pmax), a)
        }
    };
    build_fit(efforts, &used, model, cp, w_prime, pmax, decay, None, None)
}

fn usable_efforts(efforts: &[Effort], model: CpModel) -> Result<Vec<&Effort>, CpError> {
    let used: Vec<&Effort> = efforts
        .iter()
        .filter(|e| !e.excluded && e.duration_s > 0.0 && e.power > 0.0)
        .collect();
    let min = match model {
        CpModel::TwoParam => 2,
        CpModel::ThreeParam | CpModel::Extended => 3,
    };
    if used.len() < min {
        return Err(CpError::TooFewEfforts(min));
    }
    Ok(used)
}

#[allow(clippy::too_many_arguments)]
fn build_fit(
    all_efforts: &[Effort],
    used: &[&Effort],
    model: CpModel,
    cp: f64,
    w_prime: f64,
    pmax: Option<f64>,
    aerobic_decay: Option<f64>,
    cp_se: Option<f64>,
    w_prime_se: Option<f64>,
) -> Result<CpFit, CpError> {
    if !(cp.is_finite() && w_prime.is_finite())
        || cp <= 0.0
        || w_prime <= 0.0
        || pmax.is_some_and(|pm| !pm.is_finite() || pm <= cp)
        || aerobic_decay.is_some_and(|a| !a.is_finite() || a < 0.0)
    {
        return Err(CpError::Implausible);
    }

    let predicted: Vec<f64> = used
        .iter()
        .map(|e| model.predict_with_decay(cp, w_prime, pmax, aerobic_decay, e.duration_s))
        .collect();
    let mean = used.iter().map(|e| e.power).sum::<f64>() / used.len() as f64;
    let ss_res: f64 = used
        .iter()
        .zip(&predicted)
        .map(|(e, p)| (e.power - p).powi(2))
        .sum();
    let ss_tot: f64 = used.iter().map(|e| (e.power - mean).powi(2)).sum();
    let params = match model {
        CpModel::TwoParam => 2,
        CpModel::ThreeParam => 3,
        CpModel::Extended => {
            if aerobic_decay.is_some() {
                4
            } else {
                3
            }
        }
    };
    let dof = (used.len() as f64 - params as f64).max(1.0);

    let mut warnings = Vec::new();
    if used.len() < 3 {
        warnings
            .push("Fewer than three efforts: the fit is exact and cannot show its error.".into());
    }
    if !used.iter().any(|e| e.duration_s >= LONG_EFFORT_S) {
        warnings.push("No effort of 12 minutes or longer: CP is likely too high.".into());
    }
    if matches!(model, CpModel::ThreeParam | CpModel::Extended)
        && !used.iter().any(|e| e.duration_s <= 60.0)
    {
        warnings.push(
            "No short effort (≤ 60 s): Pmax is weakly constrained; lower the window minimum to include sprints."
                .into(),
        );
    }
    if model == CpModel::Extended {
        let mut outliers: Vec<String> = Vec::new();
        for (e, &pred) in used.iter().zip(&predicted) {
            if e.power - pred > (15.0_f64).max(0.04 * e.power) {
                let dur = if e.duration_s < 60.0 {
                    format!("{}s", e.duration_s.round() as u32)
                } else {
                    format!("{}m", (e.duration_s / 60.0).round() as u32)
                };
                outliers.push(format!("{dur} ({} W)", e.power.round() as u32));
            }
        }
        if !outliers.is_empty() {
            warnings.push(format!(
                "Outlier-resistant envelope down-weighted {} suspected spike(s): {}.",
                outliers.len(),
                outliers.join(", ")
            ));
        }
    }

    let max_t = used.iter().map(|e| e.duration_s).fold(3600.0_f64, f64::max);
    let max_log = max_t.log10();
    let curve = (0..=80)
        .map(|i| 10f64.powf(i as f64 * max_log / 80.0))
        .map(|t| {
            (
                t,
                model.predict_with_decay(cp, w_prime, pmax, aerobic_decay, t),
            )
        })
        .collect();

    Ok(CpFit {
        model,
        cp,
        w_prime,
        pmax,
        aerobic_decay,
        r2: if ss_tot > 0.0 {
            (1.0 - ss_res / ss_tot).clamp(-1.0, 1.0)
        } else {
            1.0
        },
        see: (ss_res / dof).sqrt(),
        cp_se,
        w_prime_se,
        efforts: all_efforts.to_vec(),
        warnings,
        curve,
    })
}

/// Least squares of work on time: slope CP, intercept W′, with their
/// standard errors.
fn linear(efforts: &[&Effort]) -> (f64, f64, f64, f64) {
    let n = efforts.len() as f64;
    let t: Vec<f64> = efforts.iter().map(|e| e.duration_s).collect();
    let w: Vec<f64> = efforts.iter().map(|e| e.power * e.duration_s).collect();
    let (mt, mw) = (t.iter().sum::<f64>() / n, w.iter().sum::<f64>() / n);
    let sxx: f64 = t.iter().map(|x| (x - mt).powi(2)).sum();
    let sxy: f64 = t.iter().zip(&w).map(|(x, y)| (x - mt) * (y - mw)).sum();
    let slope = sxy / sxx;
    let intercept = mw - slope * mt;
    let ssr: f64 = t
        .iter()
        .zip(&w)
        .map(|(x, y)| (y - intercept - slope * x).powi(2))
        .sum();
    let s2 = if n > 2.0 { ssr / (n - 2.0) } else { 0.0 };
    (
        slope,
        intercept,
        (s2 / sxx).sqrt(),
        (s2 * (1.0 / n + mt * mt / sxx)).sqrt(),
    )
}

/// Exact variable-projection least squares for the 3-parameter Morton model:
/// `P(t) = CP + W′ / (t + τ)`, where `τ = W′ / (Pmax − CP) > 0`.
/// For any fixed `τ`, `(CP, W′)` is a 2-variable linear least squares problem.
fn morton_least_squares(efforts: &[&Effort]) -> Option<(f64, f64, f64)> {
    let eval_tau = |tau: f64| -> Option<(f64, f64, f64)> {
        let n = efforts.len() as f64;
        let mut su = 0.0;
        let mut sp = 0.0;
        let mut suu = 0.0;
        let mut sup = 0.0;
        for e in efforts {
            let u = 1.0 / (e.duration_s + tau);
            su += u;
            sp += e.power;
            suu += u * u;
            sup += u * e.power;
        }
        let det = n * suu - su * su;
        if det.abs() < 1e-18 {
            return None;
        }
        let cp = (suu * sp - su * sup) / det;
        let w_prime = (n * sup - su * sp) / det;
        if cp <= 1.0 || w_prime <= 100.0 {
            return None;
        }
        let sse: f64 = efforts
            .iter()
            .map(|e| {
                let pred = cp + w_prime / (e.duration_s + tau);
                (e.power - pred).powi(2)
            })
            .sum();
        Some((cp, w_prime, sse))
    };

    // Coarse log-grid over tau in [0.5, 180.0] seconds, followed by golden-section refinement.
    let lo_ln = 0.5_f64.ln();
    let hi_ln = 180.0_f64.ln();
    let steps = 160usize;
    let mut best_tau = None;
    let mut best_sse = f64::INFINITY;
    let mut best_pair = (0.0, 0.0);

    for i in 0..=steps {
        let lnt = lo_ln + (hi_ln - lo_ln) * (i as f64 / steps as f64);
        let tau = lnt.exp();
        if let Some((cp, w, sse)) = eval_tau(tau) {
            if sse < best_sse {
                best_sse = sse;
                best_tau = Some(tau);
                best_pair = (cp, w);
            }
        }
    }

    let tau0 = best_tau?;
    let mut a = (tau0.ln() - 0.15).max(lo_ln);
    let mut b = (tau0.ln() + 0.15).min(hi_ln);
    let phi = 0.618_033_988_749_895;

    for _ in 0..32 {
        let c = b - phi * (b - a);
        let d = a + phi * (b - a);
        let fc = eval_tau(c.exp()).map_or(f64::INFINITY, |x| x.2);
        let fd = eval_tau(d.exp()).map_or(f64::INFINITY, |x| x.2);
        if fc < fd {
            b = d;
        } else {
            a = c;
        }
    }
    let refined_tau = (0.5 * (a + b)).exp();
    if let Some((cp, w, sse)) = eval_tau(refined_tau) {
        if sse <= best_sse {
            let pmax = cp + w / refined_tau;
            return Some((cp, w, pmax));
        }
    }
    let pmax = best_pair.0 + best_pair.1 / tau0;
    Some((best_pair.0, best_pair.1, pmax))
}

/// Exact tightest upper envelope `CP + W′ / (t_i + τ) >= P_i` for a fixed `τ >= 0`,
/// with `CP > 0` and `W′ > 0`, minimising total excess energy
/// `∫ (P_model(t) − P_obs(t)) dt` (trapezoidal in linear duration `t`, in Joules)
/// over the observed MMP window.
///
/// Integrating over linear time `dt` (rather than weighting every sampled duration
/// equally) prevents dense short sprint points (`1–60 s`, where power is 3–4× CP)
/// from dominating the objective and lifting CP to plateau around 5 min.
///
/// Since the constraint system and excess-energy objective are linear in `(CP, W′)`,
/// the exact global minimum lies at a vertex where two observations are tight
/// (or a positive physiological bound + one observation).
fn solve_linear_envelope(efforts: &[&Effort], tau: f64) -> Option<(f64, f64, f64)> {
    let n = efforts.len();
    if n < 2 {
        return None;
    }
    let mut sorted: Vec<&Effort> = efforts.to_vec();
    sorted.sort_by(|a, b| a.duration_s.total_cmp(&b.duration_s));

    let ts: Vec<f64> = sorted.iter().map(|e| e.duration_s).collect();
    let us: Vec<f64> = ts.iter().map(|&t| 1.0 / (t + tau)).collect();
    let ps: Vec<f64> = sorted.iter().map(|e| e.power).collect();

    // Composite trapezoidal time weights dt_i so ∑ dt_i * (P_model - P_obs) equals
    // the excess energy (Joules) between the envelope and the MMP curve.
    let dts: Vec<f64> = (0..n)
        .map(|i| {
            let dt = if i == 0 {
                0.5 * (ts[1] - ts[0])
            } else if i == n - 1 {
                0.5 * (ts[n - 1] - ts[n - 2])
            } else {
                0.5 * (ts[i + 1] - ts[i - 1])
            };
            dt.max(1.0)
        })
        .collect();

    // Check every feasible vertex defined by two tight points (i, j).
    let tol = 1e-6;
    let mut best: Option<(f64, f64, f64)> = None;

    let consider = |best: &mut Option<(f64, f64, f64)>, cp: f64, w: f64| {
        if !(cp.is_finite() && w.is_finite()) || cp <= 1.0 || w <= 100.0 {
            return;
        }
        // Verify envelope feasibility: P_model(t_i) >= P_obs(t_i) - tol for every point.
        let mut excess_j = 0.0;
        for i in 0..n {
            let pred = cp + w * us[i];
            if pred + tol < ps[i] {
                return;
            }
            excess_j += dts[i] * (pred - ps[i]).max(0.0);
        }
        if best.is_none_or(|b| excess_j < b.2) {
            *best = Some((cp, w, excess_j));
        }
    };

    for i in 0..n {
        for j in (i + 1)..n {
            let du = us[i] - us[j];
            if du.abs() < 1e-12 {
                continue;
            }
            let w = (ps[i] - ps[j]) / du;
            let cp = ps[i] - w * us[i];
            consider(&mut best, cp, w);
        }
    }

    // Safety boundary vertex if MMP points are completely flat across durations:
    // keep a minimal positive W' and lift CP to envelope all points.
    if best.is_none() {
        let min_w = 1000.0;
        let cp = (0..n)
            .map(|i| ps[i] - min_w * us[i])
            .fold(1.0_f64, f64::max);
        consider(&mut best, cp, min_w);
    }

    best
}

/// Exact 3-parameter Morton upper-envelope fit: sweeps `τ = W′ / (Pmax − CP)` over
/// `[1.0, 120.0]` s and finds the tightest upper envelope `P_model(t) >= P_obs(t)` for
/// all non-excluded efforts by minimising excess energy `∫ (P_model − P_obs) dt`.
fn morton_envelope(efforts: &[&Effort]) -> Option<(f64, f64, f64)> {
    let max_p = efforts.iter().map(|e| e.power).fold(0.0_f64, f64::max);
    let min_t = efforts
        .iter()
        .map(|e| e.duration_s)
        .fold(f64::INFINITY, f64::min);
    let max_t = efforts.iter().map(|e| e.duration_s).fold(0.0_f64, f64::max);
    let has_short = min_t <= 60.0;
    let span_s = (max_t - min_t).max(60.0);

    // When no short sprint efforts (<= 60 s) are included, cap Pmax at a physiologically
    // plausible ceiling and add a gentle prior around typical tau (~18 s) so Pmax doesn't
    // run off to infinity.
    let pmax_cap = (max_p * 4.0).max(2500.0);
    let eval_tau = |tau: f64| -> Option<(f64, f64, f64)> {
        let (cp, w, excess_j) = solve_linear_envelope(efforts, tau)?;
        let pmax = cp + w / tau;
        if pmax > pmax_cap || pmax <= cp + 10.0 {
            return None;
        }
        let reg = if has_short {
            0.0
        } else {
            // Mild tie-breaker (~0.5 W average excess equivalent) toward typical tau ≈ 18 s
            // when no short sprint effort constrains Pmax.
            0.5 * span_s * (tau.ln() - 18.0_f64.ln()).powi(2)
        };
        Some((cp, w, excess_j + reg))
    };

    let lo_ln = 1.0_f64.ln();
    let hi_ln = 120.0_f64.ln();
    let steps = 160usize;
    let mut best_tau: Option<f64> = None;
    let mut best_cost = f64::INFINITY;
    let mut best_pair = (0.0, 0.0);

    for i in 0..=steps {
        let lnt = lo_ln + (hi_ln - lo_ln) * (i as f64 / steps as f64);
        let tau = lnt.exp();
        if let Some((cp, w, cost)) = eval_tau(tau) {
            if cost < best_cost {
                best_cost = cost;
                best_tau = Some(tau);
                best_pair = (cp, w);
            }
        }
    }

    let tau0 = best_tau?;
    let mut a = (tau0.ln() - 0.12).max(lo_ln);
    let mut b = (tau0.ln() + 0.12).min(hi_ln);
    let phi = 0.618_033_988_749_895;

    for _ in 0..28 {
        let c = b - phi * (b - a);
        let d = a + phi * (b - a);
        let fc = eval_tau(c.exp()).map_or(f64::INFINITY, |x| x.2);
        let fd = eval_tau(d.exp()).map_or(f64::INFINITY, |x| x.2);
        if fc < fd {
            b = d;
        } else {
            a = c;
        }
    }

    let refined_tau = (0.5 * (a + b)).exp();
    if let Some((cp, w, cost)) = eval_tau(refined_tau) {
        if cost <= best_cost {
            return Some((cp, w, cp + w / refined_tau));
        }
    }
    Some((best_pair.0, best_pair.1, best_pair.0 + best_pair.1 / tau0))
}

/// Extended CP (`eCP` / OmniPD exponential-anaerobic + aerobic drift) fitter.
///
/// `P(t) = CP + W′·(1 − exp(−t/τ))/t − A·ln(max(1, t/1800))`, where `τ = W′/(Pmax − CP)`.
///
/// - When `robust_envelope` is `true` (MMP curve mode): uses an **outlier-resistant
///   soft upper envelope** with a steep redescending penalty for under-predictions
///   (slope 15× near zero, bounded influence beyond ~6% relative deficit) so real peak
///   efforts anchor the upper hull while isolated power-meter spikes or mismatched
///   multi-year anomalies cannot distort `CP` or `W′`.
/// - When `robust_envelope` is `false` (explicit test intervals): uses weighted
///   relative least squares.
fn ecp_fit(efforts: &[&Effort], robust_envelope: bool) -> Option<(f64, f64, f64, Option<f64>)> {
    let n = efforts.len();
    if n < 3 {
        return None;
    }
    let mut sorted: Vec<&Effort> = efforts.to_vec();
    sorted.sort_by(|a, b| a.duration_s.total_cmp(&b.duration_s));

    let ts: Vec<f64> = sorted.iter().map(|e| e.duration_s).collect();
    let ps: Vec<f64> = sorted.iter().map(|e| e.power).collect();
    let max_p = ps.iter().copied().fold(0.0_f64, f64::max);
    let has_long = ts.iter().any(|&t| t > ECP_DECAY_ONSET_S);
    let has_short = ts.iter().any(|&t| t <= 60.0);

    // Hybrid time weights: 80% linear time (trapezoidal dt -> protects endurance CP)
    // + 20% log-time (keeps short-duration sprint/anaerobic shape responsive).
    let dts: Vec<f64> = (0..n)
        .map(|i| {
            let dt = if i == 0 {
                0.5 * (ts[1] - ts[0])
            } else if i == n - 1 {
                0.5 * (ts[n - 1] - ts[n - 2])
            } else {
                0.5 * (ts[i + 1] - ts[i - 1])
            };
            dt.max(1.0)
        })
        .collect();
    let total_dt: f64 = dts.iter().sum::<f64>().max(1.0);

    let lnts: Vec<f64> = ts.iter().map(|t| t.ln()).collect();
    let dlnts: Vec<f64> = (0..n)
        .map(|i| {
            let d = if i == 0 {
                0.5 * (lnts[1] - lnts[0])
            } else if i == n - 1 {
                0.5 * (lnts[n - 1] - lnts[n - 2])
            } else {
                0.5 * (lnts[i + 1] - lnts[i - 1])
            };
            d.max(0.05)
        })
        .collect();
    let total_dlnt: f64 = dlnts.iter().sum::<f64>().max(1e-6);

    let weights: Vec<f64> = (0..n)
        .map(|i| 0.80 * (dts[i] / total_dt) + 0.20 * (dlnts[i] / total_dlnt))
        .collect();

    let pmax_cap = (max_p * 3.5).max(3000.0);

    let eval = |x: &[f64; 4]| -> f64 {
        let [cp, w, log_tau, a_raw] = *x;
        let tau = log_tau.exp();
        let a = if has_long { a_raw } else { 0.0 };
        if !(cp.is_finite() && w.is_finite() && tau.is_finite() && a.is_finite()) {
            return 1e9;
        }
        if cp < 10.0 || cp > max_p * 1.15 || w < 200.0 || w > 80_000.0 {
            return 1e9;
        }
        if !(2.0..=120.0).contains(&tau) || a < 0.0 || a > cp * 0.35 {
            return 1e9;
        }
        let pmax = cp + w / tau;
        if pmax > pmax_cap || pmax <= cp + 5.0 {
            return 1e9;
        }
        let mut loss = 0.0;
        for i in 0..n {
            let t = ts[i];
            let p = ps[i];
            let decay = if t > ECP_DECAY_ONSET_S {
                a * (t / ECP_DECAY_ONSET_S).ln()
            } else {
                0.0
            };
            let pred = cp + w * (1.0 - (-t / tau).exp()) / t - decay;
            let r = pred - p;
            if robust_envelope {
                if r >= 0.0 {
                    loss += weights[i] * (r / p);
                } else {
                    let u = -r / p;
                    let delta = 0.06;
                    loss += 15.0 * weights[i] * (delta * u) / (delta + u);
                }
            } else {
                loss += weights[i] * (r / p).powi(2);
            }
        }
        if !has_short {
            loss += 0.005 * (tau.ln() - 22.0_f64.ln()).powi(2);
        }
        loss
    };

    // Multi-start coarse grid -> polish top 4 seeds with Nelder–Mead simplex.
    let p_anchor = sorted
        .iter()
        .find(|e| e.duration_s >= 1200.0)
        .unwrap_or(&sorted[n - 1])
        .power;
    let mut seeds: Vec<([f64; 4], f64)> = Vec::new();
    for &tau in &[10.0_f64, 22.0, 45.0] {
        for &w in &[12_000.0, 22_000.0, 35_000.0] {
            for &cp_frac in &[0.85, 0.96] {
                let x = [
                    (p_anchor * cp_frac).max(30.0),
                    w,
                    tau.ln(),
                    if has_long { 15.0 } else { 0.0 },
                ];
                let f = eval(&x);
                seeds.push((x, f));
            }
        }
    }
    seeds.sort_by(|a, b| a.1.total_cmp(&b.1));

    let mut best: Option<([f64; 4], f64)> = None;
    for (seed, _) in seeds.into_iter().take(4) {
        let scales = [
            seed[0] * 0.12,
            seed[1] * 0.25,
            0.40,
            if has_long { 10.0 } else { 0.01 },
        ];
        let cand = nelder_mead_4d(&eval, seed, scales, 500);
        if best.is_none_or(|b| cand.1 < b.1) {
            best = Some(cand);
        }
    }
    let (x1, _) = best?;
    let polish_scales = [
        x1[0] * 0.04,
        x1[1] * 0.08,
        0.15,
        if has_long { 4.0 } else { 0.001 },
    ];
    let (x, cost) = nelder_mead_4d(&eval, x1, polish_scales, 400);
    if cost >= 1e8 {
        return None;
    }
    let cp = x[0];
    let w = x[1];
    let tau = x[2].exp();
    let pmax = cp + w / tau;
    let decay = if has_long { Some(x[3].max(0.0)) } else { None };
    Some((cp, w, pmax, decay))
}

fn nelder_mead_4d(
    f: &impl Fn(&[f64; 4]) -> f64,
    x0: [f64; 4],
    scales: [f64; 4],
    max_iter: usize,
) -> ([f64; 4], f64) {
    let mut simplex: [([f64; 4], f64); 5] = [([0.0; 4], 0.0); 5];
    simplex[0] = (x0, f(&x0));
    for i in 0..4 {
        let mut xi = x0;
        xi[i] += scales[i];
        simplex[i + 1] = (xi, f(&xi));
    }
    for _ in 0..max_iter {
        simplex.sort_by(|a, b| a.1.total_cmp(&b.1));
        if simplex[4].1 - simplex[0].1 < 1e-10 {
            break;
        }
        let mut c = [0.0; 4];
        for s in &simplex[..4] {
            for j in 0..4 {
                c[j] += s.0[j] * 0.25;
            }
        }
        let worst = simplex[4];
        let mut xr = [0.0; 4];
        for j in 0..4 {
            xr[j] = c[j] + (c[j] - worst.0[j]);
        }
        let fr = f(&xr);
        if fr < simplex[0].1 {
            let mut xe = [0.0; 4];
            for j in 0..4 {
                xe[j] = c[j] + 2.0 * (xr[j] - c[j]);
            }
            let fe = f(&xe);
            simplex[4] = if fe < fr { (xe, fe) } else { (xr, fr) };
        } else if fr < simplex[3].1 {
            simplex[4] = (xr, fr);
        } else {
            let mut xc = [0.0; 4];
            for j in 0..4 {
                xc[j] = c[j] + 0.5 * (worst.0[j] - c[j]);
            }
            let fc = f(&xc);
            if fc < worst.1 {
                simplex[4] = (xc, fc);
            } else {
                let best_x = simplex[0].0;
                for s in &mut simplex[1..] {
                    for j in 0..4 {
                        s.0[j] = best_x[j] + 0.5 * (s.0[j] - best_x[j]);
                    }
                    s.1 = f(&s.0);
                }
            }
        }
    }
    simplex.sort_by(|a, b| a.1.total_cmp(&b.1));
    simplex[0]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn efforts(f: impl Fn(f64) -> f64, durations: &[f64], noise: &[f64]) -> Vec<Effort> {
        durations
            .iter()
            .zip(noise.iter().cycle())
            .map(|(t, n)| Effort {
                key: format!("curve:{t}"),
                duration_s: *t,
                power: f(*t) + n,
                activity_id: None,
                date: None,
                excluded: false,
            })
            .collect()
    }

    const DURATIONS: &[f64] = &[180.0, 300.0, 480.0, 720.0, 1200.0];
    const NOISE: &[f64] = &[2.0, -3.0, 1.5, -1.0, 2.5];

    #[test]
    fn two_param_recovers_known_values() {
        let e = efforts(|t| 280.0 + 20_000.0 / t, DURATIONS, NOISE);
        let f = fit(&e, CpModel::TwoParam).unwrap();
        assert!((f.cp - 280.0).abs() < 5.0, "cp {}", f.cp);
        assert!((f.w_prime - 20_000.0).abs() < 1500.0, "w' {}", f.w_prime);
        assert!(f.r2 > 0.95 && f.see < 5.0);
        assert!(f.warnings.is_empty());
    }

    #[test]
    fn three_param_recovers_known_values() {
        let truth = |t: f64| CpModel::ThreeParam.predict(280.0, 20_000.0, Some(1000.0), t);
        let e = efforts(
            truth,
            &[10.0, 30.0, 60.0, 180.0, 300.0, 720.0, 1200.0],
            &[0.5, -0.5, 0.3, -0.2, 0.4, -0.3, 0.2],
        );
        let f = fit(&e, CpModel::ThreeParam).unwrap();
        assert!((f.cp - 280.0).abs() < 3.0, "cp {}", f.cp);
        assert!((f.w_prime - 20_000.0).abs() < 1500.0, "w' {}", f.w_prime);
        assert!(
            (f.pmax.unwrap() - 1000.0).abs() < 100.0,
            "pmax {:?}",
            f.pmax
        );
    }

    #[test]
    fn envelope_never_dips_below_observations_and_ignores_submax_dips() {
        // Real-world MMP curve: peak sprint (15s), peak 4-min, peak 20-min,
        // while intermediate durations (8m, 10m, 12m, 15m, 30m, 40m) are sub-maximal!
        let truth = |t: f64| CpModel::ThreeParam.predict(285.0, 22_000.0, Some(1050.0), t);
        let raw = vec![
            (5.0, truth(5.0)),
            (15.0, truth(15.0)),
            (60.0, truth(60.0) - 45.0),     // sub-max
            (120.0, truth(120.0) - 35.0),   // sub-max
            (240.0, truth(240.0)),          // peak 4 min
            (360.0, truth(360.0) - 25.0),   // sub-max
            (480.0, truth(480.0) - 30.0),   // sub-max
            (600.0, truth(600.0) - 28.0),   // sub-max
            (900.0, truth(900.0) - 20.0),   // sub-max
            (1200.0, truth(1200.0)),        // peak 20 min
            (1800.0, truth(1800.0) - 18.0), // sub-max
            (2400.0, truth(2400.0) - 22.0), // sub-max
        ];
        let effs: Vec<Effort> = raw
            .into_iter()
            .map(|(t, p)| Effort {
                key: format!("curve:{t}"),
                duration_s: t,
                power: p,
                activity_id: None,
                date: None,
                excluded: false,
            })
            .collect();

        // 3-parameter envelope recovers true CP/W'/Pmax tightly and NEVER dips below any observation!
        let f3 = fit_envelope(&effs, CpModel::ThreeParam).unwrap();
        for e in &effs {
            let pred = CpModel::ThreeParam.predict(f3.cp, f3.w_prime, f3.pmax, e.duration_s);
            assert!(
                pred + 1e-4 >= e.power,
                "3-param envelope dipped below observation at {}s: pred={pred:.2}, obs={:.2}",
                e.duration_s,
                e.power
            );
        }
        assert!((f3.cp - 285.0).abs() < 6.0, "cp = {}", f3.cp);
        assert!(
            (f3.w_prime - 22_000.0).abs() < 2500.0,
            "w' = {}",
            f3.w_prime
        );
        assert!(
            (f3.pmax.unwrap() - 1050.0).abs() < 120.0,
            "pmax = {:?}",
            f3.pmax
        );

        // 3-parameter envelope ALSO works smoothly when window starts at 2 min (120 s) without sprints!
        let no_sprint: Vec<Effort> = effs
            .iter()
            .filter(|e| e.duration_s >= 120.0)
            .cloned()
            .collect();
        let f3_ns = fit_envelope(&no_sprint, CpModel::ThreeParam).unwrap();
        for e in &no_sprint {
            let pred =
                CpModel::ThreeParam.predict(f3_ns.cp, f3_ns.w_prime, f3_ns.pmax, e.duration_s);
            assert!(pred + 1e-4 >= e.power);
        }
        assert!(f3_ns.warnings.iter().any(|w| w.contains("60 s")));

        // 2-parameter envelope on [120s..2400s] also never dips below observations!
        let f2 = fit_envelope(&no_sprint, CpModel::TwoParam).unwrap();
        for e in &no_sprint {
            let pred = CpModel::TwoParam.predict(f2.cp, f2.w_prime, None, e.duration_s);
            assert!(pred + 1e-4 >= e.power);
        }
    }

    #[test]
    fn envelope_tracks_drop_past_five_minutes_without_plateauing() {
        // Real cyclist profile with dense sprint points and a sharp drop after 5 min:
        // 5 min = 350 W, 10 min = 280 W, 20 min = 265 W.
        // An unweighted Watt-excess solver lifts CP above 20-min power (~283 W) and
        // plateaus at 5 min; integrating excess energy over linear time (dt) must
        // track the drop through 20 min while staying >= every observation.
        let raw = [
            (5.0, 1020.0),
            (10.0, 920.0),
            (15.0, 840.0),
            (30.0, 670.0),
            (45.0, 550.0),
            (60.0, 480.0),
            (120.0, 400.0),
            (180.0, 380.0),
            (240.0, 365.0),
            (300.0, 350.0),
            (360.0, 305.0),
            (480.0, 290.0),
            (600.0, 280.0),
            (720.0, 275.0),
            (900.0, 270.0),
            (1200.0, 265.0),
        ];
        let effs: Vec<Effort> = raw
            .into_iter()
            .map(|(t, p)| Effort {
                key: format!("curve:{t}"),
                duration_s: t,
                power: p,
                activity_id: None,
                date: None,
                excluded: false,
            })
            .collect();

        let f3 = fit_envelope(&effs, CpModel::ThreeParam).unwrap();
        for e in &effs {
            let pred = CpModel::ThreeParam.predict(f3.cp, f3.w_prime, f3.pmax, e.duration_s);
            assert!(
                pred + 1e-4 >= e.power,
                "dipped below obs at {}s: pred={pred:.2}, obs={:.2}",
                e.duration_s,
                e.power
            );
        }
        // CP must sit below 20-min power (265 W) and closely track the 20-min tail.
        assert!(f3.cp < 260.0, "CP plateaued too high: {:.1} W", f3.cp);
        let p20 = CpModel::ThreeParam.predict(f3.cp, f3.w_prime, f3.pmax, 1200.0);
        assert!(
            (p20 - 265.0).abs() < 5.0,
            "20-min prediction failed to track drop: {p20:.1} W vs 265 W"
        );
    }

    #[test]
    fn extended_cp_recovers_truth_and_resists_multi_year_spikes() {
        let truth = |t: f64| {
            CpModel::Extended.predict_with_decay(270.0, 20_000.0, Some(1100.0), Some(25.0), t)
        };
        let durs = [
            1.0, 5.0, 10.0, 15.0, 30.0, 45.0, 60.0, 120.0, 180.0, 240.0, 300.0, 360.0, 480.0,
            600.0, 720.0, 900.0, 1200.0, 1800.0, 2400.0, 3600.0,
        ];
        let clean = efforts(truth, &durs, &[0.0]);
        let f_clean = fit_envelope(&clean, CpModel::Extended).unwrap();
        assert!((f_clean.cp - 270.0).abs() < 1.5, "cp={}", f_clean.cp);
        assert!(
            (f_clean.w_prime - 20_000.0).abs() < 400.0,
            "w'={}",
            f_clean.w_prime
        );
        assert!(
            (f_clean.pmax.unwrap() - 1100.0).abs() < 20.0,
            "pmax={:?}",
            f_clean.pmax
        );
        assert!(
            (f_clean.aerobic_decay.unwrap() - 25.0).abs() < 2.0,
            "decay={:?}",
            f_clean.aerobic_decay
        );

        // Inject two +80 W miscalibrated-trainer spikes at 3m and 4m (multi-year anomaly):
        // outlier-resistant eCP envelope must stay close to true CP/W'/Pmax and flag them.
        let mut spiked = clean.clone();
        for e in &mut spiked {
            if (e.duration_s - 180.0).abs() < 1.0 || (e.duration_s - 240.0).abs() < 1.0 {
                e.power += 80.0;
            }
        }
        let f_spiked = fit_envelope(&spiked, CpModel::Extended).unwrap();
        assert!(
            (f_spiked.cp - 270.0).abs() < 5.0,
            "spiked cp drifted too far: {}",
            f_spiked.cp
        );
        assert!(
            (f_spiked.w_prime - 20_000.0).abs() < 1500.0,
            "spiked w' drifted too far: {}",
            f_spiked.w_prime
        );
        assert!(
            f_spiked
                .warnings
                .iter()
                .any(|w| w.contains("suspected spike")),
            "expected outlier warning, got {:?}",
            f_spiked.warnings
        );
    }

    #[test]
    fn warns_and_excludes() {
        let mut e = efforts(|t| 300.0 + 15_000.0 / t, &[120.0, 240.0, 360.0], &[0.0]);
        let f = fit(&e, CpModel::TwoParam).unwrap();
        assert!(f.warnings.iter().any(|w| w.contains("12 minutes")));
        e[0].excluded = true;
        e[1].excluded = true;
        assert_eq!(fit(&e, CpModel::TwoParam), Err(CpError::TooFewEfforts(2)));
    }
}
