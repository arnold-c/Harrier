//! Stacked ensemble weighting over multiple `ForecastModel`s (mechanistic +
//! Elastic Net + GBDT / ONNX).

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::library::LoadVector;
use crate::ml::gbdt::ForecastModel;
use crate::response::DailyHistory;

/// Learned non-negative simplex stacking weights across registered forecast models.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct StackedWeights {
    pub model_ids: Vec<String>,
    /// Non-negative weights summing to 1.0.
    pub weights: Vec<f64>,
}

impl StackedWeights {
    pub fn uniform(model_ids: Vec<String>) -> Self {
        let n = model_ids.len().max(1);
        let w = vec![1.0 / n as f64; model_ids.len()];
        Self {
            model_ids,
            weights: w,
        }
    }

    /// Fits non-negative simplex weights (`w_m >= 0`, `sum w_m = 1`) minimising
    /// out-of-sample squared prediction error `sum_i (y_i - sum_m w_m * pred_{i,m})^2`
    /// plus slight entropy/L2 regularisation toward uniform weights so sparse data stays stable.
    ///
    /// `oos_preds[i][m]` is model `m`'s out-of-sample prediction for observation `i`.
    pub fn fit_from_oos(
        model_ids: Vec<String>,
        oos_preds: &[Vec<f64>],
        actuals: &[f64],
        reg_strength: f64,
    ) -> Self {
        let m = model_ids.len();
        if m == 0 {
            return Self {
                model_ids,
                weights: vec![],
            };
        }
        let n = actuals.len().min(oos_preds.len());
        if n < 2 || m == 1 {
            return Self::uniform(model_ids);
        }

        // Because sum_m w_m == 1, (sum_m w_m * pred_{i,m} - y_i) == sum_m w_m * (pred_{i,m} - y_i).
        // Working in residual space e_{i,m} = pred_{i,m} - y_i improves conditioning by orders of magnitude!
        let errs: Vec<Vec<f64>> = (0..n)
            .map(|i| (0..m).map(|j| oos_preds[i][j] - actuals[i]).collect())
            .collect();

        // Projected gradient descent on the probability simplex {w >= 0, sum w = 1}.
        let mut w = vec![1.0 / m as f64; m];
        let uniform = 1.0 / m as f64;

        let mut max_diag = 1.0f64;
        for j in 0..m {
            let energy: f64 = (0..n).map(|i| errs[i][j].powi(2)).sum::<f64>() / n as f64;
            max_diag = max_diag.max(energy);
        }
        let step = 0.25 / (max_diag + reg_strength + 1e-3);

        for _ in 0..500 {
            let mut grad = vec![0.0; m];
            for i in 0..n {
                let comb_err: f64 = (0..m).map(|j| w[j] * errs[i][j]).sum();
                for j in 0..m {
                    grad[j] += (2.0 / n as f64) * comb_err * errs[i][j];
                }
            }
            for j in 0..m {
                grad[j] += 2.0 * reg_strength * (w[j] - uniform);
                w[j] -= step * grad[j];
            }
            project_simplex(&mut w);
        }

        Self {
            model_ids,
            weights: w,
        }
    }

    /// Combines forecasts from `models` using the learned simplex weights.
    /// Returns `(stacked_mean, stacked_sd, per_model_means)`.
    pub fn predict(
        &self,
        models: &[&dyn ForecastModel],
        history: &[DailyHistory],
        planned_loads: &[LoadVector],
        horizon_offset: usize,
    ) -> (f64, f64, Vec<(String, f64)>) {
        if models.is_empty() {
            return (0.0, 10.0, Vec::new());
        }
        let mut per_model = Vec::with_capacity(models.len());
        let mut mean = 0.0;
        let mut var_within = 0.0;
        let mut w_sum = 0.0;

        for (i, model) in models.iter().enumerate() {
            let w = self.weights.get(i).copied().unwrap_or(0.0);
            let (m, sd) = model.forecast(history, planned_loads, horizon_offset);
            per_model.push((model.model_id().to_string(), m));
            mean += w * m;
            var_within += w * sd * sd;
            w_sum += w;
        }
        if w_sum > 0.0 {
            mean /= w_sum;
            var_within /= w_sum;
        }
        // Law of total variance: within-model variance + between-model disagreement.
        let mut var_between = 0.0;
        for (i, &(_, m)) in per_model.iter().enumerate() {
            let w = self.weights.get(i).copied().unwrap_or(0.0) / w_sum.max(1e-9);
            var_between += w * (m - mean).powi(2);
        }
        let total_sd = (var_within + var_between).max(1e-6).sqrt();
        (mean, total_sd, per_model)
    }
}

/// Euclidean projection onto the probability simplex `{w >= 0, sum w = 1}` (Duchi et al., 2008).
fn project_simplex(v: &mut [f64]) {
    let mut u = v.to_vec();
    u.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
    let mut cssv = 0.0;
    let mut rho = 0usize;
    for (i, &val) in u.iter().enumerate() {
        cssv += val;
        if val - (cssv - 1.0) / (i + 1) as f64 > 0.0 {
            rho = i;
        }
    }
    let theta = (u[..=rho].iter().sum::<f64>() - 1.0) / (rho + 1) as f64;
    for x in v.iter_mut() {
        *x = (*x - theta).max(0.0);
    }
}
