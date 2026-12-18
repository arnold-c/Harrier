//! Readiness baselines, override rules, and learned fatigue-observation weighting.

pub mod baselines;
pub mod rules;

use nalgebra::Vector3;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::capacity::{
    KalmanState, StateParams, predict_step, update_linear_obs, update_observation,
};
use crate::response::{DailyHistory, ObservationKind};

pub use baselines::{
    BaselineConfig, ReadinessBand, ReadinessReading, ReadinessStatus, compute_readiness_series,
};
pub use rules::{HealthTag, HealthTagKind, build_readiness_overrides, parse_day_note_tag};

/// Result of learning how strongly morning HRV/RHR predicts an athlete's test fatigue.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ReadinessWeightFit {
    /// Learned weight (0.0 when HRV/RHR does not predict test performance).
    pub weight: f64,
    /// Negative log-likelihood at `weight = 0.0`.
    pub baseline_nll: f64,
    /// Negative log-likelihood at the learned `weight`.
    pub fitted_nll: f64,
    pub improved: bool,
}

/// Applies a noisy readiness fatigue z-score observation `z` to the Kalman state's fatigue
/// component `A_t` via a linear measurement `z = weight * (A_t - A_ref) + eps`.
pub fn update_fatigue_from_readiness(
    state: &KalmanState,
    readiness_weight: f64,
    fatigue_z: f64,
    baseline_a: f64,
) -> KalmanState {
    if readiness_weight <= 1e-6 || !fatigue_z.is_finite() {
        return state.clone();
    }
    // Measurement equation: fatigue_z + weight * baseline_a = weight * A_t + eps, eps ~ N(0, 1).
    let h = Vector3::new(0.0, 0.0, readiness_weight);
    let y = fatigue_z + readiness_weight * baseline_a;
    update_linear_obs(state, h, y, 1.0).0
}

/// Learns the athlete's `readiness_weight` by minimising one-step-ahead test negative
/// log-likelihood with L2 shrinkage toward zero.
///
/// If HRV/RHR does not improve test predictions, the learned weight shrinks toward zero.
pub fn learn_readiness_weight(
    history: &[DailyHistory],
    params: &StateParams,
    prior_mean: f64,
    prior_sd: f64,
) -> ReadinessWeightFit {
    let da = params.decay_a();

    let eval_weight = |weight: f64| -> (f64, f64) {
        let mut state = KalmanState::initial(prior_mean, prior_sd);
        let mut a_load = 0.0;
        let mut gap = 0.0;
        let mut nll = 0.0;
        let mut sse = 0.0;
        for day in history {
            let w = day.load.dot(&params.load_weights);
            a_load = da * a_load + w;
            gap = if w <= 1e-9 { gap + 1.0 } else { 0.0 };
            state = predict_step(&state, params, w, gap);
            if let Some(fz) = day.readiness_fatigue_z {
                state = update_fatigue_from_readiness(&state, weight, fz, a_load);
            }
            for obs in &day.observations {
                let obs_sd = obs.noise_sd.unwrap_or(params.obs_noise_sd);
                if obs.kind == ObservationKind::Exact {
                    let (p_hat, st_sd) = state.predicted_capacity(params);
                    let s = (st_sd * st_sd + obs_sd * obs_sd).sqrt().max(1e-6);
                    let err = obs.value - p_hat;
                    let z = err / s;
                    nll += 0.5 * z * z + s.ln();
                    sse += err * err;
                }
                state =
                    update_observation(&state, params, obs.value, obs.kind, obs_sd, Some(4.0)).0;
            }
        }
        // Half-normal shrinkage prior toward zero so non-predictive HRV shrinks to 0.
        (nll + 200.0 * weight * weight, sse)
    };

    let (baseline_nll, baseline_sse) = eval_weight(0.0);
    let mut best_w = 0.0;
    let mut best_loss = baseline_nll;

    // Fine non-negative grid search in [0.0, 0.05] (since A_t is O(100-500), weight ~ 0.002-0.02).
    // Only adopt a positive weight if it reduces BOTH penalised NLL and squared prediction error.
    for step in 1..=50 {
        let w = (step as f64) * 0.001;
        let (loss, sse) = eval_weight(w);
        if loss + 0.05 < best_loss && sse < baseline_sse * 0.98 {
            best_loss = loss;
            best_w = w;
        }
    }

    ReadinessWeightFit {
        weight: best_w,
        baseline_nll,
        fitted_nll: best_loss,
        improved: best_w > 0.0 && best_loss + 0.05 < baseline_nll,
    }
}
