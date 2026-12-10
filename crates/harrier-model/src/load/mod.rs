//! Swappable load models: 3D impulse-response power split, HR TRIMP fallback,
//! strength load weighting, classic TSS baseline, and durability effort extraction.

use chrono::NaiveDate;
use harrier_core::Sport;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::library::LoadVector;

/// Thresholds in effect on a session's date for splitting power/pace/HR into load channels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
pub struct LoadThresholds {
    pub cp_w: f64,
    pub w_prime_j: f64,
    pub pmax_w: f64,
    pub lthr_bpm: f64,
    pub max_hr_bpm: f64,
    pub rest_hr_bpm: f64,
    pub threshold_speed_mps: f64,
}

impl Default for LoadThresholds {
    fn default() -> Self {
        Self {
            cp_w: 280.0,
            w_prime_j: 20_000.0,
            pmax_w: 1000.0,
            lthr_bpm: 170.0,
            max_hr_bpm: 192.0,
            rest_hr_bpm: 52.0,
            threshold_speed_mps: 4.1,
        }
    }
}

/// One strength set input for computing leg / upper-body strength load.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct StrengthSetInput {
    pub exercise: String,
    pub is_lower_body: bool,
    pub reps: u32,
    pub load_kg: f64,
    pub rpe: Option<f64>,
    pub rir: Option<f64>,
    pub warmup: bool,
}

/// Session data fed into a `LoadModel`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionInput {
    pub date: NaiveDate,
    pub sport: Sport,
    pub duration_s: f64,
    pub power_w: Option<Vec<f32>>,
    pub hr_bpm: Option<Vec<f32>>,
    pub speed_mps: Option<Vec<f32>>,
    pub rpe: Option<f64>,
    pub strength_sets: Vec<StrengthSetInput>,
    pub thresholds: LoadThresholds,
}

/// Swappable load model interface: transforms a completed session into a 6-channel load vector.
pub trait LoadModel: Send + Sync {
    fn name(&self) -> &'static str;
    fn compute_load(&self, session: &SessionInput) -> LoadVector;
}

/// 3D impulse-response load splitter (default).
///
/// For each second with power `P` above `CP`:
/// - `P_aero = min(P, CP)`
/// - `P_Pmax = (P - CP)^2 / (Pmax - CP)`
/// - `P_W'   = (P - CP) - P_Pmax`
///
/// Scaled so 1 hour at CP gives 100 aerobic units.
#[derive(Debug, Clone, Copy, Default)]
pub struct ThreeDimLoadModel;

impl ThreeDimLoadModel {
    /// Splits one 1 Hz power sample into `(P_aero, P_W', P_Pmax)` in watts.
    pub fn split_power_sample(power: f64, cp: f64, pmax: f64) -> (f64, f64, f64) {
        let p = power.max(0.0);
        let cp = cp.max(1.0);
        let pmax = pmax.max(cp + 50.0);
        if p <= cp {
            (p, 0.0, 0.0)
        } else {
            let above = p - cp;
            let p_pmax = ((above * above) / (pmax - cp)).min(above);
            let p_w_prime = (above - p_pmax).max(0.0);
            (cp, p_w_prime, p_pmax)
        }
    }
}

impl LoadModel for ThreeDimLoadModel {
    fn name(&self) -> &'static str {
        "3d_load_vector"
    }

    fn compute_load(&self, session: &SessionInput) -> LoadVector {
        let th = session.thresholds;
        let mut lv = LoadVector::zero();

        // 1. Strength sets contribute to leg_strength and upper_strength.
        if !session.strength_sets.is_empty() {
            let (leg, upper) = compute_strength_channels(&session.strength_sets);
            lv.leg_strength += leg;
            lv.upper_strength += upper;
        }

        // 2. Endurance load channels (power -> pace -> HR TRIMP -> sRPE fallback).
        if let Some(power) = &session.power_w {
            if !power.is_empty() && th.cp_w > 1.0 {
                let mut sum_aero = 0.0;
                let mut sum_wp = 0.0;
                let mut sum_pmax = 0.0;
                for &p in power {
                    if p.is_finite() && p >= 0.0 {
                        let (pa, pw, pm) = Self::split_power_sample(p as f64, th.cp_w, th.pmax_w);
                        sum_aero += pa;
                        sum_wp += pw;
                        sum_pmax += pm;
                    }
                }
                // Scale so 1 hour (3600 s) at CP gives 100 aerobic units.
                let norm = 100.0 / (th.cp_w * 3600.0);
                lv.aerobic += sum_aero * norm;
                lv.glycolytic += sum_wp * norm * 4.0;
                lv.neuromuscular += sum_pmax * norm * 8.0;
            }
        } else if session.sport == Sport::Run {
            if let Some(speed) = &session.speed_mps {
                if !speed.is_empty() && th.threshold_speed_mps > 0.5 {
                    let cs = th.threshold_speed_mps;
                    let smax = cs * 2.2;
                    let mut sum_aero = 0.0;
                    let mut sum_wp = 0.0;
                    let mut sum_pmax = 0.0;
                    for &v in speed {
                        if v.is_finite() && v > 0.5 {
                            let (va, vw, vm) = Self::split_power_sample(v as f64, cs, smax);
                            sum_aero += va;
                            sum_wp += vw;
                            sum_pmax += vm;
                        }
                    }
                    let norm = 100.0 / (cs * 3600.0);
                    lv.aerobic += sum_aero * norm;
                    lv.glycolytic += sum_wp * norm * 4.0;
                    lv.neuromuscular += sum_pmax * norm * 8.0;
                }
            } else if let Some(hr) = &session.hr_bpm {
                lv.aerobic += compute_hr_trimp(hr, th);
            }
        } else if let Some(hr) = &session.hr_bpm {
            if !hr.is_empty() {
                lv.aerobic += compute_hr_trimp(hr, th);
            }
        } else if session.sport != Sport::Strength && session.duration_s > 0.0 {
            // Minimal fallback when only duration + RPE exist.
            let rpe = session.rpe.unwrap_or(5.0).clamp(1.0, 10.0);
            lv.aerobic += (session.duration_s / 3600.0) * (rpe / 8.0).powi(2) * 85.0;
        }

        // 3. Internal load channel (session-RPE or HR TRIMP).
        if let Some(rpe) = session.rpe {
            lv.internal = (session.duration_s / 60.0) * rpe.clamp(0.0, 10.0) / 10.0;
        } else if let Some(hr) = &session.hr_bpm {
            lv.internal = compute_hr_trimp(hr, th);
        } else {
            lv.internal = lv.total_load();
        }

        lv
    }
}

/// Classic single-scalar TSS load model for A/B backtest comparison against 3D load.
#[derive(Debug, Clone, Copy, Default)]
pub struct ClassicTssLoadModel;

impl LoadModel for ClassicTssLoadModel {
    fn name(&self) -> &'static str {
        "classic_tss"
    }

    fn compute_load(&self, session: &SessionInput) -> LoadVector {
        let th = session.thresholds;
        let mut lv = LoadVector::zero();

        if !session.strength_sets.is_empty() {
            let (leg, upper) = compute_strength_channels(&session.strength_sets);
            lv.leg_strength = leg;
            lv.upper_strength = upper;
        }

        if let Some(power) = &session.power_w {
            if !power.is_empty() && th.cp_w > 1.0 {
                // Normalised power via 30s rolling average^4.
                let np = normalised_power(power);
                let if_val = np / th.cp_w;
                let tss = (power.len() as f64 * np * if_val) / (th.cp_w * 36.0);
                lv.aerobic = tss;
            }
        } else if let Some(hr) = &session.hr_bpm {
            lv.aerobic = compute_hr_trimp(hr, th);
        } else if session.sport != Sport::Strength && session.duration_s > 0.0 {
            let rpe = session.rpe.unwrap_or(5.0).clamp(1.0, 10.0);
            lv.aerobic = (session.duration_s / 3600.0) * (rpe / 8.0).powi(2) * 85.0;
        }

        lv.internal = session
            .rpe
            .map(|r| (session.duration_s / 60.0) * r.clamp(0.0, 10.0) / 10.0)
            .unwrap_or(lv.aerobic);
        lv
    }
}

fn compute_strength_channels(sets: &[StrengthSetInput]) -> (f64, f64) {
    let mut leg = 0.0;
    let mut upper = 0.0;
    for s in sets {
        if s.warmup || s.reps == 0 {
            continue;
        }
        let eff_rpe = s
            .rpe
            .or_else(|| s.rir.map(|rir| (10.0 - rir).clamp(1.0, 10.0)))
            .unwrap_or(7.5)
            .clamp(1.0, 10.0);
        // Weight volume by RPE proximity to failure, normalised so a solid ~10-set workout ≈ 40–60 units.
        let rpe_weight = ((eff_rpe - 4.0) / 6.0).clamp(0.2, 1.25);
        let tonnage = (s.load_kg.max(10.0) * s.reps as f64) / 100.0;
        let load = tonnage * rpe_weight * 1.2;
        if s.is_lower_body {
            leg += load;
        } else {
            upper += load;
        }
    }
    (leg, upper)
}

/// Banister-style exponential HR TRIMP scaled so 1 hour at LTHR gives ~100 units.
pub fn compute_hr_trimp(hr_bpm: &[f32], th: LoadThresholds) -> f64 {
    let span = (th.max_hr_bpm - th.rest_hr_bpm).max(30.0);
    let lthr_frac = ((th.lthr_bpm - th.rest_hr_bpm) / span).clamp(0.4, 0.95);
    let ref_rate = lthr_frac * (1.92 * lthr_frac).exp();
    let mut total = 0.0;
    for &hr in hr_bpm {
        if !hr.is_finite() || hr <= 0.0 {
            continue;
        }
        let hrr = ((hr as f64 - th.rest_hr_bpm) / span).clamp(0.0, 1.05);
        total += hrr * (1.92 * hrr).exp();
    }
    if ref_rate <= 1e-9 {
        return 0.0;
    }
    (total / (3600.0 * ref_rate)) * 100.0
}

fn normalised_power(power: &[f32]) -> f64 {
    if power.len() < 30 {
        let sum: f64 = power.iter().filter(|p| p.is_finite()).map(|&p| p.max(0.0) as f64).sum();
        return sum / power.len().max(1) as f64;
    }
    let mut window_sum = 0.0f64;
    let mut fourth_sum = 0.0f64;
    let mut count = 0usize;
    for i in 0..power.len() {
        let v = if power[i].is_finite() {
            power[i].max(0.0) as f64
        } else {
            0.0
        };
        window_sum += v;
        if i >= 30 {
            let old = if power[i - 30].is_finite() {
                power[i - 30].max(0.0) as f64
            } else {
                0.0
            };
            window_sum -= old;
        }
        if i >= 29 {
            let avg = window_sum / 30.0;
            fourth_sum += avg.powi(4);
            count += 1;
        }
    }
    if count == 0 {
        0.0
    } else {
        (fourth_sum / count as f64).powf(0.25)
    }
}

/// Extracts best fatigued 5-, 12-, and 20-minute mean powers after `prior_kj_threshold` kJ
/// of total work (and/or `prior_above_cp_kj` kJ of work above CP) for durability tracking.
pub fn durability_efforts(
    power_w: &[f32],
    cp_w: f64,
    prior_kj_threshold: f64,
    prior_above_cp_kj: Option<f64>,
) -> Vec<(u32, f64)> {
    let mut total_j = 0.0;
    let mut above_cp_j = 0.0;
    let mut start_idx = None;
    for (i, &p) in power_w.iter().enumerate() {
        let pw = if p.is_finite() { p.max(0.0) as f64 } else { 0.0 };
        total_j += pw;
        if pw > cp_w {
            above_cp_j += pw - cp_w;
        }
        let total_ok = total_j >= prior_kj_threshold * 1000.0;
        let above_ok = prior_above_cp_kj.is_none_or(|thr| above_cp_j >= thr * 1000.0);
        if total_ok && above_ok {
            start_idx = Some(i + 1);
            break;
        }
    }
    let Some(start) = start_idx else {
        return Vec::new();
    };
    let tail = &power_w[start..];
    let durations = [300u32, 720, 1200];
    let mut out = Vec::new();
    for &dur in &durations {
        let w = dur as usize;
        if tail.len() < w {
            continue;
        }
        let mut sum: f64 = tail[..w]
            .iter()
            .map(|&p| if p.is_finite() { p.max(0.0) as f64 } else { 0.0 })
            .sum();
        let mut best = sum / w as f64;
        for i in w..tail.len() {
            let add = if tail[i].is_finite() { tail[i].max(0.0) as f64 } else { 0.0 };
            let sub = if tail[i - w].is_finite() { tail[i - w].max(0.0) as f64 } else { 0.0 };
            sum += add - sub;
            let avg = sum / w as f64;
            if avg > best {
                best = avg;
            }
        }
        out.push((dur, best));
    }
    out
}
