//! Hidden-state definitions and fitness–fatigue dynamics for capacities
//! (CP/W′/Pmax curves, strength e1RM with optional shared muscle state, durability).

use nalgebra::{Matrix3, Vector3};
use serde::{Deserialize, Serialize};
use specta::Type;

/// Kind of physiological capacity tracked by the model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CapacityKind {
    BikeCpCurve,
    RunCpCurve,
    StrengthE1rm {
        lift: String,
        shared_group: Option<String>,
    },
    Durability {
        duration_s: u32,
        prior_kj: f64,
    },
}

/// Parameters of a linear fitness–fatigue Kalman state-space model:
/// `F_t = exp(-1/tau1) F_{t-1} + w_t`
/// `A_t = exp(-1/tau2) A_{t-1} + w_t`
/// `p_t = b_t + k1 F_t - k2 A_t`
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct StateParams {
    /// Fitness decay time constant in days (typically 25–60).
    pub tau1: f64,
    /// Fatigue decay time constant in days (typically 4–18).
    pub tau2: f64,
    /// Fitness gain (capacity units per unit fitness).
    pub k1: f64,
    /// Fatigue gain (capacity units per unit fatigue).
    pub k2: f64,
    /// Baseline daily random-walk innovation SD.
    pub process_noise_b: f64,
    /// Fitness process noise SD.
    pub process_noise_f: f64,
    /// Fatigue process noise SD.
    pub process_noise_a: f64,
    /// Base observation noise SD for exact maximal observations.
    pub obs_noise_sd: f64,
    /// Weights mapping the 6-channel `LoadVector` into this capacity's scalar impulse `w_t`.
    pub load_weights: [f64; 6],
    /// Additional baseline process noise per day of training gap (detraining uncertainty).
    pub gap_noise_per_day: f64,
    /// Learned weight for readiness (HRV/RHR) fatigue observations (Phase 4).
    pub readiness_weight: f64,
}

impl StateParams {
    pub fn default_bike_cp() -> Self {
        Self {
            tau1: 42.0,
            tau2: 10.0,
            k1: 0.08,
            k2: 0.16,
            process_noise_b: 0.35,
            process_noise_f: 0.5,
            process_noise_a: 0.5,
            obs_noise_sd: 5.0,
            load_weights: [1.0, 0.25, 0.05, 0.02, 0.0, 0.0],
            gap_noise_per_day: 0.20,
            readiness_weight: 0.0,
        }
    }

    pub fn default_bike_w_prime() -> Self {
        Self {
            tau1: 28.0,
            tau2: 8.0,
            k1: 12.0,
            k2: 24.0,
            process_noise_b: 60.0,
            process_noise_f: 1.0,
            process_noise_a: 1.0,
            obs_noise_sd: 900.0,
            load_weights: [0.1, 1.0, 0.2, 0.05, 0.0, 0.0],
            gap_noise_per_day: 35.0,
            readiness_weight: 0.0,
        }
    }

    pub fn default_bike_pmax() -> Self {
        Self {
            tau1: 24.0,
            tau2: 6.0,
            k1: 0.6,
            k2: 1.2,
            process_noise_b: 2.0,
            process_noise_f: 0.5,
            process_noise_a: 0.5,
            obs_noise_sd: 35.0,
            load_weights: [0.02, 0.25, 1.0, 0.15, 0.0, 0.0],
            gap_noise_per_day: 1.0,
            readiness_weight: 0.0,
        }
    }

    pub fn default_strength_lower() -> Self {
        Self {
            tau1: 35.0,
            tau2: 7.0,
            k1: 0.06,
            k2: 0.14,
            process_noise_b: 0.20,
            process_noise_f: 0.3,
            process_noise_a: 0.3,
            obs_noise_sd: 2.5,
            load_weights: [0.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            gap_noise_per_day: 0.12,
            readiness_weight: 0.0,
        }
    }

    pub fn default_strength_upper() -> Self {
        Self {
            tau1: 35.0,
            tau2: 7.0,
            k1: 0.05,
            k2: 0.12,
            process_noise_b: 0.15,
            process_noise_f: 0.3,
            process_noise_a: 0.3,
            obs_noise_sd: 2.0,
            load_weights: [0.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            gap_noise_per_day: 0.10,
            readiness_weight: 0.0,
        }
    }

    pub fn decay_f(&self) -> f64 {
        (-1.0 / self.tau1.max(1.0)).exp()
    }

    pub fn decay_a(&self) -> f64 {
        (-1.0 / self.tau2.max(0.5)).exp()
    }

    /// State transition matrix `Phi` for state `[b, F, A]^T`.
    pub fn transition_matrix(&self) -> Matrix3<f64> {
        Matrix3::new(
            1.0,
            0.0,
            0.0,
            0.0,
            self.decay_f(),
            0.0,
            0.0,
            0.0,
            self.decay_a(),
        )
    }

    /// Control input vector `B` multiplying scalar daily load `w_t`.
    pub fn control_vector(&self) -> Vector3<f64> {
        Vector3::new(0.0, 1.0, 1.0)
    }

    /// Observation row vector `H` mapping `[b, F, A]^T` to predicted capacity `p_t`.
    pub fn obs_vector(&self) -> Vector3<f64> {
        Vector3::new(1.0, self.k1, -self.k2)
    }

    /// Process noise covariance `Q` on a day with `gap_days` since the last training session.
    pub fn process_noise_matrix(&self, gap_days: f64) -> Matrix3<f64> {
        let qb = self.process_noise_b + self.gap_noise_per_day * gap_days.max(0.0);
        Matrix3::from_diagonal(&Vector3::new(
            qb * qb,
            self.process_noise_f * self.process_noise_f,
            self.process_noise_a * self.process_noise_a,
        ))
    }

    /// Pack core 6 fit parameters into unconstrained log-space:
    /// `[ln(tau1), ln(tau2), ln(k1), ln(k2), ln(process_noise_b), ln(obs_noise_sd)]`.
    pub fn to_log_vec(&self) -> Vec<f64> {
        vec![
            self.tau1.max(1e-3).ln(),
            self.tau2.max(1e-3).ln(),
            self.k1.max(1e-6).ln(),
            self.k2.max(1e-6).ln(),
            self.process_noise_b.max(1e-6).ln(),
            self.obs_noise_sd.max(1e-4).ln(),
        ]
    }

    /// Return a copy updated from unconstrained log-parameters.
    pub fn from_log_vec(&self, theta: &[f64]) -> Self {
        let mut p = self.clone();
        if theta.len() >= 6 {
            p.tau1 = theta[0].clamp(0.5, 5.5).exp();
            p.tau2 = theta[1].clamp(0.0, 4.5).exp();
            p.k1 = theta[2].clamp(-12.0, 6.0).exp();
            p.k2 = theta[3].clamp(-12.0, 6.0).exp();
            p.process_noise_b = theta[4].clamp(-10.0, 6.0).exp();
            p.obs_noise_sd = theta[5].clamp(-6.0, 8.0).exp();
        }
        p
    }
}

/// 3-parameter Morton critical power curve evaluation and analytical derivatives
/// with respect to `(CP, W′, Pmax)`.
pub fn cp_curve_predict(cp: f64, w_prime: f64, pmax: Option<f64>, duration_s: f64) -> f64 {
    let t = duration_s.max(1.0);
    match pmax {
        Some(pm) if pm > cp + 1.0 => {
            let denom = t + w_prime / (pm - cp);
            cp + w_prime / denom
        }
        _ => cp + w_prime / t,
    }
}

/// Analytical gradient `[dP/dCP, dP/dW′, dP/dPmax]` of the CP curve at `duration_s`.
pub fn cp_curve_jacobian(cp: f64, w_prime: f64, pmax: Option<f64>, duration_s: f64) -> [f64; 3] {
    let t = duration_s.max(1.0);
    match pmax {
        Some(pm) if pm > cp + 1.0 => {
            let delta = pm - cp;
            let k = w_prime / delta;
            let denom = t + k;
            let d_sq = denom * denom;
            // P = CP + W' / (t + W' / (Pmax - CP))
            // dP/dCP = 1 - W' * (W' / delta^2) / denom^2
            let dp_dcp = 1.0 - (w_prime * w_prime) / (delta * delta * d_sq);
            // dP/dW' = (denom - W' / delta) / denom^2 = t / denom^2
            let dp_dw = t / d_sq;
            // dP/dPmax = W'^2 / (delta^2 * denom^2)
            let dp_dpm = (w_prime * w_prime) / (delta * delta * d_sq);
            [dp_dcp, dp_dw, dp_dpm]
        }
        _ => [1.0, 1.0 / t, 0.0],
    }
}

/// Serializable snapshot of a 3-element Kalman state `(b, F, A)`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct KalmanState {
    pub mean: [f64; 3],
    pub cov: [[f64; 3]; 3],
}

impl KalmanState {
    pub fn initial(baseline_mean: f64, baseline_sd: f64) -> Self {
        Self {
            mean: [baseline_mean, 0.0, 0.0],
            cov: [
                [baseline_sd * baseline_sd, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, 0.0, 1.0],
            ],
        }
    }

    pub fn from_nalgebra(m: Vector3<f64>, c: Matrix3<f64>) -> Self {
        Self {
            mean: [m[0], m[1], m[2]],
            cov: [
                [c[(0, 0)], c[(0, 1)], c[(0, 2)]],
                [c[(1, 0)], c[(1, 1)], c[(1, 2)]],
                [c[(2, 0)], c[(2, 1)], c[(2, 2)]],
            ],
        }
    }

    pub fn mean_vec(&self) -> Vector3<f64> {
        Vector3::new(self.mean[0], self.mean[1], self.mean[2])
    }

    pub fn cov_mat(&self) -> Matrix3<f64> {
        Matrix3::new(
            self.cov[0][0],
            self.cov[0][1],
            self.cov[0][2],
            self.cov[1][0],
            self.cov[1][1],
            self.cov[1][2],
            self.cov[2][0],
            self.cov[2][1],
            self.cov[2][2],
        )
    }

    /// Predicted capacity mean and SD (`p_t = b + k1*F - k2*A`).
    pub fn predicted_capacity(&self, params: &StateParams) -> (f64, f64) {
        let h = params.obs_vector();
        let m = self.mean_vec();
        let p = self.cov_mat();
        let mean = h.dot(&m);
        let var = (h.transpose() * p * h)[0].max(1e-12);
        (mean, var.sqrt())
    }

    /// Reset baseline uncertainty to `prior_sd` while keeping the current mean (used on epoch change).
    pub fn reset_uncertainty(&self, prior_sd: f64) -> Self {
        let mut s = self.clone();
        s.cov[0][0] = s.cov[0][0].max(prior_sd * prior_sd);
        s.cov[0][1] = 0.0;
        s.cov[1][0] = 0.0;
        s.cov[0][2] = 0.0;
        s.cov[2][0] = 0.0;
        s
    }
}
