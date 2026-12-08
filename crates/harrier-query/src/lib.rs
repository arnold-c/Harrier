//! The data-request resolver that every chart goes through.
//!
//! Charts declare [`DataRequest`]s; the host resolves them in one batch with
//! [`resolve_all`]. Built-in charts and plugins use the same path, so the
//! plugin API is complete by construction.

pub mod binary;
pub mod lttb;
pub mod request;
pub mod resolve;
pub mod stats;

pub use request::{DataRequest, DataResult, RequestEnvelope, ResultEnvelope};
pub use resolve::{resolve, resolve_all};
pub use stats::{RangeStats, range_stats};
