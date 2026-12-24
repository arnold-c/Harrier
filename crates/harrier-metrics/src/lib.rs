//! Metric registry, built-in metrics, mean-max curves, PMC and CP fitting.
//!
//! Built-in metrics and user-written ones go through the same [`Registry`],
//! so charts, filters and the PMC can use any metric without special cases.

pub mod anomalies;
pub mod ant;
pub mod builtins;
pub mod context;
pub mod cp;
pub mod curves;
pub mod custom;
pub mod derived;
pub mod drift;
pub mod formulas;
pub mod lengths;
pub mod pmc;
pub mod processing;
pub mod series;
pub mod smoothing;
pub mod zones;

use std::collections::{BTreeMap, HashSet};

use harrier_core::{Sport, Unit};
use serde::{Deserialize, Serialize};
use specta::Type;

pub use context::ActivityCtx;

/// Describes a metric to the registry and the UI.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct MetricInfo {
    /// Stable key, e.g. "np", "tss", "tonnage".
    pub key: String,
    pub name: String,
    pub unit: Unit,
    /// Sports it applies to; empty means all.
    pub sports: Vec<Sport>,
    /// Metrics that must be computed first.
    pub depends_on: Vec<String>,
    /// Bump to invalidate cached values.
    pub version: u32,
    /// Grouping for pickers: "basics", "bike", "run", "hr", "normalised",
    /// "strength", "curves", "custom".
    pub group: String,
    pub description: String,
    /// True for metrics whose larger values are better on trend charts.
    pub higher_is_better: bool,
}

/// A per-activity metric.
pub trait Metric: Send + Sync {
    fn info(&self) -> &MetricInfo;
    fn compute(&self, ctx: &ActivityCtx) -> Option<f64>;
}

/// Errors building a registry.
#[derive(Debug, thiserror::Error, PartialEq)]
pub enum RegistryError {
    #[error("duplicate metric key {0}")]
    Duplicate(String),
    #[error("metric {0} depends on unknown metric {1}")]
    UnknownDependency(String, String),
    #[error("dependency cycle involving {0}")]
    Cycle(String),
}

/// All metrics, sorted so dependencies come first.
pub struct Registry {
    metrics: Vec<Box<dyn Metric>>,
}

impl Registry {
    /// Sorts `metrics` by dependency, rejecting duplicates, unknown
    /// dependencies and cycles.
    pub fn new(metrics: Vec<Box<dyn Metric>>) -> Result<Self, RegistryError> {
        let mut by_key: BTreeMap<String, Box<dyn Metric>> = BTreeMap::new();
        for m in metrics {
            let key = m.info().key.clone();
            if by_key.insert(key.clone(), m).is_some() {
                return Err(RegistryError::Duplicate(key));
            }
        }
        for m in by_key.values() {
            for d in &m.info().depends_on {
                if !by_key.contains_key(d) {
                    return Err(RegistryError::UnknownDependency(
                        m.info().key.clone(),
                        d.clone(),
                    ));
                }
            }
        }
        let mut sorted = Vec::with_capacity(by_key.len());
        let mut done: HashSet<String> = HashSet::new();
        while !by_key.is_empty() {
            let ready: Vec<String> = by_key
                .iter()
                .filter(|(_, m)| m.info().depends_on.iter().all(|d| done.contains(d)))
                .map(|(k, _)| k.clone())
                .collect();
            if ready.is_empty() {
                return Err(RegistryError::Cycle(
                    by_key.keys().next().cloned().unwrap_or_default(),
                ));
            }
            for k in ready {
                sorted.push(by_key.remove(&k).expect("key from map"));
                done.insert(k);
            }
        }
        Ok(Self { metrics: sorted })
    }

    /// The built-in metrics.
    pub fn builtin() -> Self {
        Self::new(builtins::all()).expect("built-in metrics are consistent")
    }

    /// Built-ins plus extra (custom) metrics.
    pub fn with(extra: Vec<Box<dyn Metric>>) -> Result<Self, RegistryError> {
        let mut all = builtins::all();
        all.extend(extra);
        Self::new(all)
    }

    pub fn infos(&self) -> impl Iterator<Item = &MetricInfo> {
        self.metrics.iter().map(|m| m.info())
    }

    pub fn info(&self, key: &str) -> Option<&MetricInfo> {
        self.infos().find(|i| i.key == key)
    }

    /// Computes every applicable metric for one activity, in dependency
    /// order. Metrics with no value are left out.
    pub fn compute(&self, ctx: &ActivityCtx) -> BTreeMap<String, f64> {
        for m in &self.metrics {
            let info = m.info();
            if !info.sports.is_empty() && !info.sports.contains(&ctx.sport) {
                continue;
            }
            if let Some(v) = m.compute(ctx).filter(|v| v.is_finite()) {
                ctx.set(&info.key, v);
            }
        }
        ctx.values()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixed(MetricInfo, f64);
    impl Metric for Fixed {
        fn info(&self) -> &MetricInfo {
            &self.0
        }
        fn compute(&self, ctx: &ActivityCtx) -> Option<f64> {
            let base: f64 = self.0.depends_on.iter().filter_map(|d| ctx.metric(d)).sum();
            Some(base + self.1)
        }
    }

    fn m(key: &str, deps: &[&str], v: f64) -> Box<dyn Metric> {
        Box::new(Fixed(
            MetricInfo {
                key: key.into(),
                name: key.into(),
                unit: Unit::Count,
                sports: vec![],
                depends_on: deps.iter().map(|d| d.to_string()).collect(),
                version: 1,
                group: "test".into(),
                description: String::new(),
                higher_is_better: true,
            },
            v,
        ))
    }

    #[test]
    fn sorts_by_dependency_and_computes() {
        let r = Registry::new(vec![
            m("c", &["b"], 1.0),
            m("b", &["a"], 1.0),
            m("a", &[], 1.0),
        ])
        .unwrap();
        assert_eq!(
            r.infos().map(|i| i.key.as_str()).collect::<Vec<_>>(),
            ["a", "b", "c"]
        );
        let ctx = context::tests::empty_ctx();
        let values = r.compute(&ctx.ctx());
        assert_eq!(values["c"], 3.0);
    }

    #[test]
    fn rejects_bad_graphs() {
        assert!(matches!(
            Registry::new(vec![m("a", &[], 1.0), m("a", &[], 1.0)]),
            Err(RegistryError::Duplicate(_))
        ));
        assert!(matches!(
            Registry::new(vec![m("a", &["x"], 1.0)]),
            Err(RegistryError::UnknownDependency(..))
        ));
        assert!(matches!(
            Registry::new(vec![m("a", &["b"], 1.0), m("b", &["a"], 1.0)]),
            Err(RegistryError::Cycle(_))
        ));
    }

    #[test]
    fn builtins_are_consistent() {
        assert!(Registry::builtin().infos().count() > 30);
    }
}
