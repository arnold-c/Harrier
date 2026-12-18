//! Walk-forward backtesting and model selection.
//!
//! Strictly uses forward filtering (never the backward smoother) so predictions
//! never peek into the future. Compares candidate load/response combinations
//! against two baselines ("no change since last test" and a plain CTL trend) and
//! triggers fallback to rules-only planning if no model beats both baselines.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use specta::Type;
use statrs::distribution::{Continuous, ContinuousCDF, Normal};

use crate::capacity::StateParams;
use crate::fit::{HierarchicalPrior, fit_parameters, fit_parameters_warm};
use crate::response::{
    BussoVariableFatigueModel, DailyHistory, ElasticNetResponseModel, LinearResponseModel,
    MultiInputResponseModel, ObservationKind, ResponseModel,
};

/// One out-of-sample prediction paired with its realised outcome.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct BacktestPoint {
    pub date: NaiveDate,
    pub predicted_mean: f64,
    pub predicted_sd: f64,
    pub actual: f64,
    pub kind: ObservationKind,
    pub rpe: Option<f64>,
    pub log_loss: f64,
}

/// Summary metrics for one model evaluated on walk-forward out-of-sample tests.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ModelScore {
    pub model_name: String,
    pub n_exact: usize,
    pub n_bounded: usize,
    /// Mean negative log-likelihood per observation (lower is better).
    pub mean_log_loss: f64,
    /// Mean absolute error on exact observations (in capacity units, e.g. W or kg).
    pub mae: f64,
    /// Mean absolute percentage error on exact observations.
    pub mape_pct: f64,
    /// Signed mean error (`actual - predicted`) on exact observations.
    pub bias: f64,
    /// Share of exact observations falling inside the predicted 80% interval (`±1.28155 SD`).
    pub coverage_80: f64,
    /// Share of bounded observations consistent with their predicted interval/bound.
    pub bound_agreement: f64,
    pub points: Vec<BacktestPoint>,
}

/// Full comparison across mechanistic, statistical, and baseline models.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct BacktestReport {
    pub capacity: String,
    pub scores: Vec<ModelScore>,
    pub selected_model: String,
    /// True if no model beat both "no change since last test" and "CTL trend".
    pub use_rules_only_fallback: bool,
    pub summary: String,
}

/// Evaluates one observation against a Gaussian prediction `(mean, sd)`.
pub fn score_observation(
    date: NaiveDate,
    mean: f64,
    sd: f64,
    actual: f64,
    kind: ObservationKind,
    rpe: Option<f64>,
) -> BacktestPoint {
    let std_normal = Normal::new(0.0, 1.0).unwrap();
    let s = sd.max(1e-3);
    let log_loss = match kind {
        ObservationKind::Exact | ObservationKind::SubMaximal => {
            let z = (actual - mean) / s;
            let pdf = std_normal.pdf(z).max(1e-300);
            -pdf.ln() + s.ln()
        }
        ObservationKind::LowerBound => {
            let z = (mean - actual) / s;
            -std_normal.cdf(z).max(1e-300).ln()
        }
        ObservationKind::UpperBound => {
            let z = (actual - mean) / s;
            -std_normal.cdf(z).max(1e-300).ln()
        }
    };
    BacktestPoint {
        date,
        predicted_mean: mean,
        predicted_sd: s,
        actual,
        kind,
        rpe,
        log_loss,
    }
}

/// Aggregates a list of `BacktestPoint`s into a `ModelScore`.
pub fn summarise_score(model_name: impl Into<String>, points: Vec<BacktestPoint>) -> ModelScore {
    let z80 = 1.281_551_565_544_600_4;
    let mut n_exact = 0usize;
    let mut n_bounded = 0usize;
    let mut sum_ae = 0.0;
    let mut sum_ape = 0.0;
    let mut sum_err = 0.0;
    let mut in_80 = 0usize;
    let mut bound_ok = 0usize;
    let mut sum_ll = 0.0;

    for pt in &points {
        sum_ll += pt.log_loss;
        match pt.kind {
            ObservationKind::Exact => {
                n_exact += 1;
                let err = pt.actual - pt.predicted_mean;
                sum_ae += err.abs();
                sum_ape += (err.abs() / pt.actual.abs().max(1.0)) * 100.0;
                sum_err += err;
                if err.abs() <= z80 * pt.predicted_sd {
                    in_80 += 1;
                }
            }
            ObservationKind::LowerBound => {
                n_bounded += 1;
                // Consistent if predicted upper 80% tail is >= observed lower bound.
                if pt.predicted_mean + z80 * pt.predicted_sd >= pt.actual {
                    bound_ok += 1;
                }
            }
            ObservationKind::UpperBound => {
                n_bounded += 1;
                if pt.predicted_mean - z80 * pt.predicted_sd <= pt.actual {
                    bound_ok += 1;
                }
            }
            ObservationKind::SubMaximal => {}
        }
    }

    let n_total = points.len().max(1) as f64;
    ModelScore {
        model_name: model_name.into(),
        n_exact,
        n_bounded,
        mean_log_loss: sum_ll / n_total,
        mae: if n_exact > 0 {
            sum_ae / n_exact as f64
        } else {
            f64::NAN
        },
        mape_pct: if n_exact > 0 {
            sum_ape / n_exact as f64
        } else {
            f64::NAN
        },
        bias: if n_exact > 0 {
            sum_err / n_exact as f64
        } else {
            0.0
        },
        coverage_80: if n_exact > 0 {
            in_80 as f64 / n_exact as f64
        } else {
            0.0
        },
        bound_agreement: if n_bounded > 0 {
            bound_ok as f64 / n_bounded as f64
        } else {
            1.0
        },
        points,
    }
}

/// Runs walk-forward backtesting on `history` starting after `min_warmup_obs` observations.
/// Fits each candidate only on data strictly prior to each test day, predicts that day,
/// and compares against `no_change` and `ctl_trend` baselines.
pub fn run_backtest(
    capacity: impl Into<String>,
    history: &[DailyHistory],
    base_params: &StateParams,
    prior_mean: f64,
    prior_sd: f64,
    min_warmup_obs: usize,
) -> BacktestReport {
    let capacity = capacity.into();
    let prior = HierarchicalPrior::from_defaults(base_params);

    // Locate indices of days containing at least one exact/bounded observation.
    let mut obs_days: Vec<usize> = Vec::new();
    for (i, d) in history.iter().enumerate() {
        if d.observations.iter().any(|o| {
            matches!(
                o.kind,
                ObservationKind::Exact | ObservationKind::LowerBound | ObservationKind::UpperBound
            )
        }) {
            obs_days.push(i);
        }
    }

    let mut pts_no_change = Vec::new();
    let mut pts_ctl = Vec::new();
    let mut pts_linear = Vec::new();
    let mut pts_multi = Vec::new();
    let mut pts_busso = Vec::new();
    let mut pts_enet = Vec::new();

    // Compute plain 42-day CTL series upfront (causal: depends only on load <= t).
    let mut ctl = Vec::with_capacity(history.len());
    let mut cur_ctl = 0.0;
    let decay42 = (-1.0 / 42.0_f64).exp();
    for d in history {
        let w = d.load.total_load();
        cur_ctl = decay42 * cur_ctl + (1.0 - decay42) * w;
        ctl.push(cur_ctl);
    }

    let start_pos = min_warmup_obs.min(obs_days.len());
    let mut warm_params: Option<StateParams> = None;

    // Refit at each evaluation test, warm-starting after the first multi-start fit.
    for (step_i, &eval_day) in obs_days[start_pos..].iter().enumerate() {
        if eval_day == 0 {
            continue;
        }
        let train = &history[..eval_day];
        let eval_loads = [history[eval_day].load];

        // 1. Baseline A: "no change since last test".
        let past_exact: Vec<(usize, f64)> = train
            .iter()
            .enumerate()
            .flat_map(|(i, d)| {
                d.observations
                    .iter()
                    .filter(|o| o.kind == ObservationKind::Exact)
                    .map(move |o| (i, o.value))
            })
            .collect();
        let last_val = past_exact.last().map(|&(_, v)| v).unwrap_or(prior_mean);
        let baseline_sd = if past_exact.len() >= 3 {
            let diffs: Vec<f64> = past_exact.windows(2).map(|w| w[1].1 - w[0].1).collect();
            let var = diffs.iter().map(|x| x * x).sum::<f64>() / diffs.len() as f64;
            var.sqrt().max(base_params.obs_noise_sd)
        } else {
            prior_sd
        };

        // 2. Baseline B: plain CTL linear regression trend.
        let (ctl_mean, ctl_sd) =
            ctl_trend_predict(&past_exact, &ctl, eval_day, last_val, baseline_sd);

        // 3. Linear fitness-fatigue (fitted on train only).
        let fit_lin = match &warm_params {
            None => fit_parameters(train, base_params, prior_mean, prior_sd, &prior),
            Some(prev) if step_i % 4 == 0 => {
                fit_parameters_warm(train, prev, prior_mean, prior_sd, &prior, 12)
            }
            Some(prev) => fit_parameters_warm(train, prev, prior_mean, prior_sd, &prior, 6),
        };
        warm_params = Some(fit_lin.params.clone());
        let lin_model = LinearResponseModel::new(fit_lin.params.clone(), prior_mean, prior_sd);
        let (lin_mean, lin_state_sd) = lin_model.predict(train, &eval_loads, 0);
        let lin_sd = (lin_state_sd.powi(2) + fit_lin.params.obs_noise_sd.powi(2)).sqrt();

        // 4. Multi-input response model.
        let mut multi_model = MultiInputResponseModel::new(
            fit_lin.params.clone(),
            prior_mean,
            prior_sd,
            base_params.load_weights,
        );
        multi_model.fit_channel_weights(train, 5.0);
        let (multi_mean, multi_state_sd) = multi_model.predict(train, &eval_loads, 0);
        let multi_sd = (multi_state_sd.powi(2) + fit_lin.params.obs_noise_sd.powi(2)).sqrt();

        // 5. Busso variable fatigue model.
        let busso_model = BussoVariableFatigueModel::new(
            fit_lin.params.clone(),
            prior_mean,
            prior_sd,
            fit_lin.params.k2 * 0.0004,
            10.0,
        );
        let (busso_mean, busso_state_sd) = busso_model.predict(train, &eval_loads, 0);
        let busso_sd = (busso_state_sd.powi(2) + fit_lin.params.obs_noise_sd.powi(2)).sqrt();

        // 6. Elastic net statistical benchmark.
        let enet_model = ElasticNetResponseModel::fit(train, 0.8, 0.5);
        let (enet_mean, enet_sd) = enet_model.predict(train, &eval_loads, 0);

        for obs in &history[eval_day].observations {
            if !matches!(
                obs.kind,
                ObservationKind::Exact | ObservationKind::LowerBound | ObservationKind::UpperBound
            ) {
                continue;
            }
            let dt = obs.date;
            pts_no_change.push(score_observation(
                dt,
                last_val,
                baseline_sd,
                obs.value,
                obs.kind,
                obs.rpe,
            ));
            pts_ctl.push(score_observation(
                dt, ctl_mean, ctl_sd, obs.value, obs.kind, obs.rpe,
            ));
            pts_linear.push(score_observation(
                dt, lin_mean, lin_sd, obs.value, obs.kind, obs.rpe,
            ));
            pts_multi.push(score_observation(
                dt, multi_mean, multi_sd, obs.value, obs.kind, obs.rpe,
            ));
            pts_busso.push(score_observation(
                dt, busso_mean, busso_sd, obs.value, obs.kind, obs.rpe,
            ));
            pts_enet.push(score_observation(
                dt, enet_mean, enet_sd, obs.value, obs.kind, obs.rpe,
            ));
        }
    }

    let s_no_change = summarise_score("baseline_no_change", pts_no_change);
    let s_ctl = summarise_score("baseline_ctl_trend", pts_ctl);
    let s_linear = summarise_score("linear_ff", pts_linear);
    let s_multi = summarise_score("multi_input_ff", pts_multi);
    let s_busso = summarise_score("busso_variable_fatigue", pts_busso);
    let s_enet = summarise_score("elastic_net", pts_enet);

    let best_baseline_ll = s_no_change.mean_log_loss.min(s_ctl.mean_log_loss);
    let clear_margin = 0.05;

    // Default is `linear_ff`; replace only when another candidate beats it by `clear_margin`.
    let candidates = [&s_linear, &s_multi, &s_busso, &s_enet];
    let mut selected = &s_linear;
    for cand in &candidates[1..] {
        if cand.mean_log_loss + clear_margin < selected.mean_log_loss {
            selected = cand;
        }
    }

    let has_evals = selected.n_exact + selected.n_bounded > 0;
    let beats_baselines = has_evals && selected.mean_log_loss < best_baseline_ll;
    let use_rules_only_fallback = !beats_baselines;

    let summary = if !has_evals {
        format!("Not enough test observations for {capacity}; falling back to rules-only planner.")
    } else if use_rules_only_fallback {
        format!(
            "Best model '{}' (log-loss {:.3}) did not beat baselines (no-change {:.3}, CTL {:.3}); falling back to rules-only planner.",
            selected.model_name,
            selected.mean_log_loss,
            s_no_change.mean_log_loss,
            s_ctl.mean_log_loss
        )
    } else {
        format!(
            "Selected '{}' (log-loss {:.3}, MAE {:.1}, 80% cov {:.0}%) — beats baselines (no-change {:.3}, CTL {:.3}).",
            selected.model_name,
            selected.mean_log_loss,
            selected.mae,
            selected.coverage_80 * 100.0,
            s_no_change.mean_log_loss,
            s_ctl.mean_log_loss
        )
    };

    let selected_model = selected.model_name.clone();

    BacktestReport {
        capacity,
        scores: vec![s_linear, s_multi, s_busso, s_enet, s_no_change, s_ctl],
        selected_model,
        use_rules_only_fallback,
        summary,
    }
}

fn ctl_trend_predict(
    past_exact: &[(usize, f64)],
    ctl: &[f64],
    eval_day: usize,
    fallback_mean: f64,
    fallback_sd: f64,
) -> (f64, f64) {
    if past_exact.len() < 3 {
        return (fallback_mean, fallback_sd);
    }
    let n = past_exact.len() as f64;
    let xs: Vec<f64> = past_exact.iter().map(|&(i, _)| ctl[i]).collect();
    let ys: Vec<f64> = past_exact.iter().map(|&(_, y)| y).collect();
    let mx = xs.iter().sum::<f64>() / n;
    let my = ys.iter().sum::<f64>() / n;
    let sxx: f64 = xs.iter().map(|&x| (x - mx).powi(2)).sum();
    if sxx < 1e-6 {
        return (my, fallback_sd);
    }
    let sxy: f64 = xs.iter().zip(&ys).map(|(&x, &y)| (x - mx) * (y - my)).sum();
    let slope = sxy / sxx;
    let intercept = my - slope * mx;
    let sse: f64 = xs
        .iter()
        .zip(&ys)
        .map(|(&x, &y)| (y - (intercept + slope * x)).powi(2))
        .sum();
    let sd = (sse / (n - 2.0).max(1.0)).sqrt().max(2.0);
    (intercept + slope * ctl[eval_day], sd)
}
