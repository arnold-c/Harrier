//! One-step-ahead negative log-likelihood for exact, lower-bounded, upper-bounded,
//! and sub-maximal observations under the Kalman filter with truncated-normal updates,
//! optional Student-t robust observation errors, device offsets, and epoch breaks.

use std::collections::HashMap;

use statrs::distribution::{Continuous, ContinuousCDF, Normal};

use crate::capacity::{
    FilterStep, KalmanState, StateParams, predict_step, student_t_neg_log_pdf, update_observation,
};
use crate::epochs::{DeviceOffset, InnovationPoint};
use crate::fit::priors::HierarchicalPrior;
use crate::response::{DailyHistory, ObservationKind};

/// Filter evaluation options (robust Student-t errors, device offsets, epoch breaks).
#[derive(Debug, Clone, Default)]
pub struct FilterOptions {
    /// If `Some(nu)`, uses Student-t observation errors with `nu` degrees of freedom
    /// (e.g. `Some(4.0)`) so power-meter spikes neither drag the state nor blow up NLL.
    pub student_t_df: Option<f64>,
    /// Per-device additive calibration offsets.
    pub device_offsets: HashMap<String, DeviceOffset>,
    /// Day indices where an epoch starts (resets baseline uncertainty to `prior_sd`).
    pub epoch_breaks: Vec<usize>,
}

/// Output of running the forward Kalman filter and accumulating the negative log-likelihood.
#[derive(Debug, Clone)]
pub struct LikelihoodEval {
    pub neg_log_lik: f64,
    pub neg_log_posterior: f64,
    pub n_observations: usize,
    pub steps: Vec<FilterStep>,
    pub final_state: KalmanState,
    /// Standardised one-step-ahead innovations for BOCPD epoch detection.
    pub innovations: Vec<InnovationPoint>,
}

/// Evaluates `-log P(y | theta)` and `-log P(y | theta) - log pi(theta)` across `history`
/// with default Gaussian exact observations and exact truncated-normal bound updates.
pub fn evaluate_likelihood(
    history: &[DailyHistory],
    params: &StateParams,
    prior_mean: f64,
    prior_sd: f64,
    prior: &HierarchicalPrior,
) -> LikelihoodEval {
    evaluate_likelihood_with_options(
        history,
        params,
        prior_mean,
        prior_sd,
        prior,
        &FilterOptions::default(),
    )
}

/// Evaluates the forward Kalman filter and negative log-likelihood with full Phase 3 options
/// (truncated-normal censored updates, Student-t robust errors, device offsets, epoch resets).
pub fn evaluate_likelihood_with_options(
    history: &[DailyHistory],
    params: &StateParams,
    prior_mean: f64,
    prior_sd: f64,
    prior: &HierarchicalPrior,
    opts: &FilterOptions,
) -> LikelihoodEval {
    let std_normal = Normal::new(0.0, 1.0).unwrap();
    let mut state = KalmanState::initial(prior_mean, prior_sd);
    let mut steps = Vec::with_capacity(history.len());
    let mut innovations = Vec::new();
    let mut nll = 0.0;
    let mut n_obs = 0usize;
    let mut gap = 0.0;

    for (day_idx, day) in history.iter().enumerate() {
        if opts.epoch_breaks.contains(&day_idx) {
            state = state.reset_uncertainty(prior_sd);
        }

        let w = day.load.dot(&params.load_weights);
        gap = if w <= 1e-9 { gap + 1.0 } else { 0.0 };
        let predicted = predict_step(&state, params, w, gap);
        let mut filtered = predicted.clone();

        for obs in &day.observations {
            let mut obs_val = obs.value;
            let mut obs_sd = obs.noise_sd.unwrap_or(params.obs_noise_sd).max(1e-3);

            // Apply power-meter calibration offset and propagate its uncertainty.
            if let Some(dev_id) = &obs.device_id {
                if let Some(dev) = opts.device_offsets.get(dev_id) {
                    obs_val = dev.adjust_reading(obs_val);
                    obs_sd = (obs_sd * obs_sd + dev.offset_sd * dev.offset_sd).sqrt();
                }
            }

            let (p_hat, state_sd) = filtered.predicted_capacity(params);
            let s_hat = (state_sd * state_sd + obs_sd * obs_sd).sqrt().max(1e-6);

            match obs.kind {
                ObservationKind::Exact => {
                    if let Some(df) = opts.student_t_df {
                        nll += student_t_neg_log_pdf(obs_val, p_hat, s_hat, df);
                    } else {
                        let z = (obs_val - p_hat) / s_hat;
                        let pdf = std_normal.pdf(z).max(1e-300);
                        nll += -pdf.ln() + s_hat.ln();
                    }
                    innovations.push(InnovationPoint {
                        day_index: day_idx,
                        date: obs.date,
                        z_score: (obs_val - p_hat) / s_hat,
                    });
                    n_obs += 1;
                }
                ObservationKind::LowerBound => {
                    // P(Y_true >= y) = Phi((p_hat - y) / s_hat)
                    let z = (p_hat - obs_val) / s_hat;
                    let prob = std_normal.cdf(z).max(1e-300);
                    nll += -prob.ln();
                    n_obs += 1;
                }
                ObservationKind::UpperBound => {
                    // P(Y_true <= y) = Phi((y - p_hat) / s_hat)
                    let z = (obs_val - p_hat) / s_hat;
                    let prob = std_normal.cdf(z).max(1e-300);
                    nll += -prob.ln();
                    n_obs += 1;
                }
                ObservationKind::SubMaximal => {
                    let wide_sd = (obs_sd * 3.0).max(10.0);
                    let s_wide = (state_sd * state_sd + wide_sd * wide_sd).sqrt().max(1e-6);
                    if let Some(df) = opts.student_t_df {
                        nll += student_t_neg_log_pdf(obs_val, p_hat, s_wide, df);
                    } else {
                        let z = (obs_val - p_hat) / s_wide;
                        let pdf = std_normal.pdf(z).max(1e-300);
                        nll += -pdf.ln() + s_wide.ln();
                    }
                    n_obs += 1;
                }
            }

            let (upd, _, _) = update_observation(
                &filtered,
                params,
                obs_val,
                obs.kind,
                obs_sd,
                opts.student_t_df,
            );
            filtered = upd;
        }

        steps.push(FilterStep {
            predicted,
            filtered: filtered.clone(),
            load_w: w,
            gap_days: gap,
        });
        state = filtered;
    }

    let theta = params.to_log_vec();
    let nlp = nll + prior.neg_log_prior(&theta, n_obs);

    LikelihoodEval {
        neg_log_lik: nll,
        neg_log_posterior: nlp,
        n_observations: n_obs,
        steps,
        final_state: state,
        innovations,
    }
}
