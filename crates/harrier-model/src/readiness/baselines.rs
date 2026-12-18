//! 7-day rolling baselines and Smallest Worthwhile Change (±0.5 SD) for morning
//! HRV (lnRMSSD) and resting heart rate, per AIS HRV Best Practice Guidance.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use specta::Type;

/// One morning body-metric reading relevant to readiness.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ReadinessReading {
    pub date: NaiveDate,
    /// Raw RMSSD in ms (converted via `ln` if `ln_rmssd` is `None`).
    pub hrv_rmssd: Option<f64>,
    /// Natural log of RMSSD (`lnRMSSD`).
    pub ln_rmssd: Option<f64>,
    /// Morning resting heart rate in bpm.
    pub resting_hr: Option<f64>,
    /// Sleep duration in hours (optional contextual signal).
    pub sleep_h: Option<f64>,
}

impl ReadinessReading {
    pub fn effective_ln_rmssd(&self) -> Option<f64> {
        self.ln_rmssd.or_else(|| {
            self.hrv_rmssd
                .filter(|&v| v.is_finite() && v > 0.0)
                .map(|v| v.ln())
        })
    }
}

/// Configuration for readiness baseline calculation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
pub struct BaselineConfig {
    /// Rolling short-term average window in days (AIS guidance: 7 days).
    pub rolling_days: usize,
    /// Long-term baseline window in days (default 60 days).
    pub baseline_window_days: usize,
    /// Smallest worthwhile change multiplier in SDs (AIS guidance: 0.5 SD).
    pub swc_sd_mult: f64,
    /// Minimum readings required before readiness rules activate (~4 weeks of near-daily readings).
    pub min_baseline_readings: usize,
    /// Minimum calendar span in days before readiness rules activate.
    pub min_baseline_span_days: i64,
}

impl Default for BaselineConfig {
    fn default() -> Self {
        Self {
            rolling_days: 7,
            baseline_window_days: 60,
            swc_sd_mult: 0.5,
            min_baseline_readings: 21,
            min_baseline_span_days: 26,
        }
    }
}

/// Overall daily readiness band shown in the UI and checked by override rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ReadinessBand {
    InsufficientData,
    Normal,
    Caution,
    Strained,
}

/// Computed readiness baseline status for one date.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ReadinessStatus {
    pub date: NaiveDate,
    pub active: bool,
    pub band: ReadinessBand,
    pub ln_rmssd_7d: Option<f64>,
    pub ln_rmssd_mean: Option<f64>,
    pub ln_rmssd_sd: Option<f64>,
    pub hrv_below_swc: bool,
    pub hrv_below_streak: u32,
    pub rhr_7d: Option<f64>,
    pub rhr_mean: Option<f64>,
    pub rhr_sd: Option<f64>,
    pub rhr_above_swc: bool,
    /// Combined fatigue z-score (positive = more fatigued than baseline).
    pub fatigue_z: Option<f64>,
}

/// Computes chronological daily readiness statuses from sorted or unsorted morning readings.
/// Strictly causal: day `t` only uses readings on or before day `t`.
pub fn compute_readiness_series(
    readings: &[ReadinessReading],
    cfg: &BaselineConfig,
) -> Vec<ReadinessStatus> {
    let mut sorted = readings.to_vec();
    sorted.sort_by_key(|r| r.date);

    let mut out = Vec::with_capacity(sorted.len());
    let mut hrv_streak = 0u32;

    for (idx, cur) in sorted.iter().enumerate() {
        let dt = cur.date;

        // Collect 7-day rolling window ending on `dt` (inclusive).
        let mut hrv_7 = Vec::new();
        let mut rhr_7 = Vec::new();
        // Collect long-term baseline readings (strictly before today or up to today within window).
        let mut hrv_base = Vec::new();
        let mut rhr_base = Vec::new();
        let mut earliest_hrv_date: Option<NaiveDate> = None;

        for prev in &sorted[..=idx] {
            let age = (dt - prev.date).num_days();
            if age < 0 {
                continue;
            }
            if age < cfg.rolling_days as i64 {
                if let Some(v) = prev.effective_ln_rmssd() {
                    hrv_7.push(v);
                }
                if let Some(v) = prev.resting_hr.filter(|v| v.is_finite() && *v > 20.0) {
                    rhr_7.push(v);
                }
            }
            if age <= cfg.baseline_window_days as i64 {
                if let Some(v) = prev.effective_ln_rmssd() {
                    hrv_base.push(v);
                    if earliest_hrv_date.is_none() {
                        earliest_hrv_date = Some(prev.date);
                    }
                }
                if let Some(v) = prev.resting_hr.filter(|v| v.is_finite() && *v > 20.0) {
                    rhr_base.push(v);
                }
            }
        }

        let span_days = earliest_hrv_date
            .map(|first| (dt - first).num_days())
            .unwrap_or(0);
        let active =
            hrv_base.len() >= cfg.min_baseline_readings && span_days >= cfg.min_baseline_span_days;

        let ln_rmssd_7d = mean_opt(&hrv_7);
        let (ln_rmssd_mean, ln_rmssd_sd) = mean_sd_opt(&hrv_base);
        let rhr_7d = mean_opt(&rhr_7);
        let (rhr_mean, rhr_sd) = mean_sd_opt(&rhr_base);

        let hrv_below_swc = if active {
            match (ln_rmssd_7d, ln_rmssd_mean, ln_rmssd_sd) {
                (Some(v7), Some(m), Some(sd)) if sd > 1e-6 => v7 < m - cfg.swc_sd_mult * sd,
                _ => false,
            }
        } else {
            false
        };

        let rhr_above_swc = if active {
            match (rhr_7d, rhr_mean, rhr_sd) {
                (Some(v7), Some(m), Some(sd)) if sd > 1e-6 => v7 > m + cfg.swc_sd_mult * sd,
                _ => false,
            }
        } else {
            false
        };

        if hrv_below_swc {
            hrv_streak += 1;
        } else {
            hrv_streak = 0;
        }

        // Combined fatigue z-score: positive when HRV is below baseline and/or RHR is above baseline.
        let z_hrv = match (
            cur.effective_ln_rmssd().or(ln_rmssd_7d),
            ln_rmssd_mean,
            ln_rmssd_sd,
        ) {
            (Some(v), Some(m), Some(sd)) if sd > 1e-6 => Some(-(v - m) / sd),
            _ => None,
        };
        let z_rhr = match (cur.resting_hr.or(rhr_7d), rhr_mean, rhr_sd) {
            (Some(v), Some(m), Some(sd)) if sd > 1e-6 => Some((v - m) / sd),
            _ => None,
        };
        let fatigue_z = match (z_hrv, z_rhr) {
            (Some(a), Some(b)) => Some(0.5 * (a + b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };

        let band = if !active {
            ReadinessBand::InsufficientData
        } else if hrv_streak >= 2 && rhr_above_swc {
            ReadinessBand::Strained
        } else if hrv_below_swc || rhr_above_swc {
            ReadinessBand::Caution
        } else {
            ReadinessBand::Normal
        };

        out.push(ReadinessStatus {
            date: dt,
            active,
            band,
            ln_rmssd_7d,
            ln_rmssd_mean,
            ln_rmssd_sd,
            hrv_below_swc,
            hrv_below_streak: hrv_streak,
            rhr_7d,
            rhr_mean,
            rhr_sd,
            rhr_above_swc,
            fatigue_z,
        });
    }

    out
}

fn mean_opt(vals: &[f64]) -> Option<f64> {
    if vals.is_empty() {
        None
    } else {
        Some(vals.iter().sum::<f64>() / vals.len() as f64)
    }
}

fn mean_sd_opt(vals: &[f64]) -> (Option<f64>, Option<f64>) {
    if vals.len() < 2 {
        return (mean_opt(vals), None);
    }
    let m = vals.iter().sum::<f64>() / vals.len() as f64;
    let var = vals.iter().map(|v| (v - m).powi(2)).sum::<f64>() / (vals.len() - 1) as f64;
    (Some(m), Some(var.sqrt()))
}
