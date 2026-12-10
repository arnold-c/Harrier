//! Capacity state-space models, Kalman filtering, RTS smoothing, and censored updates.

pub mod censored;
pub mod kalman;
pub mod state;

pub use censored::{
    RpeMarginCurve, RpeTableKind, inverse_mills_lower, inverse_mills_upper, rpe_to_pct_1rm,
    strength_set_to_e1rm, student_t_neg_log_pdf, update_exact_student_t, update_lower_bound,
    update_observation, update_upper_bound,
};
pub use kalman::{
    CpCurveEstimate, CpCurveState, FilterStep, SharedStrengthPair, forecast_sequence,
    load_sensitivity, predict_step, rts_smoother, update_exact, update_linear_obs,
};
pub use state::{CapacityKind, KalmanState, StateParams, cp_curve_jacobian, cp_curve_predict};
