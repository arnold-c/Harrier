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

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum CpModel {
    TwoParam,
    ThreeParam,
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

impl CpModel {
    pub fn predict(self, cp: f64, w_prime: f64, pmax: Option<f64>, t: f64) -> f64 {
        match (self, pmax) {
            (CpModel::ThreeParam, Some(pmax)) if pmax > cp => {
                cp + w_prime / (t + w_prime / (pmax - cp))
            }
            _ => cp + w_prime / t,
        }
    }
}

/// Fits CP by least squares (best for explicit maximal test intervals with
/// two-sided measurement noise).
pub fn fit(efforts: &[Effort], model: CpModel) -> Result<CpFit, CpError> {
    let used = usable_efforts(efforts, model)?;
    let (cp, w_prime, pmax, cp_se, w_prime_se) = match model {
        CpModel::TwoParam => {
            let (cp, w, cp_se, w_se) = linear(&used);
            (cp, w, None, Some(cp_se), Some(w_se))
        }
        CpModel::ThreeParam => {
            let (cp, w, pmax) = morton_least_squares(&used).ok_or(CpError::Implausible)?;
            (cp, w, Some(pmax), None, None)
        }
    };
    build_fit(efforts, &used, model, cp, w_prime, pmax, cp_se, w_prime_se)
}

/// Fits CP as a tight upper envelope over a mean-max curve: `P_model(t) >= P_obs(t)`
/// for every non-excluded effort, minimising the excess above the observed curve.
///
/// Matches GoldenCheetah's MMP envelope fitting so sub-maximal intermediate
/// durations never drag the curve below actual best efforts.
pub fn fit_envelope(efforts: &[Effort], model: CpModel) -> Result<CpFit, CpError> {
    let used = usable_efforts(efforts, model)?;
    let (cp, w_prime, pmax) = match model {
        CpModel::TwoParam => {
            let (cp, w, _) = solve_linear_envelope(&used, 0.0).ok_or(CpError::Implausible)?;
            (cp, w, None)
        }
        CpModel::ThreeParam => {
            let (cp, w, pmax) = morton_envelope(&used).ok_or(CpError::Implausible)?;
            (cp, w, Some(pmax))
        }
    };
    build_fit(efforts, &used, model, cp, w_prime, pmax, None, None)
}

fn usable_efforts(efforts: &[Effort], model: CpModel) -> Result<Vec<&Effort>, CpError> {
    let used: Vec<&Effort> = efforts
        .iter()
        .filter(|e| !e.excluded && e.duration_s > 0.0 && e.power > 0.0)
        .collect();
    let min = if model == CpModel::ThreeParam { 3 } else { 2 };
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
    cp_se: Option<f64>,
    w_prime_se: Option<f64>,
) -> Result<CpFit, CpError> {
    if !(cp.is_finite() && w_prime.is_finite())
        || cp <= 0.0
        || w_prime <= 0.0
        || pmax.is_some_and(|pm| !pm.is_finite() || pm <= cp)
    {
        return Err(CpError::Implausible);
    }

    let predicted: Vec<f64> = used
        .iter()
        .map(|e| model.predict(cp, w_prime, pmax, e.duration_s))
        .collect();
    let mean = used.iter().map(|e| e.power).sum::<f64>() / used.len() as f64;
    let ss_res: f64 = used
        .iter()
        .zip(&predicted)
        .map(|(e, p)| (e.power - p).powi(2))
        .sum();
    let ss_tot: f64 = used.iter().map(|e| (e.power - mean).powi(2)).sum();
    let params = if pmax.is_some() { 3 } else { 2 };
    let dof = (used.len() as f64 - params as f64).max(1.0);

    let mut warnings = Vec::new();
    if used.len() < 3 {
        warnings
            .push("Fewer than three efforts: the fit is exact and cannot show its error.".into());
    }
    if !used.iter().any(|e| e.duration_s >= LONG_EFFORT_S) {
        warnings.push("No effort of 12 minutes or longer: CP is likely too high.".into());
    }
    if model == CpModel::ThreeParam && !used.iter().any(|e| e.duration_s <= 60.0) {
        warnings.push(
            "No short effort (≤ 60 s): Pmax is weakly constrained; lower the window minimum to include sprints."
                .into(),
        );
    }
    let curve = (0..=80)
        .map(|i| 10f64.powf(i as f64 * 3.5563 / 80.0))
        .map(|t| (t, model.predict(cp, w_prime, pmax, t)))
        .collect();

    Ok(CpFit {
        model,
        cp,
        w_prime,
        pmax,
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
    let max_t = efforts
        .iter()
        .map(|e| e.duration_s)
        .fold(0.0_f64, f64::max);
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
        assert!((f3.w_prime - 22_000.0).abs() < 2500.0, "w' = {}", f3.w_prime);
        assert!((f3.pmax.unwrap() - 1050.0).abs() < 120.0, "pmax = {:?}", f3.pmax);

        // 3-parameter envelope ALSO works smoothly when window starts at 2 min (120 s) without sprints!
        let no_sprint: Vec<Effort> = effs
            .iter()
            .filter(|e| e.duration_s >= 120.0)
            .cloned()
            .collect();
        let f3_ns = fit_envelope(&no_sprint, CpModel::ThreeParam).unwrap();
        for e in &no_sprint {
            let pred = CpModel::ThreeParam.predict(f3_ns.cp, f3_ns.w_prime, f3_ns.pmax, e.duration_s);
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
    fn warns_and_excludes() {
        let mut e = efforts(|t| 300.0 + 15_000.0 / t, &[120.0, 240.0, 360.0], &[0.0]);
        let f = fit(&e, CpModel::TwoParam).unwrap();
        assert!(f.warnings.iter().any(|w| w.contains("12 minutes")));
        e[0].excluded = true;
        e[1].excluded = true;
        assert_eq!(fit(&e, CpModel::TwoParam), Err(CpError::TooFewEfforts(2)));
    }
}
