//! Linear Kalman filter, Rauch–Tung–Striebel smoother, coupled CP/W′/Pmax curve
//! Extended Kalman Filter, and shared-muscle multi-lift strength filter.

use nalgebra::{Matrix3, SMatrix, SVector, Vector3};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::capacity::state::{KalmanState, StateParams, cp_curve_jacobian, cp_curve_predict};

/// One day's recorded forward-filter step, needed by the RTS backward smoother.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FilterStep {
    pub predicted: KalmanState,
    pub filtered: KalmanState,
    pub load_w: f64,
    pub gap_days: f64,
}

/// Predicts state one day forward under scalar daily impulse `load_w`.
pub fn predict_step(state: &KalmanState, params: &StateParams, load_w: f64, gap_days: f64) -> KalmanState {
    let phi = params.transition_matrix();
    let b = params.control_vector();
    let q = params.process_noise_matrix(gap_days);

    let m_next = phi * state.mean_vec() + b * load_w;
    let p_next = phi * state.cov_mat() * phi.transpose() + q;
    let p_sym = 0.5 * (p_next + p_next.transpose());
    KalmanState::from_nalgebra(m_next, p_sym)
}

/// Exact Gaussian Kalman measurement update on `p_t = H x_t + eps`, `eps ~ N(0, noise_sd^2)`.
/// Returns `(updated_state, innovation, innovation_sd)`.
pub fn update_exact(
    state: &KalmanState,
    params: &StateParams,
    y: f64,
    noise_sd: f64,
) -> (KalmanState, f64, f64) {
    let h = params.obs_vector();
    update_linear_obs(state, h, y, noise_sd)
}

/// Generic scalar linear observation update `y = h^T x + eps`, `eps ~ N(0, noise_sd^2)`.
/// Also used by Phase 4 readiness fatigue observations (`h = [0, 0, readiness_weight]`).
pub fn update_linear_obs(
    state: &KalmanState,
    h: Vector3<f64>,
    y: f64,
    noise_sd: f64,
) -> (KalmanState, f64, f64) {
    let m = state.mean_vec();
    let p = state.cov_mat();
    let r = (noise_sd.max(1e-6)).powi(2);

    let y_hat = h.dot(&m);
    let innov = y - y_hat;
    let s = ((h.transpose() * p * h)[0] + r).max(1e-12);
    let k = (p * h) / s;

    let m_new = m + k * innov;
    // Joseph form for numerical stability and positive semi-definiteness:
    // P_new = (I - K H) P (I - K H)^T + K R K^T
    let i_kh = Matrix3::identity() - k * h.transpose();
    let p_new = i_kh * p * i_kh.transpose() + (k * k.transpose()) * r;
    let p_sym = 0.5 * (p_new + p_new.transpose());

    (KalmanState::from_nalgebra(m_new, p_sym), innov, s.sqrt())
}

/// Forecasts `(mean, sd)` for every day of a planned scalar load sequence.
pub fn forecast_sequence(
    initial: &KalmanState,
    params: &StateParams,
    daily_loads: &[f64],
) -> Vec<(f64, f64)> {
    let mut cur = initial.clone();
    let mut out = Vec::with_capacity(daily_loads.len());
    let mut gap = 0.0;
    for &w in daily_loads {
        if w <= 1e-9 {
            gap += 1.0;
        } else {
            gap = 0.0;
        }
        cur = predict_step(&cur, params, w, gap);
        out.push(cur.predicted_capacity(params));
    }
    out
}

/// Exact analytical sensitivity `d p_{T} / d w_d` of predicted capacity on day `target_day`
/// (0-indexed from tomorrow) to daily load `w_d` on day `d <= target_day`.
pub fn load_sensitivity(params: &StateParams, target_day: usize, day: usize) -> f64 {
    if day > target_day {
        return 0.0;
    }
    let lag = (target_day - day) as f64;
    let df = (-lag / params.tau1.max(1.0)).exp();
    let da = (-lag / params.tau2.max(0.5)).exp();
    params.k1 * df - params.k2 * da
}

/// Rauch–Tung–Striebel backward smoother over filtered steps.
/// Never smooths across indices listed in `epoch_breaks` (an epoch break at index `t`
/// disconnects `t - 1` from `t`).
pub fn rts_smoother(
    steps: &[FilterStep],
    params: &StateParams,
    epoch_breaks: &[usize],
) -> Vec<KalmanState> {
    let n = steps.len();
    if n == 0 {
        return Vec::new();
    }
    let phi = params.transition_matrix();
    let mut smoothed: Vec<KalmanState> = steps.iter().map(|s| s.filtered.clone()).collect();

    for t in (0..n - 1).rev() {
        // Do not smooth across an epoch boundary starting at t + 1.
        if epoch_breaks.contains(&(t + 1)) {
            continue;
        }
        let p_filt = steps[t].filtered.cov_mat();
        let p_pred_next = steps[t + 1].predicted.cov_mat();
        let Some(p_pred_inv) = p_pred_next.try_inverse() else {
            continue;
        };
        let gain = p_filt * phi.transpose() * p_pred_inv;
        let m_s = steps[t].filtered.mean_vec()
            + gain * (smoothed[t + 1].mean_vec() - steps[t + 1].predicted.mean_vec());
        let p_s = p_filt + gain * (smoothed[t + 1].cov_mat() - p_pred_next) * gain.transpose();
        let p_sym = 0.5 * (p_s + p_s.transpose());
        smoothed[t] = KalmanState::from_nalgebra(m_s, p_sym);
    }

    smoothed
}

/// Coupled 9-state Extended Kalman Filter tracking `(CP, W′, Pmax)` jointly so
/// short (e.g. 3-min) and long (e.g. 20-min) efforts update the same CP curve.
///
/// State vector layout: `[b_cp, F_cp, A_cp, b_wp, F_wp, A_wp, b_pm, F_pm, A_pm]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CpCurveState {
    pub mean: Vec<f64>,
    pub cov: Vec<f64>, // 9x9 row-major
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
pub struct CpCurveEstimate {
    pub cp: f64,
    pub cp_sd: f64,
    pub w_prime: f64,
    pub w_prime_sd: f64,
    pub pmax: f64,
    pub pmax_sd: f64,
}

impl CpCurveState {
    pub fn initial(cp: f64, cp_sd: f64, w_prime: f64, wp_sd: f64, pmax: f64, pm_sd: f64) -> Self {
        let mean = vec![cp, 0.0, 0.0, w_prime, 0.0, 0.0, pmax, 0.0, 0.0];
        let mut cov = vec![0.0; 81];
        let diag = [
            cp_sd * cp_sd,
            1.0,
            1.0,
            wp_sd * wp_sd,
            1.0,
            1.0,
            pm_sd * pm_sd,
            1.0,
            1.0,
        ];
        for (i, v) in diag.into_iter().enumerate() {
            cov[i * 9 + i] = v;
        }
        Self { mean, cov }
    }

    fn as_vec(&self) -> SVector<f64, 9> {
        SVector::<f64, 9>::from_column_slice(&self.mean)
    }

    fn as_mat(&self) -> SMatrix<f64, 9, 9> {
        SMatrix::<f64, 9, 9>::from_row_slice(&self.cov)
    }

    fn from_nalgebra(m: SVector<f64, 9>, p: SMatrix<f64, 9, 9>) -> Self {
        let mut cov = Vec::with_capacity(81);
        for r in 0..9 {
            for c in 0..9 {
                cov.push(p[(r, c)]);
            }
        }
        Self {
            mean: m.as_slice().to_vec(),
            cov,
        }
    }

    pub fn predict_day(
        &self,
        params: &[StateParams; 3],
        loads: [f64; 3],
        gap_days: f64,
    ) -> Self {
        let mut phi = SMatrix::<f64, 9, 9>::zeros();
        let mut b = SVector::<f64, 9>::zeros();
        let mut q = SMatrix::<f64, 9, 9>::zeros();
        for blk in 0..3 {
            let off = blk * 3;
            let p3 = params[blk].transition_matrix();
            let q3 = params[blk].process_noise_matrix(gap_days);
            for r in 0..3 {
                for c in 0..3 {
                    phi[(off + r, off + c)] = p3[(r, c)];
                    q[(off + r, off + c)] = q3[(r, c)];
                }
            }
            b[off + 1] = loads[blk];
            b[off + 2] = loads[blk];
        }
        let m_next = phi * self.as_vec() + b;
        let p_next = phi * self.as_mat() * phi.transpose() + q;
        let p_sym = 0.5 * (p_next + p_next.transpose());
        Self::from_nalgebra(m_next, p_sym)
    }

    pub fn estimate(&self, params: &[StateParams; 3]) -> CpCurveEstimate {
        let m = self.as_vec();
        let p = self.as_mat();
        let eval_block = |blk: usize| -> (f64, f64) {
            let off = blk * 3;
            let h = params[blk].obs_vector();
            let val = h[0] * m[off] + h[1] * m[off + 1] + h[2] * m[off + 2];
            let sub = p.fixed_view::<3, 3>(off, off);
            let var = (h.transpose() * sub * h)[0].max(1e-12);
            (val, var.sqrt())
        };
        let (cp, cp_sd) = eval_block(0);
        let (w_prime, w_prime_sd) = eval_block(1);
        let (pmax, pmax_sd) = eval_block(2);
        CpCurveEstimate {
            cp: cp.max(50.0),
            cp_sd,
            w_prime: w_prime.max(1000.0),
            w_prime_sd,
            pmax: pmax.max(cp + 100.0),
            pmax_sd,
        }
    }

    /// Predicts best power `(mean, sd)` at an arbitrary `duration_s` from the joint curve state.
    pub fn predict_duration(&self, params: &[StateParams; 3], duration_s: f64) -> (f64, f64) {
        let est = self.estimate(params);
        let pred = cp_curve_predict(est.cp, est.w_prime, Some(est.pmax), duration_s);
        let h = self.duration_obs_vec(params, duration_s);
        let var = (h.transpose() * self.as_mat() * h)[0].max(1e-12);
        (pred, var.sqrt())
    }

    fn duration_obs_vec(&self, params: &[StateParams; 3], duration_s: f64) -> SVector<f64, 9> {
        let est = self.estimate(params);
        let jac = cp_curve_jacobian(est.cp, est.w_prime, Some(est.pmax), duration_s);
        let mut h = SVector::<f64, 9>::zeros();
        for blk in 0..3 {
            let off = blk * 3;
            let hb = params[blk].obs_vector();
            h[off] = jac[blk] * hb[0];
            h[off + 1] = jac[blk] * hb[1];
            h[off + 2] = jac[blk] * hb[2];
        }
        h
    }

    /// Updates the coupled `(CP, W′, Pmax)` state from an effort of `power_w` held for `duration_s`.
    pub fn update_effort(
        &self,
        params: &[StateParams; 3],
        duration_s: f64,
        power_w: f64,
        noise_sd: f64,
    ) -> (Self, f64, f64) {
        let est = self.estimate(params);
        let y_hat = cp_curve_predict(est.cp, est.w_prime, Some(est.pmax), duration_s);
        let h = self.duration_obs_vec(params, duration_s);
        let m = self.as_vec();
        let p = self.as_mat();
        let r = noise_sd.max(1e-4).powi(2);

        let innov = power_w - y_hat;
        let s = ((h.transpose() * p * h)[0] + r).max(1e-12);
        let k = (p * h) / s;
        let m_new = m + k * innov;
        let i_kh = SMatrix::<f64, 9, 9>::identity() - k * h.transpose();
        let p_new = i_kh * p * i_kh.transpose() + (k * k.transpose()) * r;
        let p_sym = 0.5 * (p_new + p_new.transpose());
        (Self::from_nalgebra(m_new, p_sym), innov, s.sqrt())
    }
}

/// Shared-muscle strength model for two correlated lifts (e.g. Back Squat and Deadlift).
/// State layout: `[shared_b, shared_F, shared_A, lift0_b, lift1_b]`.
/// Training either lift drives `shared_F` and `shared_A`, so updating lift 0 moves lift 1 a little!
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SharedStrengthPair {
    pub lift_names: [String; 2],
    pub shared_share: f64,
    pub mean: Vec<f64>, // 5
    pub cov: Vec<f64>,  // 5x5
}

impl SharedStrengthPair {
    pub fn new(
        lift0: impl Into<String>,
        e1rm0: f64,
        lift1: impl Into<String>,
        e1rm1: f64,
        shared_share: f64,
        prior_sd: f64,
    ) -> Self {
        let share = shared_share.clamp(0.1, 0.9);
        let avg = 0.5 * (e1rm0 + e1rm1);
        let shared_b = avg * share;
        let b0 = e1rm0 - shared_b;
        let b1 = e1rm1 - shared_b;
        let mean = vec![shared_b, 0.0, 0.0, b0, b1];
        let mut cov = vec![0.0; 25];
        let v_shared = (prior_sd * share).powi(2);
        let v_spec = (prior_sd * (1.0 - share)).powi(2);
        let diag = [v_shared, 1.0, 1.0, v_spec, v_spec];
        for (i, v) in diag.into_iter().enumerate() {
            cov[i * 5 + i] = v;
        }
        Self {
            lift_names: [lift0.into(), lift1.into()],
            shared_share: share,
            mean,
            cov,
        }
    }

    fn as_vec(&self) -> SVector<f64, 5> {
        SVector::<f64, 5>::from_column_slice(&self.mean)
    }

    fn as_mat(&self) -> SMatrix<f64, 5, 5> {
        SMatrix::<f64, 5, 5>::from_row_slice(&self.cov)
    }

    fn from_nalgebra(&self, m: SVector<f64, 5>, p: SMatrix<f64, 5, 5>) -> Self {
        let mut cov = Vec::with_capacity(25);
        for r in 0..5 {
            for c in 0..5 {
                cov.push(p[(r, c)]);
            }
        }
        Self {
            lift_names: self.lift_names.clone(),
            shared_share: self.shared_share,
            mean: m.as_slice().to_vec(),
            cov,
        }
    }

    pub fn predict_day(&self, params: &StateParams, leg_load: f64, gap_days: f64) -> Self {
        let mut phi = SMatrix::<f64, 5, 5>::identity();
        phi[(1, 1)] = params.decay_f();
        phi[(2, 2)] = params.decay_a();
        let b = SVector::<f64, 5>::new(0.0, leg_load, leg_load, 0.0, 0.0);
        let qb = params.process_noise_b + params.gap_noise_per_day * gap_days.max(0.0);
        let mut q = SMatrix::<f64, 5, 5>::zeros();
        q[(0, 0)] = (qb * self.shared_share).powi(2);
        q[(1, 1)] = params.process_noise_f.powi(2);
        q[(2, 2)] = params.process_noise_a.powi(2);
        q[(3, 3)] = (qb * (1.0 - self.shared_share)).powi(2);
        q[(4, 4)] = (qb * (1.0 - self.shared_share)).powi(2);

        let m_next = phi * self.as_vec() + b;
        let p_next = phi * self.as_mat() * phi.transpose() + q;
        let p_sym = 0.5 * (p_next + p_next.transpose());
        self.from_nalgebra(m_next, p_sym)
    }

    fn obs_vec(lift_idx: usize, params: &StateParams) -> SVector<f64, 5> {
        let mut h = SVector::<f64, 5>::new(1.0, params.k1, -params.k2, 0.0, 0.0);
        h[3 + lift_idx.min(1)] = 1.0;
        h
    }

    pub fn predict_lift(&self, lift_idx: usize, params: &StateParams) -> (f64, f64) {
        let h = Self::obs_vec(lift_idx, params);
        let mean = h.dot(&self.as_vec());
        let var = (h.transpose() * self.as_mat() * h)[0].max(1e-12);
        (mean, var.sqrt())
    }

    pub fn update_lift(
        &self,
        lift_idx: usize,
        params: &StateParams,
        e1rm_obs: f64,
        noise_sd: f64,
    ) -> Self {
        let h = Self::obs_vec(lift_idx, params);
        let m = self.as_vec();
        let p = self.as_mat();
        let r = noise_sd.max(1e-4).powi(2);
        let innov = e1rm_obs - h.dot(&m);
        let s = ((h.transpose() * p * h)[0] + r).max(1e-12);
        let k = (p * h) / s;
        let m_new = m + k * innov;
        let i_kh = SMatrix::<f64, 5, 5>::identity() - k * h.transpose();
        let p_new = i_kh * p * i_kh.transpose() + (k * k.transpose()) * r;
        let p_sym = 0.5 * (p_new + p_new.transpose());
        self.from_nalgebra(m_new, p_sym)
    }
}
