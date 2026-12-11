//! Custom Rhai metrics: storage, validation and the registry rebuild.

use std::sync::Arc;

use harrier_core::{ActivityId, Sport, Unit};
use harrier_metrics::custom::{self, CustomMetricDef, Diagnostics};
use harrier_metrics::{ActivityCtx, Metric, Registry};
use harrier_store::rusqlite::{OptionalExtension, params};

use crate::{Library, Result, ServiceError};

impl Library {
    pub fn custom_metrics(&self) -> Result<Vec<CustomMetricDef>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT key, name, unit, sports_json, script, version FROM custom_metric ORDER BY name",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, u32>(5)?,
            ))
        })?;
        rows.map(|row| {
            let (key, name, unit, sports, script, version) = row?;
            Ok(CustomMetricDef {
                key,
                name,
                unit: unit
                    .parse::<Unit>()
                    .map_err(|e| ServiceError::Invalid(e.to_string()))?,
                sports: serde_json::from_str::<Vec<Sport>>(&sports).unwrap_or_default(),
                script,
                version,
            })
        })
        .collect()
    }

    /// Compiles a definition and, given an activity, runs it there.
    pub fn validate_custom_metric(
        &self,
        def: &CustomMetricDef,
        sample: Option<ActivityId>,
    ) -> Result<Diagnostics> {
        if harrier_metrics::builtins::all()
            .iter()
            .any(|m| m.info().key == def.key)
        {
            return Ok(Diagnostics {
                ok: false,
                errors: vec![format!("{} is a built-in metric", def.key)],
                sample_value: None,
            });
        }
        let metric = match custom::compile(def, Arc::new(custom::engine())) {
            Ok(m) => m,
            Err(errors) => {
                return Ok(Diagnostics {
                    ok: false,
                    errors,
                    sample_value: None,
                });
            }
        };
        let Some(id) = sample else {
            return Ok(Diagnostics {
                ok: true,
                errors: vec![],
                sample_value: None,
            });
        };
        let activity = self.activity(id)?;
        let (streams, laps, sets, profile) = (
            self.streams(id, &[])?,
            self.laps(id)?,
            self.sets(id)?,
            self.profile()?,
        );
        let ctx = ActivityCtx::new(&activity, &streams, &laps, &sets, &profile);
        Registry::builtin().compute(&ctx);
        Ok(match metric.evaluate(&ctx) {
            Ok(v) => Diagnostics {
                ok: true,
                errors: vec![],
                sample_value: v,
            },
            Err(e) => Diagnostics {
                ok: false,
                errors: vec![e],
                sample_value: None,
            },
        })
    }

    /// Saves a definition (bumping its version when the script changes) and
    /// rebuilds the registry, which marks caches stale.
    pub fn save_custom_metric(&self, def: &CustomMetricDef) -> Result<CustomMetricDef> {
        let check = self.validate_custom_metric(def, None)?;
        if !check.ok {
            return Err(ServiceError::Invalid(check.errors.join("; ")));
        }
        let conn = self.conn();
        let previous: Option<(String, u32)> = conn
            .query_row(
                "SELECT script, version FROM custom_metric WHERE key = ?1",
                [&def.key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let version = match previous {
            Some((script, v)) if script == def.script => v,
            Some((_, v)) => v + 1,
            None => 1,
        };
        conn.execute(
            "INSERT INTO custom_metric (key, name, unit, sports_json, script, version) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (key) DO UPDATE SET name = excluded.name, unit = excluded.unit,
               sports_json = excluded.sports_json, script = excluded.script, version = excluded.version",
            params![
                def.key,
                def.name,
                def.unit.as_str(),
                serde_json::to_string(&def.sports).unwrap_or_default(),
                def.script,
                version
            ],
        )?;
        drop(conn);
        self.reload_registry()?;
        Ok(CustomMetricDef {
            version,
            ..def.clone()
        })
    }

    pub fn delete_custom_metric(&self, key: &str) -> Result<()> {
        self.conn()
            .execute("DELETE FROM custom_metric WHERE key = ?1", [key])?;
        self.conn()
            .execute("DELETE FROM metric_value WHERE metric_key = ?1", [key])?;
        self.reload_registry()
    }

    /// Built-ins plus every stored custom metric that still compiles.
    pub fn reload_registry(&self) -> Result<()> {
        let engine = Arc::new(custom::engine());
        let extra: Vec<Box<dyn Metric>> = self
            .custom_metrics()?
            .iter()
            .filter_map(|d| custom::compile(d, engine.clone()).ok())
            .map(|m| Box::new(m) as Box<dyn Metric>)
            .collect();
        let registry = Registry::with(extra).map_err(|e| ServiceError::Invalid(e.to_string()))?;
        self.set_registry(registry);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DuplicatePolicy;

    #[test]
    fn custom_metric_lifecycle() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let ride = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../test-files/activities/20260201-110758-activity_21769983496.fit");
        lib.import_file(&ride, DuplicatePolicy::Ask);
        lib.recompute_stale(&mut |_, _| {}).unwrap();
        let id = lib.list_activities(&Default::default()).unwrap()[0].id;

        let def = CustomMetricDef {
            key: "hr_drift_proxy".into(),
            name: "Max HR minus average".into(),
            unit: Unit::Bpm,
            sports: vec![Sport::Bike],
            script: "metric(\"max_hr\") - metric(\"avg_hr\")".into(),
            version: 0,
        };
        let diag = lib.validate_custom_metric(&def, Some(id)).unwrap();
        assert!(diag.ok, "{diag:?}");
        assert!(diag.sample_value.unwrap() > 0.0);
        assert!(
            !lib.validate_custom_metric(
                &CustomMetricDef {
                    key: "np".into(),
                    ..def.clone()
                },
                None
            )
            .unwrap()
            .ok
        );

        let saved = lib.save_custom_metric(&def).unwrap();
        assert_eq!(saved.version, 1);
        assert_eq!(
            lib.stale_count().unwrap(),
            1,
            "registry change makes caches stale"
        );
        lib.recompute_stale(&mut |_, _| {}).unwrap();
        assert!(
            lib.activity_metrics(id)
                .unwrap()
                .contains_key("hr_drift_proxy")
        );

        let changed = lib
            .save_custom_metric(&CustomMetricDef {
                script: "1.0".into(),
                ..def
            })
            .unwrap();
        assert_eq!(changed.version, 2);
        lib.delete_custom_metric("hr_drift_proxy").unwrap();
        assert!(lib.custom_metrics().unwrap().is_empty());
        assert!(
            !lib.activity_metrics(id)
                .unwrap()
                .contains_key("hr_drift_proxy")
        );
    }
}
