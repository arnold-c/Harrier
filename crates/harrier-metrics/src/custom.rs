//! Custom metrics written in Rhai.
//!
//! A script runs once per activity and returns a number (or nothing). It
//! gets read-only helpers and nothing else: no file, network or clock
//! access, and an operation limit so a bad loop cannot hang the app.
//!
//! ```text
//! // Minutes above 90% of FTP (streams are 1 Hz)
//! let ftp = threshold("ftp");
//! let p = channel("power");
//! p.filter(|w| w > 0.9 * ftp).len().to_float() / 60.0
//! ```
//!
//! Helpers: `channel(name)` → the recorded samples (gaps left out),
//! `channel_raw(name)` → one value per second with `()` for gaps, `threshold(kind)`,
//! `metric(key)`, `weight()`, `duration()`, `moving_time()`, `distance()`,
//! `rpe()`, `sport()`, and `sets()` → array of maps with `exercise`, `reps`,
//! `load`, `rpe`, `warmup`. Missing values are `()`.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Arc;

use harrier_core::{Channel, RawSet, Sport, Streams, ThresholdKind, Unit};
use rhai::packages::{
    BasicArrayPackage, BasicMapPackage, BasicMathPackage, CorePackage, LogicPackage,
    MoreStringPackage, Package,
};
use rhai::{AST, Array, Dynamic, Engine, Map};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{ActivityCtx, Metric, MetricInfo};

/// Operations one script may run per activity.
pub const MAX_OPERATIONS: u64 = 20_000_000;

/// A user-defined metric as stored.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct CustomMetricDef {
    pub key: String,
    pub name: String,
    pub unit: Unit,
    /// Empty means all sports.
    pub sports: Vec<Sport>,
    pub script: String,
    pub version: u32,
}

/// Compile problems or a trial value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Diagnostics {
    pub ok: bool,
    pub errors: Vec<String>,
    /// The value on a sample activity, when one was given.
    pub sample_value: Option<f64>,
}

/// What helper functions read: owned copies of one activity's data.
struct Snapshot {
    streams: Streams,
    thresholds: BTreeMap<&'static str, f64>,
    metrics: BTreeMap<String, f64>,
    weight: Option<f64>,
    duration: f64,
    moving: f64,
    distance: Option<f64>,
    rpe: Option<f64>,
    sport: Sport,
    sets: Vec<RawSet>,
}

thread_local! {
    static CURRENT: RefCell<Option<Snapshot>> = const { RefCell::new(None) };
}

fn with_snapshot<T>(f: impl FnOnce(&Snapshot) -> T) -> Option<T> {
    CURRENT.with(|c| c.borrow().as_ref().map(f))
}

fn opt(v: Option<f64>) -> Dynamic {
    v.map_or(Dynamic::UNIT, Dynamic::from_float)
}

/// A sandboxed engine with the helper functions registered.
pub fn engine() -> Engine {
    let mut e = Engine::new_raw();
    for module in [
        CorePackage::new().as_shared_module(),
        LogicPackage::new().as_shared_module(),
        BasicArrayPackage::new().as_shared_module(),
        BasicMapPackage::new().as_shared_module(),
        BasicMathPackage::new().as_shared_module(),
        MoreStringPackage::new().as_shared_module(),
    ] {
        e.register_global_module(module);
    }
    e.set_max_operations(MAX_OPERATIONS);
    e.set_max_expr_depths(64, 32);
    e.set_max_call_levels(32);
    e.set_max_string_size(100_000);
    e.set_max_array_size(200_000);
    e.set_max_map_size(10_000);
    e.on_print(|_| {});
    e.on_debug(|_, _, _| {});

    let channel = |name: &str, keep_gaps: bool| -> Dynamic {
        let Ok(channel) = name.parse::<Channel>() else {
            return Dynamic::UNIT;
        };
        with_snapshot(|s| {
            s.streams.get(channel).map_or(Dynamic::UNIT, |v| {
                let arr: Array = v
                    .iter()
                    .filter(|x| keep_gaps || x.is_finite())
                    .map(|x| {
                        if x.is_finite() {
                            Dynamic::from_float(*x as f64)
                        } else {
                            Dynamic::UNIT
                        }
                    })
                    .collect();
                Dynamic::from_array(arr)
            })
        })
        .unwrap_or(Dynamic::UNIT)
    };
    e.register_fn("channel", move |name: &str| channel(name, false));
    e.register_fn("channel_raw", move |name: &str| channel(name, true));
    e.register_fn("threshold", |kind: &str| {
        opt(with_snapshot(|s| s.thresholds.get(kind).copied()).flatten())
    });
    e.register_fn("metric", |key: &str| {
        opt(with_snapshot(|s| s.metrics.get(key).copied()).flatten())
    });
    e.register_fn("weight", || opt(with_snapshot(|s| s.weight).flatten()));
    e.register_fn("duration", || opt(with_snapshot(|s| s.duration)));
    e.register_fn("moving_time", || opt(with_snapshot(|s| s.moving)));
    e.register_fn("distance", || opt(with_snapshot(|s| s.distance).flatten()));
    e.register_fn("rpe", || opt(with_snapshot(|s| s.rpe).flatten()));
    e.register_fn("sport", || {
        with_snapshot(|s| s.sport.as_str().to_string()).unwrap_or_default()
    });
    e.register_fn("sets", || {
        let sets: Array = with_snapshot(|s| {
            s.sets
                .iter()
                .map(|set| {
                    let mut m = Map::new();
                    m.insert("exercise".into(), set.exercise.clone().into());
                    m.insert(
                        "reps".into(),
                        set.reps
                            .map_or(Dynamic::UNIT, |r| Dynamic::from_int(r as i64)),
                    );
                    m.insert("load".into(), opt(set.load_kg));
                    m.insert("rpe".into(), opt(set.rpe));
                    m.insert("warmup".into(), set.warmup.into());
                    Dynamic::from_map(m)
                })
                .collect()
        })
        .unwrap_or_default();
        Dynamic::from_array(sets)
    });
    e
}

/// A compiled custom metric.
pub struct RhaiMetric {
    info: MetricInfo,
    engine: Arc<Engine>,
    ast: AST,
}

/// Checks a definition: a valid key and a script that compiles.
pub fn compile(def: &CustomMetricDef, engine: Arc<Engine>) -> Result<RhaiMetric, Vec<String>> {
    let mut errors = Vec::new();
    if def.key.is_empty()
        || !def
            .key
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
    {
        errors.push("key must be lower-case letters, digits and underscores".into());
    }
    if def.name.trim().is_empty() {
        errors.push("name is required".into());
    }
    let ast = match engine.compile(&def.script) {
        Ok(ast) => Some(ast),
        Err(e) => {
            errors.push(e.to_string());
            None
        }
    };
    match (ast, errors.is_empty()) {
        (Some(ast), true) => Ok(RhaiMetric {
            info: MetricInfo {
                key: def.key.clone(),
                name: def.name.clone(),
                unit: def.unit,
                sports: def.sports.clone(),
                // Custom metrics may read any built-in through metric(), so
                // they run after every built-in.
                depends_on: vec!["load".into()],
                version: def.version,
                group: "custom".into(),
                description: "Custom Rhai metric".into(),
                higher_is_better: true,
            },
            engine,
            ast,
        }),
        _ => Err(errors),
    }
}

impl RhaiMetric {
    /// Runs the script, returning the error message on failure.
    pub fn evaluate(&self, ctx: &ActivityCtx) -> Result<Option<f64>, String> {
        let thresholds = [
            ("ftp", ThresholdKind::Ftp),
            ("cp", ThresholdKind::Cp),
            ("w_prime", ThresholdKind::WPrime),
            ("lthr", ThresholdKind::Lthr),
            ("max_hr", ThresholdKind::MaxHr),
            ("rest_hr", ThresholdKind::RestHr),
            ("threshold_pace", ThresholdKind::ThresholdPace),
        ]
        .into_iter()
        .filter_map(|(name, kind)| Some((name, ctx.threshold(kind)?)))
        .collect();
        let snapshot = Snapshot {
            streams: ctx.streams.clone(),
            thresholds,
            metrics: ctx.values(),
            weight: ctx.weight_kg(),
            duration: ctx.duration_s,
            moving: ctx.moving_s,
            distance: ctx.distance_m,
            rpe: ctx.rpe,
            sport: ctx.sport,
            sets: ctx.sets.to_vec(),
        };
        CURRENT.with(|c| *c.borrow_mut() = Some(snapshot));
        let result = self.engine.eval_ast::<Dynamic>(&self.ast);
        CURRENT.with(|c| *c.borrow_mut() = None);
        let value = result.map_err(|e| e.to_string())?;
        Ok(if value.is_unit() {
            None
        } else if let Ok(f) = value.as_float() {
            Some(f)
        } else if let Ok(i) = value.as_int() {
            Some(i as f64)
        } else if let Ok(b) = value.as_bool() {
            Some(if b { 1.0 } else { 0.0 })
        } else {
            return Err(format!(
                "script returned {} instead of a number",
                value.type_name()
            ));
        })
    }
}

impl Metric for RhaiMetric {
    fn info(&self) -> &MetricInfo {
        &self.info
    }
    fn compute(&self, ctx: &ActivityCtx) -> Option<f64> {
        self.evaluate(ctx).ok().flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Registry;
    use crate::context::tests::owned;
    use chrono::NaiveDate;
    use harrier_core::{Profile, Threshold};

    fn def(key: &str, script: &str) -> CustomMetricDef {
        CustomMetricDef {
            key: key.into(),
            name: key.into(),
            unit: Unit::Count,
            sports: vec![],
            script: script.into(),
            version: 1,
        }
    }

    fn ride() -> crate::context::tests::Owned {
        let mut s = Streams::new(600);
        s.insert(
            Channel::Power,
            (0..600)
                .map(|i| if i < 120 { 300.0 } else { 150.0 })
                .collect(),
        );
        let profile = Profile {
            thresholds: vec![Threshold {
                id: None,
                sport: None,
                sub_sport: None,
                kind: ThresholdKind::Ftp,
                value: 250.0,
                valid_from: NaiveDate::from_ymd_opt(2020, 1, 1).unwrap(),
                source: "test".into(),
            }],
            ..Default::default()
        };
        owned(Sport::Bike, s, profile)
    }

    #[test]
    fn plan_example_counts_minutes_above_90_percent_ftp() {
        let script = r#"
            // Minutes above 90% of FTP (streams are 1 Hz)
            let ftp = threshold("ftp");
            let p = channel("power");
            p.filter(|w| w > 0.9 * ftp).len().to_float() / 60.0
        "#;
        let m = compile(&def("mins_above_90", script), Arc::new(engine()))
            .unwrap_or_else(|e| panic!("{e:?}"));
        let o = ride();
        let registry = Registry::with(vec![Box::new(m)]).unwrap();
        let values = registry.compute(&o.ctx());
        assert_eq!(values["mins_above_90"], 2.0);
    }

    #[test]
    fn reads_other_metrics_and_reports_errors() {
        let e = Arc::new(engine());
        let o = ride();
        let uses_np = compile(
            &def("np_ratio", "metric(\"np\") / metric(\"avg_power\")"),
            e.clone(),
        )
        .unwrap();
        let registry = Registry::with(vec![Box::new(uses_np)]).unwrap();
        assert!(registry.compute(&o.ctx())["np_ratio"] > 1.0);

        let gaps = compile(
            &def(
                "gaps",
                "channel_raw(\"power\").len() - channel(\"power\").len()",
            ),
            e.clone(),
        )
        .unwrap();
        let mut with_gap = ride();
        let mut power = with_gap.streams.get(Channel::Power).unwrap().to_vec();
        power[5] = f32::NAN;
        with_gap.streams.insert(Channel::Power, power);
        assert_eq!(gaps.evaluate(&with_gap.ctx()).unwrap(), Some(1.0));

        assert!(compile(&def("Bad Key", "1"), e.clone()).is_err());
        assert!(compile(&def("syntax", "let x = ;"), e.clone()).is_err());
        let text = compile(&def("text", "\"hello\""), e.clone()).unwrap();
        assert!(
            text.evaluate(&o.ctx())
                .unwrap_err()
                .contains("instead of a number")
        );
    }

    #[test]
    fn runaway_loops_and_clock_access_are_stopped() {
        let e = Arc::new(engine());
        let o = ride();
        let forever = compile(&def("forever", "loop { }"), e.clone()).unwrap();
        assert!(forever.evaluate(&o.ctx()).is_err());
        let clock = compile(&def("clock", "timestamp()"), e.clone()).unwrap();
        assert!(clock.evaluate(&o.ctx()).is_err());
    }
}
