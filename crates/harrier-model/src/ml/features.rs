//! Rich session feature extraction for ML forecast models (Elastic Net, GBDT, ONNX).

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::library::LoadVector;
use crate::load::SessionInput;

pub const FEATURE_VERSION: u32 = 1;

/// Rich session summary vector stored in `session_features`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct SessionFeatures {
    pub version: u32,
    pub date: NaiveDate,
    /// Multi-window lagged averages (3, 7, 14, 28, 42 days) across the 6 load channels (30 values).
    pub lagged_loads: Vec<f64>,
    /// Mean-max power points at 5s, 60s, 300s, 720s, 1200s (0 if unavailable).
    pub mean_max_5: [f64; 5],
    /// 5-zone power histogram fractions (Z1..Z5 relative to CP).
    pub power_hist_5: [f64; 5],
    /// 5-zone HR histogram fractions (Z1..Z5 relative to LTHR).
    pub hr_hist_5: [f64; 5],
    /// Steady-state HR-to-power slope (W per bpm) when both streams exist.
    pub hr_power_slope: f64,
    /// Aerobic decoupling (%) between first and second half of the session.
    pub aerobic_decoupling_pct: f64,
    /// Lowest W′ balance reached during the session (fraction of W′, 0..=1).
    pub min_w_prime_bal_frac: f64,
    /// Recovery & state context.
    pub hrv_ln_rmssd: Option<f64>,
    pub resting_hr: Option<f64>,
    pub sleep_h: Option<f64>,
    pub current_cp: f64,
    pub current_w_prime: f64,
    pub current_pmax: f64,
    /// High-intensity × total-volume interaction term (durability signal).
    pub severe_volume_interaction: f64,
}

impl SessionFeatures {
    /// Converts the structured summary into a fixed-length numeric feature vector for ML models.
    pub fn to_vec(&self) -> Vec<f64> {
        let mut v = Vec::with_capacity(55);
        v.extend_from_slice(&self.lagged_loads);
        v.extend_from_slice(&self.mean_max_5);
        v.extend_from_slice(&self.power_hist_5);
        v.extend_from_slice(&self.hr_hist_5);
        v.push(self.hr_power_slope);
        v.push(self.aerobic_decoupling_pct);
        v.push(self.min_w_prime_bal_frac);
        v.push(self.hrv_ln_rmssd.unwrap_or(0.0));
        v.push(self.resting_hr.unwrap_or(0.0));
        v.push(self.sleep_h.unwrap_or(0.0));
        v.push(self.current_cp);
        v.push(self.current_w_prime);
        v.push(self.current_pmax);
        v.push(self.severe_volume_interaction);
        v
    }
}

/// Extracts lagged load averages for `[3, 7, 14, 28, 42]` days plus durability interaction features
/// directly from a daily load sequence up to `day_idx`.
pub fn lagged_load_features(loads: &[LoadVector], day_idx: usize) -> Vec<f64> {
    const WINDOWS: [usize; 5] = [3, 7, 14, 28, 42];
    let mut feats = Vec::with_capacity(WINDOWS.len() * 6 + 4);
    let mut win_aero = [0.0; 5];
    let mut win_glyc = [0.0; 5];

    for (wi, &w) in WINDOWS.iter().enumerate() {
        let start = day_idx.saturating_sub(w.saturating_sub(1));
        let count = (day_idx - start + 1).max(1) as f64;
        let mut sum = [0.0; 6];
        for lv in &loads[start..=day_idx] {
            let arr = lv.as_array();
            for c in 0..6 {
                sum[c] += arr[c];
            }
        }
        win_aero[wi] = sum[0] / count;
        win_glyc[wi] = sum[1] / count;
        for c in 0..6 {
            feats.push(sum[c] / count);
        }
    }
    // Nonlinear domain features: acute-to-chronic ratio, recent ramp, and severe × volume durability term.
    let acr = if win_aero[4] > 1.0 {
        win_aero[1] / win_aero[4]
    } else {
        1.0
    };
    let ramp = win_aero[1] - win_aero[3];
    let durability_inter = win_aero[2] * win_glyc[2];
    let fatigue_sq = win_aero[1] * win_aero[1];
    feats.push(acr);
    feats.push(ramp);
    feats.push(durability_inter);
    feats.push(fatigue_sq);
    feats
}

/// Extracts full `SessionFeatures` for an activity on `day_idx` given the daily load history.
pub fn extract_session_features(
    session: &SessionInput,
    loads_history: &[LoadVector],
    day_idx: usize,
    hrv_ln_rmssd: Option<f64>,
    resting_hr: Option<f64>,
    sleep_h: Option<f64>,
) -> SessionFeatures {
    let th = session.thresholds;
    let cp = th.cp_w.max(1.0);
    let wp = th.w_prime_j.max(1000.0);

    let lagged = if loads_history.is_empty() {
        vec![0.0; 34]
    } else {
        lagged_load_features(loads_history, day_idx.min(loads_history.len() - 1))
    };

    let mut mean_max_5 = [0.0; 5];
    let mut power_hist_5 = [0.0; 5];
    let mut min_w_bal_frac = 1.0;

    if let Some(power) = &session.power_w {
        if !power.is_empty() {
            let durs = [5usize, 60, 300, 720, 1200];
            for (i, &w) in durs.iter().enumerate() {
                mean_max_5[i] = best_mean(power, w);
            }
            let mut counts = [0usize; 5];
            let mut w_bal = wp;
            let mut min_wb = wp;
            let mut valid = 0usize;
            for &p_raw in power {
                if !p_raw.is_finite() || p_raw < 0.0 {
                    continue;
                }
                let p = p_raw as f64;
                valid += 1;
                let frac = p / cp;
                let bin = if frac < 0.55 {
                    0
                } else if frac < 0.75 {
                    1
                } else if frac < 0.90 {
                    2
                } else if frac < 1.05 {
                    3
                } else {
                    4
                };
                counts[bin] += 1;

                // Skiba differential W' balance.
                if p > cp {
                    w_bal = (w_bal - (p - cp)).max(0.0);
                } else {
                    let tau_w = 546.0 * (-0.01 * (cp - p)).exp() + 316.0;
                    w_bal += (wp - w_bal) / tau_w.max(30.0);
                }
                if w_bal < min_wb {
                    min_wb = w_bal;
                }
            }
            if valid > 0 {
                for i in 0..5 {
                    power_hist_5[i] = counts[i] as f64 / valid as f64;
                }
            }
            min_w_bal_frac = (min_wb / wp).clamp(0.0, 1.0);
        }
    }

    let mut hr_hist_5 = [0.0; 5];
    if let Some(hr) = &session.hr_bpm {
        let lthr = th.lthr_bpm.max(80.0);
        let mut counts = [0usize; 5];
        let mut valid = 0usize;
        for &h_raw in hr {
            if !h_raw.is_finite() || h_raw <= 30.0 {
                continue;
            }
            valid += 1;
            let f = h_raw as f64 / lthr;
            let bin = if f < 0.81 {
                0
            } else if f < 0.89 {
                1
            } else if f < 0.94 {
                2
            } else if f < 1.00 {
                3
            } else {
                4
            };
            counts[bin] += 1;
        }
        if valid > 0 {
            for i in 0..5 {
                hr_hist_5[i] = counts[i] as f64 / valid as f64;
            }
        }
    }

    let (hr_power_slope, decoupling) = match (&session.power_w, &session.hr_bpm) {
        (Some(p), Some(h)) => compute_hr_power_metrics(p, h),
        _ => (0.0, 0.0),
    };

    let severe_volume_interaction = lagged.get(32).copied().unwrap_or(0.0);

    SessionFeatures {
        version: FEATURE_VERSION,
        date: session.date,
        lagged_loads: lagged,
        mean_max_5,
        power_hist_5,
        hr_hist_5,
        hr_power_slope,
        aerobic_decoupling_pct: decoupling,
        min_w_prime_bal_frac: min_w_bal_frac,
        hrv_ln_rmssd,
        resting_hr,
        sleep_h,
        current_cp: cp,
        current_w_prime: wp,
        current_pmax: th.pmax_w,
        severe_volume_interaction,
    }
}

fn best_mean(vals: &[f32], window: usize) -> f64 {
    if vals.len() < window || window == 0 {
        return 0.0;
    }
    let mut sum = 0.0f64;
    for &v in &vals[..window] {
        sum += if v.is_finite() {
            v.max(0.0) as f64
        } else {
            0.0
        };
    }
    let mut best = sum / window as f64;
    for i in window..vals.len() {
        let add = if vals[i].is_finite() {
            vals[i].max(0.0) as f64
        } else {
            0.0
        };
        let sub = if vals[i - window].is_finite() {
            vals[i - window].max(0.0) as f64
        } else {
            0.0
        };
        sum += add - sub;
        let avg = sum / window as f64;
        if avg > best {
            best = avg;
        }
    }
    best
}

fn compute_hr_power_metrics(power: &[f32], hr: &[f32]) -> (f64, f64) {
    let n = power.len().min(hr.len());
    if n < 60 {
        return (0.0, 0.0);
    }
    let mut pairs = Vec::new();
    for i in 0..n {
        let p = power[i] as f64;
        let h = hr[i] as f64;
        if p.is_finite() && h.is_finite() && p > 20.0 && h > 50.0 {
            pairs.push((h, p));
        }
    }
    if pairs.len() < 60 {
        return (0.0, 0.0);
    }
    let nf = pairs.len() as f64;
    let mh = pairs.iter().map(|&(h, _)| h).sum::<f64>() / nf;
    let mp = pairs.iter().map(|&(_, p)| p).sum::<f64>() / nf;
    let shh: f64 = pairs.iter().map(|&(h, _)| (h - mh).powi(2)).sum();
    let shp: f64 = pairs.iter().map(|&(h, p)| (h - mh) * (p - mp)).sum();
    let slope = if shh > 1.0 { shp / shh } else { 0.0 };

    // Aerobic decoupling: % drop in P/HR ratio from first half to second half.
    let mid = pairs.len() / 2;
    let ef1 = {
        let h1: f64 = pairs[..mid].iter().map(|&(h, _)| h).sum::<f64>() / mid as f64;
        let p1: f64 = pairs[..mid].iter().map(|&(_, p)| p).sum::<f64>() / mid as f64;
        p1 / h1.max(1.0)
    };
    let ef2 = {
        let c = (pairs.len() - mid) as f64;
        let h2: f64 = pairs[mid..].iter().map(|&(h, _)| h).sum::<f64>() / c;
        let p2: f64 = pairs[mid..].iter().map(|&(_, p)| p).sum::<f64>() / c;
        p2 / h2.max(1.0)
    };
    let decoupling = if ef1 > 1e-6 {
        ((ef1 - ef2) / ef1) * 100.0
    } else {
        0.0
    };
    (slope, decoupling)
}
