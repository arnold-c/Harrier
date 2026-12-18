//! Machine-learning forecast alternatives (rich session features, pure-Rust GBDT,
//! ONNX-ready descriptor, and stacked ensemble weighting).

pub mod ensemble;
pub mod features;
pub mod gbdt;

pub use ensemble::StackedWeights;
pub use features::{
    FEATURE_VERSION, SessionFeatures, extract_session_features, lagged_load_features,
};
pub use gbdt::{ForecastModel, GbdtConfig, GbdtForecastModel, OnnxModelDescriptor, TreeNode};
