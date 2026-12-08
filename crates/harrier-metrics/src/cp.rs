//! Critical power fitting.
//!
//! The 2-parameter model `P(t) = CP + W′/t` is fitted in its linear work form
//! `W(t) = CP·t + W′`. The 3-parameter model (Morton 1996)
//! `P(t) = CP + W′ / (t + W′/(Pmax − CP))` is fitted by Levenberg–Marquardt,
//! started from the 2-parameter fit.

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

pub fn fit(efforts: &[Effort], model: CpModel) -> Result<CpFit, CpError> {
    let used: Vec<&Effort> = efforts
        .iter()
        .filter(|e| !e.excluded && e.duration_s > 0.0 && e.power > 0.0)
        .collect();
    let min = if model == CpModel::ThreeParam { 3 } else { 2 };
    if used.len() < min {
        return Err(CpError::TooFewEfforts(min));
    }
    let (cp, w_prime, cp_se, w_prime_se) = linear(&used);
    let (cp, w_prime, pmax, cp_se, w_prime_se) = match model {
        CpModel::TwoParam => (cp, w_prime, None, Some(cp_se), Some(w_prime_se)),
        CpModel::ThreeParam => {
            let (cp, w, p) = morton(&used, cp, w_prime);
            (cp, w, Some(p), None, None)
        }
    };
    if !(cp.is_finite() && w_prime.is_finite()) || cp <= 0.0 || w_prime <= 0.0 {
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
    let curve = (0..=60)
        .map(|i| 10f64.powf(i as f64 * 3.556 / 60.0))
        .map(|t| (t, model.predict(cp, w_prime, pmax, t)))
        .collect();

    Ok(CpFit {
        model,
        cp,
        w_prime,
        pmax,
        r2: if ss_tot > 0.0 {
            1.0 - ss_res / ss_tot
        } else {
            1.0
        },
        see: (ss_res / dof).sqrt(),
        cp_se,
        w_prime_se,
        efforts: efforts.to_vec(),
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

/// Levenberg–Marquardt on (CP, W′, Pmax) for the Morton model.
fn morton(efforts: &[&Effort], cp0: f64, w0: f64) -> (f64, f64, f64) {
    let max_p = efforts.iter().map(|e| e.power).fold(0.0, f64::max);
    let mut p = [cp0, w0, (max_p * 1.5).max(cp0 * 2.0)];
    let resid = |p: &[f64; 3]| -> Vec<f64> {
        efforts
            .iter()
            .map(|e| e.power - CpModel::ThreeParam.predict(p[0], p[1], Some(p[2]), e.duration_s))
            .collect()
    };
    let cost = |r: &[f64]| r.iter().map(|x| x * x).sum::<f64>();
    let mut lambda = 1e-3;
    let mut r = resid(&p);
    for _ in 0..500 {
        // Numeric Jacobian of the residuals.
        let mut jac = vec![[0.0; 3]; efforts.len()];
        for k in 0..3 {
            let h = (p[k].abs() * 1e-6).max(1e-6);
            let mut q = p;
            q[k] += h;
            let rq = resid(&q);
            for i in 0..efforts.len() {
                jac[i][k] = (rq[i] - r[i]) / h;
            }
        }
        // Normal equations (JᵀJ + λ diag) δ = −Jᵀr.
        let mut a = [[0.0; 3]; 3];
        let mut g = [0.0; 3];
        for i in 0..efforts.len() {
            for x in 0..3 {
                g[x] -= jac[i][x] * r[i];
                for y in 0..3 {
                    a[x][y] += jac[i][x] * jac[i][y];
                }
            }
        }
        for x in 0..3 {
            a[x][x] *= 1.0 + lambda;
        }
        let Some(delta) = solve3(a, g) else { break };
        let mut next = [p[0] + delta[0], p[1] + delta[1], p[2] + delta[2]];
        next[2] = next[2].max(next[0] + 1.0);
        let rn = resid(&next);
        if cost(&rn) < cost(&r) {
            let done = delta
                .iter()
                .zip(&p)
                .all(|(d, v)| d.abs() <= 1e-9 * v.abs().max(1.0));
            p = next;
            r = rn;
            lambda = (lambda / 10.0).max(1e-12);
            if done {
                break;
            }
        } else {
            lambda *= 10.0;
            if lambda > 1e12 {
                break;
            }
        }
    }
    (p[0], p[1], p[2])
}

fn solve3(a: [[f64; 3]; 3], b: [f64; 3]) -> Option<[f64; 3]> {
    let det = |m: [[f64; 3]; 3]| {
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
            - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    };
    let d = det(a);
    if d.abs() < 1e-300 {
        return None;
    }
    let mut out = [0.0; 3];
    for (k, o) in out.iter_mut().enumerate() {
        let mut m = a;
        for row in 0..3 {
            m[row][k] = b[row];
        }
        *o = det(m) / d;
    }
    Some(out)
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
    fn warns_and_excludes() {
        let mut e = efforts(|t| 300.0 + 15_000.0 / t, &[120.0, 240.0, 360.0], &[0.0]);
        let f = fit(&e, CpModel::TwoParam).unwrap();
        assert!(f.warnings.iter().any(|w| w.contains("12 minutes")));
        e[0].excluded = true;
        e[1].excluded = true;
        assert_eq!(fit(&e, CpModel::TwoParam), Err(CpError::TooFewEfforts(2)));
    }
}
