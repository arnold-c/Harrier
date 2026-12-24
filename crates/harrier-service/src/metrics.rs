//! Metric computation and the cache of per-activity values and curves.

use std::collections::BTreeMap;
use std::sync::Arc;

use harrier_core::{ActivityId, Profile};
use harrier_metrics::{ActivityCtx, MetricInfo, Registry, curves};
use harrier_store::metrics as repo;
use sha2::{Digest, Sha256};

use crate::{Library, Result};

/// Identifies a registry's keys and versions; a change makes caches stale.
pub fn signature(registry: &Registry) -> String {
    let mut keys: Vec<String> = registry
        .infos()
        .map(|i| format!("{}@{}", i.key, i.version))
        .collect();
    keys.sort();
    hex::encode(&Sha256::digest(keys.join(",").as_bytes())[..8])
}

impl Library {
    pub fn registry(&self) -> Arc<Registry> {
        self.registry
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// Swaps in a new registry (after custom metrics change). Every cache
    /// with a different signature becomes stale.
    pub fn set_registry(&self, registry: Registry) {
        *self.registry.write().unwrap_or_else(|p| p.into_inner()) = Arc::new(registry);
    }

    /// The metric cache's signature: the registry's, and the processing
    /// rules' when they are not the defaults. A change makes caches stale.
    fn cache_signature(&self) -> Result<String> {
        let registry = signature(&self.registry());
        Ok(match self.processing_signature()? {
            Some(rules) => format!("{registry}+{rules}"),
            None => registry,
        })
    }

    pub fn metric_infos(&self) -> Vec<MetricInfo> {
        self.registry().infos().cloned().collect()
    }

    pub fn activity_metrics(&self, id: ActivityId) -> Result<BTreeMap<String, f64>> {
        Ok(repo::for_activity(&self.conn(), id)?)
    }

    /// Computes and caches one activity's metrics and mean-max curves, then
    /// matches it to a planned workout of its day.
    pub fn compute_metrics(
        &self,
        id: ActivityId,
        profile: &Profile,
    ) -> Result<BTreeMap<String, f64>> {
        let registry = self.registry();
        let activity = self.activity(id)?;
        let streams = self.streams(id, &[])?;
        let laps = self.laps(id)?;
        let sets = self.sets(id)?;
        let ctx = ActivityCtx::new(&activity, &streams, &laps, &sets, profile);
        let values = registry.compute(&ctx);
        let rows: Vec<(String, f64, u32)> = values
            .iter()
            .map(|(k, v)| (k.clone(), *v, registry.info(k).map_or(0, |i| i.version)))
            .collect();
        let curves: Vec<_> = curves::CURVE_CHANNELS
            .iter()
            .filter_map(|c| Some((*c, curves::mean_max(streams.get(*c)?, *c))))
            .collect();
        let signature = self.cache_signature()?;
        {
            let conn = self.conn();
            let tx = conn.unchecked_transaction()?;
            repo::save(&tx, id, &rows, &signature)?;
            repo::save_curves(&tx, id, &curves)?;
            tx.commit()?;
        }
        self.update_bounds(id, &streams)?;
        self.match_activity_to_plan(id)?;
        Ok(values)
    }

    /// Recomputes every stale activity, oldest first, reporting progress as
    /// (done, total). Returns how many were computed.
    pub fn recompute_stale(&self, progress: &mut dyn FnMut(usize, usize)) -> Result<usize> {
        let sig = self.cache_signature()?;
        let ids = repo::stale(&self.conn(), self.athlete(), &sig)?;
        let profile = self.profile()?;
        for (i, id) in ids.iter().enumerate() {
            self.compute_metrics(*id, &profile)?;
            progress(i + 1, ids.len());
        }
        Ok(ids.len())
    }

    /// Number of activities waiting for metrics.
    pub fn stale_count(&self) -> Result<usize> {
        let sig = self.cache_signature()?;
        Ok(repo::stale(&self.conn(), self.athlete(), &sig)?.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DuplicatePolicy;
    use chrono::NaiveDate;
    use harrier_core::{Sport, Threshold, ThresholdKind};

    #[test]
    fn imported_activities_get_metrics_and_follow_threshold_changes() {
        harrier_fixtures::require!("activities");
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let fixtures = harrier_fixtures::path("activities");
        for f in crate::import::collect_files(&[fixtures]).unwrap() {
            lib.import_file(&f, DuplicatePolicy::Ask);
        }
        assert_eq!(lib.stale_count().unwrap(), 3);
        assert_eq!(lib.recompute_stale(&mut |_, _| {}).unwrap(), 3);
        assert_eq!(lib.stale_count().unwrap(), 0);

        // The ski file has power; give skiing an FTP valid from its date on.
        let ski = lib
            .list_activities(&Default::default())
            .unwrap()
            .into_iter()
            .find(|a| a.fields.sport == Sport::Ski)
            .unwrap();
        assert!(!lib.activity_metrics(ski.id).unwrap().contains_key("tss"));
        lib.upsert_threshold(&Threshold {
            id: None,
            sport: Some(Sport::Ski),
            sub_sport: None,
            kind: ThresholdKind::Ftp,
            value: 139.0,
            valid_from: NaiveDate::from_ymd_opt(2025, 1, 2).unwrap(),
            source: "manual".into(),
        })
        .unwrap();
        // Only the ski day and later are stale.
        assert_eq!(lib.stale_count().unwrap(), 2);
        lib.recompute_stale(&mut |_, _| {}).unwrap();
        let m = lib.activity_metrics(ski.id).unwrap();
        // Garmin reported NP 113 and TSS 137.6 against FTP 139 for this file.
        assert!((m["np"] - 113.0).abs() < 3.0, "np {}", m["np"]);
        assert!((m["tss"] - 137.6).abs() < 15.0, "tss {}", m["tss"]);
        let curve = repo::curves(
            &lib.conn(),
            1,
            harrier_core::Channel::Power,
            None,
            None,
            Some(ski.id),
        )
        .unwrap();
        assert_eq!(curve[0].curve.len(), curves::grid().len());
    }
}
