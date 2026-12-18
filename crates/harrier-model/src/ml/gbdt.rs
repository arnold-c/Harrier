//! Pure-Rust Gradient-Boosted Regression Trees (GBDT) + unified `ForecastModel`
//! and ONNX-ready model descriptor.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::library::LoadVector;
use crate::ml::features::lagged_load_features;
use crate::response::{DailyHistory, ObservationKind, ResponseModel};

/// Unified forecast interface implemented by mechanistic, statistical, GBDT, and ONNX models.
pub trait ForecastModel: Send + Sync {
    fn model_id(&self) -> &str;

    /// Predicts `(mean, sd)` at `horizon_offset` days after `history.last()` under `planned_loads`.
    fn forecast(
        &self,
        history: &[DailyHistory],
        planned_loads: &[LoadVector],
        horizon_offset: usize,
    ) -> (f64, f64);
}

/// Blanket adapter: any `ResponseModel` is automatically a `ForecastModel`!
impl<T: ResponseModel + ?Sized> ForecastModel for T {
    fn model_id(&self) -> &str {
        self.name()
    }

    fn forecast(
        &self,
        history: &[DailyHistory],
        planned_loads: &[LoadVector],
        horizon_offset: usize,
    ) -> (f64, f64) {
        self.predict(history, planned_loads, horizon_offset)
    }
}

/// ONNX-ready artifact descriptor for externally trained Stage 2/3 models
/// (e.g. offline Python/Julia GBDT or pooled sequence models loaded via `ort`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct OnnxModelDescriptor {
    pub id: String,
    pub target: String,
    pub version: u32,
    pub artifact_path: String,
    pub fallback_mean: f64,
    pub fallback_sd: f64,
}

impl ForecastModel for OnnxModelDescriptor {
    fn model_id(&self) -> &str {
        &self.id
    }

    fn forecast(
        &self,
        _history: &[DailyHistory],
        _planned_loads: &[LoadVector],
        _horizon_offset: usize,
    ) -> (f64, f64) {
        // Offline ONNX runtime (`ort`) plugs in here when an external .onnx artifact is supplied.
        (self.fallback_mean, self.fallback_sd)
    }
}

/// One node of a binary regression tree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum TreeNode {
    Leaf {
        value: f64,
    },
    Split {
        feature: usize,
        threshold: f64,
        left: Box<TreeNode>,
        right: Box<TreeNode>,
    },
}

impl TreeNode {
    pub fn predict(&self, x: &[f64]) -> f64 {
        match self {
            TreeNode::Leaf { value } => *value,
            TreeNode::Split {
                feature,
                threshold,
                left,
                right,
            } => {
                let v = x.get(*feature).copied().unwrap_or(0.0);
                if v <= *threshold {
                    left.predict(x)
                } else {
                    right.predict(x)
                }
            }
        }
    }
}

/// Hyperparameters for pure-Rust GBDT training.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
pub struct GbdtConfig {
    pub n_trees: usize,
    pub max_depth: usize,
    pub learning_rate: f64,
    pub l2_lambda: f64,
    pub min_samples_leaf: usize,
}

impl Default for GbdtConfig {
    fn default() -> Self {
        Self {
            n_trees: 40,
            max_depth: 3,
            learning_rate: 0.10,
            l2_lambda: 2.0,
            min_samples_leaf: 3,
        }
    }
}

/// Pure-Rust Gradient-Boosted Decision Tree regressor trained on lagged load + interaction features.
/// Captures nonlinear effects (such as durability / overload saturation) offline with zero native deps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GbdtForecastModel {
    pub id: String,
    pub base_value: f64,
    pub learning_rate: f64,
    pub trees: Vec<TreeNode>,
    pub residual_sd: f64,
}

impl GbdtForecastModel {
    /// Trains a deterministic GBDT regressor on exact observations in `history`.
    pub fn fit(history: &[DailyHistory], cfg: &GbdtConfig) -> Self {
        let loads: Vec<LoadVector> = history.iter().map(|d| d.load).collect();
        let mut xs: Vec<Vec<f64>> = Vec::new();
        let mut ys: Vec<f64> = Vec::new();

        for (i, day) in history.iter().enumerate() {
            for obs in &day.observations {
                if obs.kind == ObservationKind::Exact {
                    let mut feat = lagged_load_features(&loads, i);
                    feat.push(day.readiness_fatigue_z.unwrap_or(0.0));
                    xs.push(feat);
                    ys.push(obs.value);
                }
            }
        }

        Self::fit_xy("gbdt_rust", &xs, &ys, cfg)
    }

    /// Trains directly on `(X, y)` matrices (useful for dense multi-label targets like HR@power,
    /// decoupling, RPE/work, or next-morning HRV).
    pub fn fit_xy(id: impl Into<String>, xs: &[Vec<f64>], ys: &[f64], cfg: &GbdtConfig) -> Self {
        let id = id.into();
        let n = ys.len().min(xs.len());
        if n == 0 {
            return Self {
                id,
                base_value: 0.0,
                learning_rate: cfg.learning_rate,
                trees: Vec::new(),
                residual_sd: 10.0,
            };
        }
        let base_value = ys[..n].iter().sum::<f64>() / n as f64;
        if n < cfg.min_samples_leaf * 2 {
            let var = ys[..n]
                .iter()
                .map(|&y| (y - base_value).powi(2))
                .sum::<f64>()
                / n.max(1) as f64;
            return Self {
                id,
                base_value,
                learning_rate: cfg.learning_rate,
                trees: Vec::new(),
                residual_sd: var.sqrt().max(2.0),
            };
        }

        let mut preds = vec![base_value; n];
        let mut trees = Vec::with_capacity(cfg.n_trees);
        let indices: Vec<usize> = (0..n).collect();

        for _ in 0..cfg.n_trees {
            let residuals: Vec<f64> = (0..n).map(|i| ys[i] - preds[i]).collect();
            let tree = build_tree(
                xs,
                &residuals,
                &indices,
                0,
                cfg.max_depth,
                cfg.min_samples_leaf,
                cfg.l2_lambda,
            );
            for i in 0..n {
                preds[i] += cfg.learning_rate * tree.predict(&xs[i]);
            }
            trees.push(tree);
        }

        let sse: f64 = (0..n).map(|i| (ys[i] - preds[i]).powi(2)).sum();
        // Slight inflation for finite-sample optimism on training residuals.
        let dof = (n as f64 - (cfg.n_trees as f64 * 0.25)).max(1.0);
        let residual_sd = (sse / dof).sqrt().max(1.5);

        Self {
            id,
            base_value,
            learning_rate: cfg.learning_rate,
            trees,
            residual_sd,
        }
    }

    pub fn predict_vec(&self, x: &[f64]) -> f64 {
        let mut y = self.base_value;
        for t in &self.trees {
            y += self.learning_rate * t.predict(x);
        }
        y
    }
}

impl ForecastModel for GbdtForecastModel {
    fn model_id(&self) -> &str {
        &self.id
    }

    fn forecast(
        &self,
        history: &[DailyHistory],
        planned_loads: &[LoadVector],
        horizon_offset: usize,
    ) -> (f64, f64) {
        let mut all_loads: Vec<LoadVector> = history.iter().map(|d| d.load).collect();
        for d in 0..=horizon_offset {
            all_loads.push(
                planned_loads
                    .get(d)
                    .copied()
                    .unwrap_or_else(LoadVector::zero),
            );
        }
        if all_loads.is_empty() {
            return (self.base_value, self.residual_sd);
        }
        let mut feat = lagged_load_features(&all_loads, all_loads.len() - 1);
        let last_z = history
            .last()
            .and_then(|d| d.readiness_fatigue_z)
            .unwrap_or(0.0);
        feat.push(last_z);
        (self.predict_vec(&feat), self.residual_sd)
    }
}

fn build_tree(
    xs: &[Vec<f64>],
    residuals: &[f64],
    indices: &[usize],
    depth: usize,
    max_depth: usize,
    min_leaf: usize,
    lambda: f64,
) -> TreeNode {
    let n = indices.len();
    let sum_g: f64 = indices.iter().map(|&i| residuals[i]).sum();
    let leaf_val = sum_g / (n as f64 + lambda);

    if depth >= max_depth || n < min_leaf * 2 {
        return TreeNode::Leaf { value: leaf_val };
    }

    let n_feat = xs[indices[0]].len();
    let parent_gain = (sum_g * sum_g) / (n as f64 + lambda);

    let mut best_gain = 1e-6;
    let mut best_feat = 0usize;
    let mut best_thresh = 0.0f64;

    for f in 0..n_feat {
        let mut pairs: Vec<(f64, f64)> =
            indices.iter().map(|&i| (xs[i][f], residuals[i])).collect();
        pairs.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));

        let mut left_sum = 0.0;
        let mut left_n = 0usize;
        for k in 0..n - 1 {
            left_sum += pairs[k].1;
            left_n += 1;
            let right_n = n - left_n;
            if left_n < min_leaf || right_n < min_leaf {
                continue;
            }
            // Only split between distinct feature values.
            if (pairs[k + 1].0 - pairs[k].0).abs() <= 1e-12 {
                continue;
            }
            let right_sum = sum_g - left_sum;
            let gain = (left_sum * left_sum) / (left_n as f64 + lambda)
                + (right_sum * right_sum) / (right_n as f64 + lambda)
                - parent_gain;
            if gain > best_gain {
                best_gain = gain;
                best_feat = f;
                best_thresh = 0.5 * (pairs[k].0 + pairs[k + 1].0);
            }
        }
    }

    if best_gain <= 1e-6 {
        return TreeNode::Leaf { value: leaf_val };
    }

    let mut left_idx = Vec::new();
    let mut right_idx = Vec::new();
    for &i in indices {
        if xs[i][best_feat] <= best_thresh {
            left_idx.push(i);
        } else {
            right_idx.push(i);
        }
    }
    if left_idx.len() < min_leaf || right_idx.len() < min_leaf {
        return TreeNode::Leaf { value: leaf_val };
    }

    TreeNode::Split {
        feature: best_feat,
        threshold: best_thresh,
        left: Box::new(build_tree(
            xs,
            residuals,
            &left_idx,
            depth + 1,
            max_depth,
            min_leaf,
            lambda,
        )),
        right: Box::new(build_tree(
            xs,
            residuals,
            &right_idx,
            depth + 1,
            max_depth,
            min_leaf,
            lambda,
        )),
    }
}
