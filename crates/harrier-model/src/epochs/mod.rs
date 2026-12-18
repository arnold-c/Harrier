//! Automatic epoch detection via Bayesian Online Change-Point Detection
//! (Adams & MacKay, 2007), manual hazard markers, user confirm/dismiss feedback,
//! and power-meter calibration offsets.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Source of an epoch boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum EpochSource {
    Detected,
    Manual,
}

/// Review status of a detected epoch in the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum EpochStatus {
    Proposed,
    Confirmed,
    Dismissed,
}

/// One detected or manual training epoch boundary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Epoch {
    pub id: i64,
    pub capacity: String,
    pub start_date: NaiveDate,
    pub source: EpochSource,
    pub probability: f64,
    pub status: EpochStatus,
}

/// Manual event marker (injury, illness, position change) that raises the change-point
/// hazard prior around `date` without forcing a reset unless the data agrees.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct HazardMarker {
    pub date: NaiveDate,
    pub label: String,
    /// Multiplicative factor applied to the base hazard around `date` (e.g. 6.0).
    pub hazard_multiplier: f64,
    /// Number of days after `date` during which the elevated hazard applies.
    pub window_days: i64,
}

/// Athlete-level Beta prior on the per-observation change-point hazard rate,
/// updated whenever the athlete confirms or dismisses a detected change point.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
pub struct HazardPrior {
    /// Beta pseudo-count of true change points.
    pub alpha: f64,
    /// Beta pseudo-count of non-change observations.
    pub beta: f64,
}

impl Default for HazardPrior {
    fn default() -> Self {
        // Default hazard ≈ 1 / 25 observations (0.04).
        Self {
            alpha: 1.0,
            beta: 24.0,
        }
    }
}

impl HazardPrior {
    pub fn base_hazard(&self) -> f64 {
        (self.alpha / (self.alpha + self.beta).max(1.0)).clamp(0.005, 0.35)
    }

    /// Feeds back an athlete's confirmation or dismissal of a proposed epoch.
    /// Confirming raises the hazard prior slightly; dismissing lowers it.
    pub fn record_decision(&mut self, confirmed: bool) {
        if confirmed {
            self.alpha += 0.75;
        } else {
            self.beta += 6.0;
        }
    }
}

/// One standardised innovation input to BOCPD.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct InnovationPoint {
    pub day_index: usize,
    pub date: NaiveDate,
    /// Standardised one-step-ahead residual `(y_t - p_hat_t) / s_hat_t`.
    pub z_score: f64,
}

/// Conjugate Normal-Inverse-Gamma sufficient statistics for one run length `r`.
#[derive(Debug, Clone, Copy)]
struct NigStats {
    mu: f64,
    kappa: f64,
    alpha: f64,
    beta: f64,
}

impl NigStats {
    fn prior() -> Self {
        // Prior for standardised innovations z ~ N(0, 1).
        Self {
            mu: 0.0,
            kappa: 0.5,
            alpha: 2.0,
            beta: 2.0,
        }
    }

    /// Student-t predictive density `p(x | stats)`.
    fn predictive_pdf(&self, x: f64) -> f64 {
        let df = 2.0 * self.alpha;
        let scale2 = self.beta * (self.kappa + 1.0) / (self.alpha * self.kappa);
        let scale = scale2.max(1e-6).sqrt();
        let z = (x - self.mu) / scale;
        let log_c = statrs::function::gamma::ln_gamma(0.5 * (df + 1.0))
            - statrs::function::gamma::ln_gamma(0.5 * df)
            - 0.5 * (df * std::f64::consts::PI).ln()
            - scale.ln();
        (log_c - 0.5 * (df + 1.0) * (1.0 + (z * z) / df).ln()).exp()
    }

    fn update(&self, x: f64) -> Self {
        let kappa_n = self.kappa + 1.0;
        let mu_n = (self.kappa * self.mu + x) / kappa_n;
        let alpha_n = self.alpha + 0.5;
        let beta_n = self.beta + 0.5 * self.kappa * (x - self.mu).powi(2) / kappa_n;
        Self {
            mu: mu_n,
            kappa: kappa_n,
            alpha: alpha_n,
            beta: beta_n,
        }
    }
}

/// Result of running BOCPD across a sequence of standardised filter innovations.
#[derive(Debug, Clone, PartialEq)]
pub struct ChangePointDetection {
    pub epochs: Vec<Epoch>,
    /// Day indices where a change-point occurred (passed to `rts_smoother` as `epoch_breaks`).
    pub break_day_indices: Vec<usize>,
    /// Per-observation change probability `P(r_t <= 2)`.
    pub change_probs: Vec<(NaiveDate, f64)>,
}

/// Runs Bayesian Online Change-Point Detection (Adams & MacKay, 2007) over
/// standardised filter innovations `z_t`.
///
/// Manual `markers` multiply the hazard around their dates without forcing a reset.
/// Points whose dates are in `dismissed_dates` are treated as outliers and skipped.
pub fn detect_change_points(
    capacity: &str,
    innovations: &[InnovationPoint],
    hazard_prior: &HazardPrior,
    markers: &[HazardMarker],
    dismissed_dates: &[NaiveDate],
    prob_threshold: f64,
) -> ChangePointDetection {
    let base_h = hazard_prior.base_hazard();
    let max_run = 120usize;

    // Run-length probabilities R[r] = P(r_t = r | z_{1:t}) and sufficient stats per r.
    let mut run_probs = vec![1.0_f64];
    let mut stats = vec![NigStats::prior()];

    let mut epochs = Vec::new();
    let mut break_day_indices = Vec::new();
    let mut change_probs = Vec::with_capacity(innovations.len());
    let mut next_epoch_id = 1i64;
    let mut last_break_obs_idx: Option<usize> = None;

    for (obs_idx, pt) in innovations.iter().enumerate() {
        // Dismissed epochs treat surrounding points as outliers (ignore in BOCPD).
        if dismissed_dates
            .iter()
            .any(|&d| (pt.date - d).num_days().abs() <= 1)
        {
            change_probs.push((pt.date, 0.0));
            continue;
        }

        // Compute effective hazard on this date (manual markers nudge hazard up).
        let mut mult = 1.0_f64;
        for m in markers {
            let dt_days = (pt.date - m.date).num_days();
            if dt_days >= -2 && dt_days <= m.window_days.max(1) {
                mult = mult.max(m.hazard_multiplier.max(1.0));
            }
        }
        let h = (base_h * mult).clamp(0.005, 0.65);

        // Predictive probabilities for each existing run length.
        let mut pred = Vec::with_capacity(stats.len());
        for st in &stats {
            pred.push(st.predictive_pdf(pt.z_score).max(1e-300));
        }

        // Growth probabilities (r -> r + 1) and changepoint probability (r -> 0).
        let mut next_probs = vec![0.0_f64; (run_probs.len() + 1).min(max_run + 1)];
        let mut cp_mass = 0.0;
        for r in 0..run_probs.len() {
            let joint = run_probs[r] * pred[r];
            cp_mass += joint * h;
            let nr = (r + 1).min(max_run);
            next_probs[nr] += joint * (1.0 - h);
        }
        next_probs[0] = cp_mass;

        let norm: f64 = next_probs.iter().sum();
        if norm > 0.0 {
            for p in &mut next_probs {
                *p /= norm;
            }
        } else {
            next_probs.fill(0.0);
            next_probs[0] = 1.0;
        }

        // Update sufficient statistics for each run length.
        let mut next_stats = Vec::with_capacity(next_probs.len());
        next_stats.push(NigStats::prior());
        for st in stats.iter().take(max_run) {
            next_stats.push(st.update(pt.z_score));
        }

        // Change probability: posterior mass on short run lengths (r <= 2) after warmup.
        let short_mass: f64 = next_probs.iter().take(3).sum();
        let post_warmup = obs_idx >= 3;
        let far_from_last = last_break_obs_idx.is_none_or(|lb| obs_idx >= lb + 3);
        let cp_prob = if post_warmup { short_mass } else { 0.0 };
        change_probs.push((pt.date, cp_prob));

        if post_warmup && far_from_last && cp_prob >= prob_threshold {
            // Confirm it's a sustained shift or large jump (not a 1-point micro-noise).
            let map_run = next_probs
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(std::cmp::Ordering::Equal))
                .map(|(r, _)| r)
                .unwrap_or(0);
            let break_obs = obs_idx.saturating_sub(map_run.min(2));
            let break_pt = innovations[break_obs];
            epochs.push(Epoch {
                id: next_epoch_id,
                capacity: capacity.to_string(),
                start_date: break_pt.date,
                source: EpochSource::Detected,
                probability: cp_prob,
                status: EpochStatus::Proposed,
            });
            next_epoch_id += 1;
            break_day_indices.push(break_pt.day_index);
            last_break_obs_idx = Some(obs_idx);

            // Reset BOCPD run-length distribution cleanly after emitting an epoch.
            run_probs = vec![1.0];
            stats = vec![NigStats::prior()];
            continue;
        }

        run_probs = next_probs;
        stats = next_stats;
    }

    ChangePointDetection {
        epochs,
        break_day_indices,
        change_probs,
    }
}

/// Calibration offset estimate for a power meter / device relative to the athlete's reference.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct DeviceOffset {
    pub device_id: String,
    pub capacity: String,
    /// Additive offset in capacity units (e.g. watts): `measured_device ≈ true + offset_mean`.
    pub offset_mean: f64,
    pub offset_sd: f64,
}

impl DeviceOffset {
    /// Adjusts a raw reading from this device onto the athlete's reference scale.
    pub fn adjust_reading(&self, raw_value: f64) -> f64 {
        raw_value - self.offset_mean
    }

    /// Conjugate Normal-Normal estimate of device offset from dual-recorded rides
    /// `(device_power_w, reference_power_w)`.
    pub fn estimate_from_dual_recordings(
        device_id: impl Into<String>,
        capacity: impl Into<String>,
        dual_pairs: &[(f64, f64)],
        prior_sd: f64,
        obs_sd: f64,
    ) -> Self {
        let prior_prec = 1.0 / prior_sd.max(1.0).powi(2);
        let obs_prec = 1.0 / obs_sd.max(0.5).powi(2);
        let mut prec = prior_prec;
        let mut weighted_sum = 0.0; // prior mean = 0
        for &(dev_p, ref_p) in dual_pairs {
            if dev_p.is_finite() && ref_p.is_finite() {
                let diff = dev_p - ref_p;
                prec += obs_prec;
                weighted_sum += obs_prec * diff;
            }
        }
        Self {
            device_id: device_id.into(),
            capacity: capacity.into(),
            offset_mean: weighted_sum / prec,
            offset_sd: (1.0 / prec).sqrt(),
        }
    }

    /// Estimates power-meter offset across a meter switch using steady-state `(hr_bpm, power_w)`
    /// pairs before and after the switch (fits linear `power = a + b * hr` with a shared slope
    /// and a step offset `delta` after the switch, regularised by Gaussian prior `N(0, prior_sd^2)`).
    pub fn estimate_from_hr_power_switch(
        device_id: impl Into<String>,
        capacity: impl Into<String>,
        before_hr_power: &[(f64, f64)],
        after_hr_power: &[(f64, f64)],
        prior_sd: f64,
    ) -> Self {
        if before_hr_power.len() < 2 || after_hr_power.len() < 2 {
            return Self {
                device_id: device_id.into(),
                capacity: capacity.into(),
                offset_mean: 0.0,
                offset_sd: prior_sd,
            };
        }
        // Fit `power = a + b * (hr - hr_bar) + delta * is_after` via 3x3 ridge normal equations.
        let total_n = (before_hr_power.len() + after_hr_power.len()) as f64;
        let hr_bar = (before_hr_power.iter().map(|&(h, _)| h).sum::<f64>()
            + after_hr_power.iter().map(|&(h, _)| h).sum::<f64>())
            / total_n;

        let mut xtx = nalgebra::Matrix3::<f64>::zeros();
        let mut xty = nalgebra::Vector3::<f64>::zeros();
        let mut add_pt = |hr: f64, p: f64, is_after: f64| {
            let row = nalgebra::Vector3::new(1.0, hr - hr_bar, is_after);
            xtx += row * row.transpose();
            xty += row * p;
        };
        for &(h, p) in before_hr_power {
            add_pt(h, p, 0.0);
        }
        for &(h, p) in after_hr_power {
            add_pt(h, p, 1.0);
        }

        // Prior penalty on offset delta (sigma_obs ≈ 8 W assumed for steady HR-power pairs).
        let obs_var = 64.0;
        let prior_pen = obs_var / prior_sd.max(1.0).powi(2);
        xtx[(1, 1)] += 1e-4;
        xtx[(2, 2)] += prior_pen;

        let Some(inv) = xtx.try_inverse() else {
            return Self {
                device_id: device_id.into(),
                capacity: capacity.into(),
                offset_mean: 0.0,
                offset_sd: prior_sd,
            };
        };
        let beta = inv * xty;
        let offset_mean = beta[2];
        let offset_sd = (inv[(2, 2)] * obs_var).max(1.0).sqrt();

        Self {
            device_id: device_id.into(),
            capacity: capacity.into(),
            offset_mean,
            offset_sd,
        }
    }
}
