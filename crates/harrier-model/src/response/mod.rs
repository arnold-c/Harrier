//! Swappable dose–response models:
//! 1. Linear fitness–fatigue per capacity (default)
//! 2. Multi-input weighted mix of all 6 load channels
//! 3. Busso (2003) variable fatigue gain with iterative re-linearisation
//! 4. Pure-Rust coordinate-descent Elastic Net on lagged load channels (Imbach et al., 2022)

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::capacity::{
    KalmanState, StateParams, load_sensitivity, predict_step, update_exact, update_observation,
};
use crate::library::LoadVector;

/// Kind of observation used by response models, likelihood, and backtests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ObservationKind {
    Exact,
    LowerBound,
    UpperBound,
    SubMaximal,
}

/// One dated observation of a scalar capacity (e.g., CP, 20-min power, or e1RM).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct CapacityObservation {
    pub date: NaiveDate,
    pub value: f64,
    pub kind: ObservationKind,
    pub rpe: Option<f64>,
    pub rir: Option<f64>,
    /// Optional explicit observation noise SD override (otherwise model's `obs_noise_sd` is used).
    pub noise_sd: Option<f64>,
    /// Optional power-meter / device identifier for calibration offset tracking (Phase 3).
    pub device_id: Option<String>,
    /// Optional duration in seconds (for CP-curve efforts).
    pub duration_s: Option<f64>,
}

/// One day of historical training load and optional observations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DailyHistory {
    pub date: NaiveDate,
    pub load: LoadVector,
    pub observations: Vec<CapacityObservation>,
    /// Optional readiness fatigue z-score observation (Phase 4): positive = fatigued.
    pub readiness_fatigue_z: Option<f64>,
}

/// Linearised view of a response model consumed by the MILP planner.
/// `day_channel_weights[d][c]` is the marginal change in goal-date predicted capacity
/// per unit of load channel `c` added on planned day `d`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinearisedView {
    pub day_channel_weights: Vec<[f64; 6]>,
    pub baseline_forecast: f64,
    pub baseline_sd: f64,
}

/// Common trait for swappable mechanistic and statistical dose–response models.
pub trait ResponseModel: Send + Sync {
    fn name(&self) -> &'static str;

    /// Forecasts `(mean, sd)` at `horizon_offset` days after `history.last()`
    /// under `planned_loads` (where `horizon_offset < planned_loads.len()`, or if
    /// `horizon_offset >= planned_loads.len()`, assumes zero load after `planned_loads`).
    fn predict(
        &self,
        history: &[DailyHistory],
        planned_loads: &[LoadVector],
        horizon_offset: usize,
    ) -> (f64, f64);

    /// Returns a linearised sensitivity matrix around `planned_loads` for the MILP planner.
    fn linearised_view(
        &self,
        history: &[DailyHistory],
        planned_loads: &[LoadVector],
        horizon_offset: usize,
    ) -> LinearisedView;
}

/// 1. Default linear single-channel (or fixed-weight) fitness–fatigue Kalman model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinearResponseModel {
    pub params: StateParams,
    pub prior_mean: f64,
    pub prior_sd: f64,
}

impl LinearResponseModel {
    pub fn new(params: StateParams, prior_mean: f64, prior_sd: f64) -> Self {
        Self {
            params,
            prior_mean,
            prior_sd,
        }
    }

    pub fn filter_history(&self, history: &[DailyHistory]) -> KalmanState {
        let mut state = KalmanState::initial(self.prior_mean, self.prior_sd);
        let mut gap = 0.0;
        for day in history {
            let w = day.load.dot(&self.params.load_weights);
            if w <= 1e-9 {
                gap += 1.0;
            } else {
                gap = 0.0;
            }
            state = predict_step(&state, &self.params, w, gap);
            for obs in &day.observations {
                let sd = obs.noise_sd.unwrap_or(self.params.obs_noise_sd);
                let (next, _, _) =
                    update_observation(&state, &self.params, obs.value, obs.kind, sd, Some(4.0));
                state = next;
            }
        }
        state
    }
}

impl ResponseModel for LinearResponseModel {
    fn name(&self) -> &'static str {
        "linear_ff"
    }

    fn predict(
        &self,
        history: &[DailyHistory],
        planned_loads: &[LoadVector],
        horizon_offset: usize,
    ) -> (f64, f64) {
        let mut state = self.filter_history(history);
        let mut gap = 0.0;
        for d in 0..=horizon_offset {
            let w = planned_loads
                .get(d)
                .map(|lv| lv.dot(&self.params.load_weights))
                .unwrap_or(0.0);
            if w <= 1e-9 {
                gap += 1.0;
            } else {
                gap = 0.0;
            }
            state = predict_step(&state, &self.params, w, gap);
        }
        state.predicted_capacity(&self.params)
    }

    fn linearised_view(
        &self,
        history: &[DailyHistory],
        planned_loads: &[LoadVector],
        horizon_offset: usize,
    ) -> LinearisedView {
        let zero_loads = vec![LoadVector::zero(); planned_loads.len()];
        let (baseline_forecast, baseline_sd) = self.predict(history, &zero_loads, horizon_offset);
        let mut day_channel_weights = Vec::with_capacity(planned_loads.len());
        for d in 0..planned_loads.len() {
            let sens = load_sensitivity(&self.params, horizon_offset, d);
            let mut ch = [0.0; 6];
            for c in 0..6 {
                ch[c] = sens * self.params.load_weights[c];
            }
            day_channel_weights.push(ch);
        }
        LinearisedView {
            day_channel_weights,
            baseline_forecast,
            baseline_sd,
        }
    }
}

/// 2. Multi-input response model: weighted mix of all 6 load channels with learned cross-weights.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MultiInputResponseModel {
    pub inner: LinearResponseModel,
    /// Prior mean on the 6 channel weights (favours the primary matching channel).
    pub channel_prior: [f64; 6],
}

impl MultiInputResponseModel {
    pub fn new(
        params: StateParams,
        prior_mean: f64,
        prior_sd: f64,
        channel_prior: [f64; 6],
    ) -> Self {
        Self {
            inner: LinearResponseModel::new(params, prior_mean, prior_sd),
            channel_prior,
        }
    }

    /// Fits cross-channel weights by ridge-regularised regression of Kalman innovations on
    /// per-channel filtered fitness/fatigue differences, shrinking back toward `channel_prior`.
    pub fn fit_channel_weights(&mut self, history: &[DailyHistory], prior_strength: f64) {
        let mut design: Vec<[f64; 6]> = Vec::new();
        let mut targets: Vec<f64> = Vec::new();
        let df = self.inner.params.decay_f();
        let da = self.inner.params.decay_a();

        let mut f_ch = [0.0f64; 6];
        let mut a_ch = [0.0f64; 6];
        let mut obs_vals = Vec::new();

        for day in history {
            let arr = day.load.as_array();
            for c in 0..6 {
                f_ch[c] = df * f_ch[c] + arr[c];
                a_ch[c] = da * a_ch[c] + arr[c];
            }
            for obs in &day.observations {
                if obs.kind == ObservationKind::Exact {
                    let mut row = [0.0; 6];
                    for c in 0..6 {
                        row[c] = self.inner.params.k1 * f_ch[c] - self.inner.params.k2 * a_ch[c];
                    }
                    design.push(row);
                    targets.push(obs.value);
                    obs_vals.push(obs.value);
                }
            }
        }
        if design.len() < 4 {
            return;
        }
        let mean_y = obs_vals.iter().sum::<f64>() / obs_vals.len() as f64;
        // Normal equations (X^T X + lambda I) w = X^T (y - b) + lambda w_prior
        let mut ata = nalgebra::SMatrix::<f64, 6, 6>::zeros();
        let mut atb = nalgebra::SVector::<f64, 6>::zeros();
        for (row, &y) in design.iter().zip(&targets) {
            let yc = y - self.inner.prior_mean.min(mean_y);
            for i in 0..6 {
                atb[i] += row[i] * yc;
                for j in 0..6 {
                    ata[(i, j)] += row[i] * row[j];
                }
            }
        }
        let lam = prior_strength.max(1e-2);
        for i in 0..6 {
            ata[(i, i)] += lam;
            atb[i] += lam * self.channel_prior[i];
        }
        if let Some(w) = ata.lu().solve(&atb) {
            let mut weights = [0.0; 6];
            for i in 0..6 {
                // Keep cross-weights non-negative and bounded.
                weights[i] = w[i].clamp(0.0, 2.0);
            }
            if weights.iter().sum::<f64>() > 0.05 {
                self.inner.params.load_weights = weights;
            }
        }
    }
}

impl ResponseModel for MultiInputResponseModel {
    fn name(&self) -> &'static str {
        "multi_input_ff"
    }

    fn predict(
        &self,
        history: &[DailyHistory],
        planned_loads: &[LoadVector],
        horizon_offset: usize,
    ) -> (f64, f64) {
        self.inner.predict(history, planned_loads, horizon_offset)
    }

    fn linearised_view(
        &self,
        history: &[DailyHistory],
        planned_loads: &[LoadVector],
        horizon_offset: usize,
    ) -> LinearisedView {
        self.inner
            .linearised_view(history, planned_loads, horizon_offset)
    }
}

/// 3. Busso (2003) variable fatigue dose–response model.
///
/// Fatigue gain grows with recent cumulative load `S_t`:
/// `S_t = exp(-1/tau3) S_{t-1} + w_t`
/// `k2_eff(t) = k2 + k3 * S_t`
///
/// Nonlinear, so `linearised_view` evaluates the local Jacobian along the current
/// planned load trajectory; the planner iterates up to 3 rounds until fixed point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BussoVariableFatigueModel {
    pub params: StateParams,
    pub prior_mean: f64,
    pub prior_sd: f64,
    /// Fatigue-gain escalation coefficient `k3 >= 0`.
    pub k3: f64,
    /// Time constant `tau3` (days) for recent-load fatigue escalation.
    pub tau3: f64,
}

impl BussoVariableFatigueModel {
    pub fn new(params: StateParams, prior_mean: f64, prior_sd: f64, k3: f64, tau3: f64) -> Self {
        Self {
            params,
            prior_mean,
            prior_sd,
            k3: k3.max(0.0),
            tau3: tau3.max(1.0),
        }
    }

    /// Runs the Busso filter over `history`, returning `(state, S_t)`.
    pub fn filter_history(&self, history: &[DailyHistory]) -> (KalmanState, f64) {
        let mut state = KalmanState::initial(self.prior_mean, self.prior_sd);
        let mut s_recent = 0.0;
        let decay3 = (-1.0 / self.tau3).exp();
        let mut gap = 0.0;
        for day in history {
            let w = day.load.dot(&self.params.load_weights);
            s_recent = decay3 * s_recent + w;
            gap = if w <= 1e-9 { gap + 1.0 } else { 0.0 };
            let mut local_params = self.params.clone();
            local_params.k2 = self.params.k2 + self.k3 * s_recent;
            state = predict_step(&state, &local_params, w, gap);
            for obs in &day.observations {
                if obs.kind == ObservationKind::Exact {
                    let sd = obs.noise_sd.unwrap_or(self.params.obs_noise_sd);
                    let (next, _, _) = update_exact(&state, &local_params, obs.value, sd);
                    state = next;
                }
            }
        }
        (state, s_recent)
    }

    fn simulate_future(
        &self,
        mut state: KalmanState,
        mut s_recent: f64,
        planned_loads: &[LoadVector],
        horizon_offset: usize,
    ) -> (f64, f64, Vec<f64>) {
        let decay3 = (-1.0 / self.tau3).exp();
        let mut gap = 0.0;
        let mut k2_trajectory = Vec::with_capacity(horizon_offset + 1);
        for d in 0..=horizon_offset {
            let w = planned_loads
                .get(d)
                .map(|lv| lv.dot(&self.params.load_weights))
                .unwrap_or(0.0);
            s_recent = decay3 * s_recent + w;
            gap = if w <= 1e-9 { gap + 1.0 } else { 0.0 };
            let k2_eff = self.params.k2 + self.k3 * s_recent;
            k2_trajectory.push(k2_eff);
            let mut local = self.params.clone();
            local.k2 = k2_eff;
            state = predict_step(&state, &local, w, gap);
        }
        let mut final_params = self.params.clone();
        final_params.k2 = *k2_trajectory.last().unwrap_or(&self.params.k2);
        let (mean, sd) = state.predicted_capacity(&final_params);
        (mean, sd, k2_trajectory)
    }
}

impl ResponseModel for BussoVariableFatigueModel {
    fn name(&self) -> &'static str {
        "busso_variable_fatigue"
    }

    fn predict(
        &self,
        history: &[DailyHistory],
        planned_loads: &[LoadVector],
        horizon_offset: usize,
    ) -> (f64, f64) {
        let (state, s_recent) = self.filter_history(history);
        let (mean, sd, _) = self.simulate_future(state, s_recent, planned_loads, horizon_offset);
        (mean, sd)
    }

    fn linearised_view(
        &self,
        history: &[DailyHistory],
        planned_loads: &[LoadVector],
        horizon_offset: usize,
    ) -> LinearisedView {
        // Hold the fatigue gain k2(t) at its current trajectory estimate along `planned_loads`,
        // then compute exact finite-difference sensitivities around `planned_loads`.
        let (state, s_recent) = self.filter_history(history);
        let (base_mean, base_sd, _) =
            self.simulate_future(state.clone(), s_recent, planned_loads, horizon_offset);
        let eps = 1.0;
        let mut day_channel_weights = Vec::with_capacity(planned_loads.len());
        for d in 0..planned_loads.len() {
            if d > horizon_offset {
                day_channel_weights.push([0.0; 6]);
                continue;
            }
            let mut perturbed = planned_loads.to_vec();
            let mut ch = [0.0; 6];
            // Compute scalar impulse sensitivity at day d, then project onto channels.
            let primary_ch = self
                .params
                .load_weights
                .iter()
                .enumerate()
                .max_by(|a, b| a.1.partial_cmp(b.1).unwrap_or(std::cmp::Ordering::Equal))
                .map(|(i, _)| i)
                .unwrap_or(0);
            let w_primary = self.params.load_weights[primary_ch].max(1e-6);
            let mut arr = perturbed[d].as_array();
            arr[primary_ch] += eps / w_primary;
            perturbed[d] = LoadVector::from_array(arr);
            let (m_plus, _, _) =
                self.simulate_future(state.clone(), s_recent, &perturbed, horizon_offset);
            let dw = (m_plus - base_mean) / eps;
            for c in 0..6 {
                ch[c] = dw * self.params.load_weights[c];
            }
            day_channel_weights.push(ch);
        }
        LinearisedView {
            day_channel_weights,
            baseline_forecast: base_mean,
            baseline_sd: base_sd,
        }
    }
}

/// 4. Pure-Rust coordinate-descent Elastic Net on lagged load channel averages
/// (3, 7, 14, 28, and 42 days) — statistical benchmark from Imbach et al. (2022).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ElasticNetResponseModel {
    pub windows: Vec<usize>,
    pub intercept: f64,
    pub weights: Vec<f64>,
    pub feature_mean: Vec<f64>,
    pub feature_sd: Vec<f64>,
    pub residual_sd: f64,
    pub alpha: f64,
    pub l1_ratio: f64,
}

impl Default for ElasticNetResponseModel {
    fn default() -> Self {
        let windows = vec![3, 7, 14, 28, 42];
        let n_feat = windows.len() * 6;
        Self {
            windows,
            intercept: 0.0,
            weights: vec![0.0; n_feat],
            feature_mean: vec![0.0; n_feat],
            feature_sd: vec![1.0; n_feat],
            residual_sd: 10.0,
            alpha: 1.0,
            l1_ratio: 0.5,
        }
    }
}

impl ElasticNetResponseModel {
    pub fn lagged_features(loads: &[LoadVector], day_idx: usize, windows: &[usize]) -> Vec<f64> {
        let mut feats = Vec::with_capacity(windows.len() * 6);
        for &w in windows {
            let start = day_idx.saturating_sub(w.saturating_sub(1));
            let count = (day_idx - start + 1).max(1) as f64;
            let mut sum = [0.0f64; 6];
            for lv in &loads[start..=day_idx] {
                let arr = lv.as_array();
                for c in 0..6 {
                    sum[c] += arr[c];
                }
            }
            for c in 0..6 {
                feats.push(sum[c] / count);
            }
        }
        feats
    }

    /// Fits the Elastic Net via deterministic cyclical coordinate descent on exact observations.
    pub fn fit(history: &[DailyHistory], alpha: f64, l1_ratio: f64) -> Self {
        let mut model = Self {
            alpha: alpha.max(1e-4),
            l1_ratio: l1_ratio.clamp(0.0, 1.0),
            ..Self::default()
        };
        let loads: Vec<LoadVector> = history.iter().map(|d| d.load).collect();
        let mut xs: Vec<Vec<f64>> = Vec::new();
        let mut ys: Vec<f64> = Vec::new();

        for (i, day) in history.iter().enumerate() {
            for obs in &day.observations {
                if obs.kind == ObservationKind::Exact {
                    xs.push(Self::lagged_features(&loads, i, &model.windows));
                    ys.push(obs.value);
                }
            }
        }

        let n = ys.len();
        if n == 0 {
            return model;
        }
        let p = model.windows.len() * 6;
        let y_mean = ys.iter().sum::<f64>() / n as f64;
        model.intercept = y_mean;

        if n < 3 {
            model.residual_sd = 10.0;
            return model;
        }

        // Standardise features.
        let mut f_mean = vec![0.0; p];
        let mut f_sd = vec![1.0; p];
        for j in 0..p {
            let m = xs.iter().map(|r| r[j]).sum::<f64>() / n as f64;
            let var = xs.iter().map(|r| (r[j] - m).powi(2)).sum::<f64>() / n as f64;
            f_mean[j] = m;
            f_sd[j] = var.sqrt().max(1e-6);
        }
        let z: Vec<Vec<f64>> = xs
            .iter()
            .map(|r| (0..p).map(|j| (r[j] - f_mean[j]) / f_sd[j]).collect())
            .collect();
        let yc: Vec<f64> = ys.iter().map(|&y| y - y_mean).collect();

        let mut beta = vec![0.0f64; p];
        let mut resid = yc.clone();
        let l1 = model.alpha * model.l1_ratio;
        let l2 = model.alpha * (1.0 - model.l1_ratio);
        let n_f = n as f64;

        for _iter in 0..200 {
            let mut max_delta = 0.0f64;
            for j in 0..p {
                let old = beta[j];
                let mut rho = 0.0;
                let mut z2 = 0.0;
                for i in 0..n {
                    let zij = z[i][j];
                    rho += zij * (resid[i] + old * zij);
                    z2 += zij * zij;
                }
                rho /= n_f;
                z2 /= n_f;
                let new_val = if z2 < 1e-12 {
                    0.0
                } else {
                    soft_threshold(rho, l1) / (z2 + l2)
                };
                let delta = new_val - old;
                if delta.abs() > 1e-12 {
                    beta[j] = new_val;
                    for i in 0..n {
                        resid[i] -= delta * z[i][j];
                    }
                    max_delta = max_delta.max(delta.abs());
                }
            }
            if max_delta < 1e-7 {
                break;
            }
        }

        let mse = resid.iter().map(|r| r * r).sum::<f64>() / (n.saturating_sub(1).max(1) as f64);
        model.weights = beta;
        model.feature_mean = f_mean;
        model.feature_sd = f_sd;
        model.residual_sd = mse.sqrt().max(1.0);
        model
    }

    pub fn predict_features(&self, feats: &[f64]) -> f64 {
        let mut y = self.intercept;
        for j in 0..self.weights.len().min(feats.len()) {
            let z = (feats[j] - self.feature_mean[j]) / self.feature_sd[j].max(1e-6);
            y += self.weights[j] * z;
        }
        y
    }
}

fn soft_threshold(x: f64, lam: f64) -> f64 {
    if x > lam {
        x - lam
    } else if x < -lam {
        x + lam
    } else {
        0.0
    }
}

impl ResponseModel for ElasticNetResponseModel {
    fn name(&self) -> &'static str {
        "elastic_net"
    }

    fn predict(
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
            return (self.intercept, self.residual_sd);
        }
        let feats = Self::lagged_features(&all_loads, all_loads.len() - 1, &self.windows);
        (self.predict_features(&feats), self.residual_sd)
    }

    fn linearised_view(
        &self,
        history: &[DailyHistory],
        planned_loads: &[LoadVector],
        horizon_offset: usize,
    ) -> LinearisedView {
        let zero_loads = vec![LoadVector::zero(); planned_loads.len()];
        let (baseline_forecast, baseline_sd) = self.predict(history, &zero_loads, horizon_offset);
        let mut day_channel_weights = Vec::with_capacity(planned_loads.len());
        for d in 0..planned_loads.len() {
            let mut ch = [0.0; 6];
            if d <= horizon_offset {
                let lag = horizon_offset - d;
                for (wi, &w) in self.windows.iter().enumerate() {
                    if lag < w {
                        for c in 0..6 {
                            let j = wi * 6 + c;
                            ch[c] += self.weights[j] / (self.feature_sd[j].max(1e-6) * w as f64);
                        }
                    }
                }
            }
            day_channel_weights.push(ch);
        }
        LinearisedView {
            day_channel_weights,
            baseline_forecast,
            baseline_sd,
        }
    }
}
