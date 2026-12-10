//! Adaptive training planner, capacity modelling, readiness rules, and backtesting.
//!
//! No Tauri dependency — pure domain math, state-space filtering, parameter
//! fitting, and deterministic MILP / beam-search planning.

pub mod backtest;
pub mod capacity;
pub mod epochs;
pub mod fit;
pub mod library;
pub mod load;
pub mod ml;
pub mod plan;
pub mod readiness;
pub mod response;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum ModelError {
    #[error("infeasible plan: {0}")]
    Infeasible(String),
    #[error("invalid configuration: {0}")]
    InvalidConfig(String),
    #[error("insufficient data: {0}")]
    InsufficientData(String),
    #[error("optimisation failed: {0}")]
    Optimisation(String),
}

pub type Result<T> = std::result::Result<T, ModelError>;
