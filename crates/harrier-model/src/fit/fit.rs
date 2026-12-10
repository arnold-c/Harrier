//! Parameter fitting with `argmin` L-BFGS on log-parameters (multi-start)
//! and the iterative `fit_history` loop with Rauch–Tung–Striebel smoothing.

use argmin::core::{CostFunction, Error, Executor, Gradient};
use argmin::solver::linesearch::MoreThuenteLineSearch;
use argmin::solver::quasinewton::LBFGS;
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::capacity::{
    CpCurveEstimate, CpCurveState, StateParams, rts_smoother,
};
use crate::fit::likelihood::evaluate_likelihood;
use crate::fit::priors::HierarchicalPrior;
use crate::load::{LoadModel, LoadThresholds, SessionInput, ThreeDimLoadModel};
use crate::response::{CapacityObservation, DailyHistory, ObservationKind};

/// Result of fitting parameters for a single capacity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct FitResult {
    pub params: StateParams,
    pub log_likelihood: f64,
    pub neg_log_posterior: f64,
    pub n_observations: usize,
    pub starts_tried: usize,
}

struct FitCost<'a> {
    history: &'a [DailyHistory],
    base_params: &'a StateParams,
    prior_mean: f64,
    prior_sd: f64,
    prior: &'a HierarchicalPrior,
}

impl<'a> CostFunction for FitCost<'a> {
    type Param = Vec<f64>;
    type Output = f64;

    fn cost(&self, param: &Self::Param) -> std::result::Result<Self::Output, Error> {
        let p = self.base_params.from_log_vec(param);
        let eval = evaluate_likelihood(
            self.history,
            &p,
            self.prior_mean,
            self.prior_sd,
            self.prior,
        );
        if eval.neg_log_posterior.is_finite() {
            Ok(eval.neg_log_posterior)
        } else {
            Ok(1e12)
        }
    }
}

impl<'a> Gradient for FitCost<'a> {
    type Param = Vec<f64>;
    type Gradient = Vec<f64>;

    fn gradient(&self, param: &Self::Param) -> std::result::Result<Self::Gradient, Error> {
        let mut grad = vec![0.0; param.len()];
        let h = 1e-4;
        for i in 0..param.len() {
            let mut p_plus = param.clone();
            let mut p_minus = param.clone();
            p_plus[i] += h;
            p_minus[i] -= h;
            let f_plus = self.cost(&p_plus)?;
            let f_minus = self.cost(&p_minus)?;
            grad[i] = (f_plus - f_minus) / (2.0 * h);
        }
        Ok(grad)
    }
}

/// Fast single-start warm-started refit, used inside walk-forward backtesting
/// after the first multi-start fit has found the basin.
pub fn fit_parameters_warm(
    history: &[DailyHistory],
    warm_start: &StateParams,
    prior_mean: f64,
    prior_sd: f64,
    prior: &HierarchicalPrior,
    max_iters: u64,
) -> FitResult {
    let base_eval = evaluate_likelihood(history, warm_start, prior_mean, prior_sd, prior);
    let mut best_params = warm_start.clone();
    let mut best_nlp = base_eval.neg_log_posterior;
    let mut best_nll = base_eval.neg_log_lik;
    let n_obs = base_eval.n_observations;

    if n_obs < 2 {
        return FitResult {
            params: best_params,
            log_likelihood: -best_nll,
            neg_log_posterior: best_nlp,
            n_observations: n_obs,
            starts_tried: 0,
        };
    }

    let linesearch = MoreThuenteLineSearch::new();
    let solver = LBFGS::new(linesearch, 6);
    let res = Executor::new(
        FitCost {
            history,
            base_params: warm_start,
            prior_mean,
            prior_sd,
            prior,
        },
        solver,
    )
    .configure(|state| {
        state
            .param(warm_start.to_log_vec())
            .max_iters(max_iters)
            .target_cost(-1e9)
    })
    .run();

    if let Ok(opt) = res {
        if let Some(best_param) = opt.state().best_param.as_ref() {
            let cand = warm_start.from_log_vec(best_param);
            let eval = evaluate_likelihood(history, &cand, prior_mean, prior_sd, prior);
            if eval.neg_log_posterior.is_finite() && eval.neg_log_posterior < best_nlp {
                best_nlp = eval.neg_log_posterior;
                best_nll = eval.neg_log_lik;
                best_params = cand;
            }
        }
    }

    FitResult {
        params: best_params,
        log_likelihood: -best_nll,
        neg_log_posterior: best_nlp,
        n_observations: n_obs,
        starts_tried: 1,
    }
}

/// Fits `(tau1, tau2, k1, k2, process_noise_b, obs_noise_sd)` via multi-start L-BFGS
/// in log-parameter space over the given rolling history.
pub fn fit_parameters(
    history: &[DailyHistory],
    base_params: &StateParams,
    prior_mean: f64,
    prior_sd: f64,
    prior: &HierarchicalPrior,
) -> FitResult {
    let base_theta = base_params.to_log_vec();
    let starts: Vec<Vec<f64>> = vec![
        base_theta.clone(),
        // Faster adaptation / shorter tau1, higher gains
        vec![
            (base_params.tau1 * 0.75).max(15.0).ln(),
            (base_params.tau2 * 0.80).max(3.0).ln(),
            (base_params.k1 * 1.4).ln(),
            (base_params.k2 * 1.4).ln(),
            base_theta[4],
            base_theta[5],
        ],
        // Slower adaptation / longer tau1, smaller gains
        vec![
            (base_params.tau1 * 1.25).min(70.0).ln(),
            (base_params.tau2 * 1.25).min(20.0).ln(),
            (base_params.k1 * 0.65).max(1e-4).ln(),
            (base_params.k2 * 0.65).max(1e-4).ln(),
            base_theta[4],
            base_theta[5],
        ],
    ];

    let mut best_params = base_params.clone();
    let base_eval = evaluate_likelihood(history, &best_params, prior_mean, prior_sd, prior);
    let mut best_nlp = base_eval.neg_log_posterior;
    let mut best_nll = base_eval.neg_log_lik;
    let n_obs = base_eval.n_observations;

    if n_obs < 2 {
        return FitResult {
            params: best_params,
            log_likelihood: -best_nll,
            neg_log_posterior: best_nlp,
            n_observations: n_obs,
            starts_tried: 0,
        };
    }

    let cost = FitCost {
        history,
        base_params,
        prior_mean,
        prior_sd,
        prior,
    };

    for init in &starts {
        let linesearch = MoreThuenteLineSearch::new();
        let solver = LBFGS::new(linesearch, 6);
        let res = Executor::new(
            FitCost {
                history: cost.history,
                base_params: cost.base_params,
                prior_mean: cost.prior_mean,
                prior_sd: cost.prior_sd,
                prior: cost.prior,
            },
            solver,
        )
        .configure(|state| state.param(init.clone()).max_iters(40).target_cost(-1e9))
        .run();

        if let Ok(opt) = res {
            if let Some(best_param) = opt.state().best_param.as_ref() {
                let cand = base_params.from_log_vec(best_param);
                let eval = evaluate_likelihood(history, &cand, prior_mean, prior_sd, prior);
                if eval.neg_log_posterior.is_finite() && eval.neg_log_posterior < best_nlp {
                    best_nlp = eval.neg_log_posterior;
                    best_nll = eval.neg_log_lik;
                    best_params = cand;
                }
            }
        }
    }

    FitResult {
        params: best_params,
        log_likelihood: -best_nll,
        neg_log_posterior: best_nlp,
        n_observations: n_obs,
        starts_tried: starts.len(),
    }
}

/// One field effort extracted from an activity's mean-max curve or test interval.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FieldEffort {
    pub date: NaiveDate,
    pub duration_s: f64,
    pub power_w: f64,
    pub is_maximal: bool,
    pub rpe: Option<f64>,
}

/// One day of smoothed CP/W′/Pmax history produced by `fit_history`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct SmoothedCpDay {
    pub date: NaiveDate,
    pub cp: f64,
    pub cp_sd: f64,
    pub w_prime: f64,
    pub w_prime_sd: f64,
    pub pmax: f64,
    pub pmax_sd: f64,
}

/// Output of the iterative `fit_history` job.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FitHistoryResult {
    pub cp_params: StateParams,
    pub smoothed_history: Vec<SmoothedCpDay>,
    pub rounds_run: usize,
    pub max_delta_cp: f64,
    pub log_likelihood: f64,
}

/// Runs the 5-step `fit_history` EM loop:
/// 1. Estimate daily `(CP, W′, Pmax)` from field mean-max efforts via coupled EKF
/// 2. Compute 6-channel load vectors for each session using that day's `(CP, W′, Pmax)`
/// 3. Fit CP response parameters via multi-start L-BFGS
/// 4. Re-run filter + RTS smoother to update the CP history
/// 5. Repeat steps 2–4 until max CP change < 0.5 W or `max_rounds` reached.
pub fn fit_history(
    dates: &[NaiveDate],
    sessions: &[SessionInput],
    efforts: &[FieldEffort],
    initial_cp: f64,
    initial_w_prime: f64,
    initial_pmax: f64,
    max_rounds: usize,
) -> FitHistoryResult {
    let mut cp_params = StateParams::default_bike_cp();
    let wp_params = StateParams::default_bike_w_prime();
    let pm_params = StateParams::default_bike_pmax();
    let prior = HierarchicalPrior::from_defaults(&cp_params);
    let load_model = ThreeDimLoadModel;

    // Initial flat CP history before round 0.
    let mut daily_est: Vec<CpCurveEstimate> = vec![
        CpCurveEstimate {
            cp: initial_cp,
            cp_sd: 25.0,
            w_prime: initial_w_prime,
            w_prime_sd: 4000.0,
            pmax: initial_pmax,
            pmax_sd: 150.0,
        };
        dates.len()
    ];

    let mut rounds_run = 0;
    let mut max_delta_cp = f64::INFINITY;
    let mut last_ll = 0.0;

    for round in 0..max_rounds.max(1) {
        rounds_run = round + 1;

        // Step 1/2: Compute daily load vectors using the current day's CP/W'/Pmax.
        let mut daily_history: Vec<DailyHistory> = Vec::with_capacity(dates.len());
        let mut curve_state = CpCurveState::initial(
            initial_cp,
            25.0,
            initial_w_prime,
            4000.0,
            initial_pmax,
            150.0,
        );
        let params_triple = [cp_params.clone(), wp_params.clone(), pm_params.clone()];
        let mut gap = 0.0;
        let mut next_est = Vec::with_capacity(dates.len());

        for (idx, &dt) in dates.iter().enumerate() {
            let est = daily_est[idx];
            let mut day_load = crate::library::LoadVector::zero();
            for sess in sessions.iter().filter(|s| s.date == dt) {
                let mut s_adj = sess.clone();
                s_adj.thresholds = LoadThresholds {
                    cp_w: est.cp,
                    w_prime_j: est.w_prime,
                    pmax_w: est.pmax,
                    ..sess.thresholds
                };
                day_load = day_load.add(load_model.compute_load(&s_adj));
            }

            let w_cp = day_load.dot(&cp_params.load_weights);
            let w_wp = day_load.dot(&wp_params.load_weights);
            let w_pm = day_load.dot(&pm_params.load_weights);
            gap = if w_cp <= 1e-9 { gap + 1.0 } else { 0.0 };

            curve_state = curve_state.predict_day(&params_triple, [w_cp, w_wp, w_pm], gap);

            // Fold field efforts on this date into the coupled CP/W'/Pmax EKF.
            let mut cp_observations = Vec::new();
            for eff in efforts.iter().filter(|e| e.date == dt) {
                let noise_sd = if eff.is_maximal {
                    cp_params.obs_noise_sd
                } else {
                    cp_params.obs_noise_sd * 2.5
                };
                // Only apply lower-bound training efforts when they exceed current prediction
                // (or are maximal races/tests).
                let (pred_p, _) = curve_state.predict_duration(&params_triple, eff.duration_s);
                if eff.is_maximal || eff.power_w > pred_p {
                    let (upd, _, _) = curve_state.update_effort(
                        &params_triple,
                        eff.duration_s,
                        eff.power_w,
                        noise_sd,
                    );
                    curve_state = upd;
                }
                // Derive equivalent CP observation for scalar CP parameter fitting.
                let cur_est = curve_state.estimate(&params_triple);
                if eff.duration_s >= 180.0 {
                    let implied_cp = eff.power_w - cur_est.w_prime / eff.duration_s;
                    if implied_cp > 50.0 {
                        cp_observations.push(CapacityObservation {
                            date: dt,
                            value: implied_cp,
                            kind: if eff.is_maximal {
                                ObservationKind::Exact
                            } else {
                                ObservationKind::LowerBound
                            },
                            rpe: eff.rpe,
                            rir: None,
                            noise_sd: Some(noise_sd),
                            device_id: None,
                            duration_s: Some(eff.duration_s),
                        });
                    }
                }
            }

            next_est.push(curve_state.estimate(&params_triple));
            daily_history.push(DailyHistory {
                date: dt,
                load: day_load,
                observations: cp_observations,
                readiness_fatigue_z: None,
            });
        }

        // Step 3: Fit CP response parameters via L-BFGS.
        let fit = fit_parameters(&daily_history, &cp_params, initial_cp, 25.0, &prior);
        cp_params = fit.params;
        last_ll = fit.log_likelihood;

        // Step 4: Re-run scalar CP filter + RTS smoother to get smoothed daily CP history.
        let eval = evaluate_likelihood(&daily_history, &cp_params, initial_cp, 25.0, &prior);
        let smoothed_states = rts_smoother(&eval.steps, &cp_params, &[]);

        max_delta_cp = 0.0;
        for (idx, st) in smoothed_states.iter().enumerate() {
            let (cp_m, cp_sd) = st.predicted_capacity(&cp_params);
            let cp_clamped = cp_m.max(50.0);
            max_delta_cp = max_delta_cp.max((cp_clamped - daily_est[idx].cp).abs());
            next_est[idx].cp = cp_clamped;
            next_est[idx].cp_sd = cp_sd;
        }
        daily_est = next_est;

        if max_delta_cp < 0.5 && round >= 1 {
            break;
        }
    }

    let smoothed_history = dates
        .iter()
        .zip(daily_est.iter())
        .map(|(&date, e)| SmoothedCpDay {
            date,
            cp: e.cp,
            cp_sd: e.cp_sd,
            w_prime: e.w_prime,
            w_prime_sd: e.w_prime_sd,
            pmax: e.pmax,
            pmax_sd: e.pmax_sd,
        })
        .collect();

    FitHistoryResult {
        cp_params,
        smoothed_history,
        rounds_run,
        max_delta_cp,
        log_likelihood: last_ll,
    }
}
