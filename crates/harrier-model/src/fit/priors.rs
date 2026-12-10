//! Hierarchical log-normal priors across capacities to keep fitness–fatigue
//! parameter fitting well-conditioned with sparse test data.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::capacity::StateParams;

/// Population / hierarchical log-normal prior over the 6 core parameters
/// `[ln(tau1), ln(tau2), ln(k1), ln(k2), ln(process_noise_b), ln(obs_noise_sd)]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct HierarchicalPrior {
    pub mean_log: [f64; 6],
    pub sd_log: [f64; 6],
    /// Hard-ish soft bounds for initial time constants (`tau1`, `tau2`) when data is sparse.
    pub tau1_bounds: (f64, f64),
    pub tau2_bounds: (f64, f64),
    /// Number of exact/bounded observations above which time-constant bounds loosen.
    pub loosen_after_obs: usize,
}

impl HierarchicalPrior {
    pub fn from_defaults(defaults: &StateParams) -> Self {
        let v = defaults.to_log_vec();
        Self {
            mean_log: [v[0], v[1], v[2], v[3], v[4], v[5]],
            // Tighter priors on tau1/tau2 (hard to identify), wider on gains and noises.
            sd_log: [0.30, 0.35, 0.70, 0.70, 0.80, 0.60],
            tau1_bounds: (20.0, 65.0),
            tau2_bounds: (3.0, 21.0),
            loosen_after_obs: 12,
        }
    }

    /// Pool fitted parameters across multiple capacities (empirical Bayes shrinkage)
    /// to form a shared athlete-level prior for time constants `(tau1, tau2)`.
    pub fn pool_across_capacities(fitted: &[StateParams], base: &StateParams) -> Self {
        let mut prior = Self::from_defaults(base);
        if fitted.is_empty() {
            return prior;
        }
        let n = fitted.len() as f64;
        let mean_log_tau1 = fitted.iter().map(|p| p.tau1.max(1.0).ln()).sum::<f64>() / n;
        let mean_log_tau2 = fitted.iter().map(|p| p.tau2.max(0.5).ln()).sum::<f64>() / n;
        // Blend population prior with empirical athlete average.
        let w_emp = (n / (n + 2.0)).clamp(0.0, 0.75);
        prior.mean_log[0] = (1.0 - w_emp) * prior.mean_log[0] + w_emp * mean_log_tau1;
        prior.mean_log[1] = (1.0 - w_emp) * prior.mean_log[1] + w_emp * mean_log_tau2;
        prior
    }

    /// Negative log-prior `-log pi(theta)` (up to additive constant) plus smooth barrier
    /// keeping `tau1 > tau2` and within physiological bounds when data is sparse.
    pub fn neg_log_prior(&self, theta: &[f64], n_obs: usize) -> f64 {
        let mut nll = 0.0;
        for i in 0..6.min(theta.len()) {
            let z = (theta[i] - self.mean_log[i]) / self.sd_log[i].max(1e-3);
            nll += 0.5 * z * z;
        }
        if theta.len() >= 2 {
            let tau1 = theta[0].clamp(-5.0, 8.0).exp();
            let tau2 = theta[1].clamp(-5.0, 8.0).exp();
            // Fitness decay should be slower than fatigue decay (tau1 > tau2 * 1.2).
            if tau1 < tau2 * 1.2 {
                let diff = (tau2 * 1.2 - tau1) / tau2.max(1.0);
                nll += 50.0 * diff * diff;
            }
            // Restrict time constants to typical ranges when observations are sparse.
            let penalty_weight = if n_obs < self.loosen_after_obs {
                25.0
            } else {
                2.0
            };
            if tau1 < self.tau1_bounds.0 {
                let d = (self.tau1_bounds.0 - tau1) / self.tau1_bounds.0;
                nll += penalty_weight * d * d;
            } else if tau1 > self.tau1_bounds.1 {
                let d = (tau1 - self.tau1_bounds.1) / self.tau1_bounds.1;
                nll += penalty_weight * d * d;
            }
            if tau2 < self.tau2_bounds.0 {
                let d = (self.tau2_bounds.0 - tau2) / self.tau2_bounds.0;
                nll += penalty_weight * d * d;
            } else if tau2 > self.tau2_bounds.1 {
                let d = (tau2 - self.tau2_bounds.1) / self.tau2_bounds.1;
                nll += penalty_weight * d * d;
            }
        }
        nll
    }
}
