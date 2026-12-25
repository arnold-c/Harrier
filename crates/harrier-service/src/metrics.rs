//! Metric computation and the cache of per-activity values and curves.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use harrier_core::{Activity, ActivityId, Profile};
use harrier_metrics::{ActivityCtx, MetricInfo, Registry, curves};
use harrier_store::metrics as repo;
use sha2::{Digest, Sha256};

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::processing::{RulesRecompute, rules_signature};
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
        self.registry_cell()
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// Swaps in a new registry (after custom metrics change). Every cache
    /// with a different signature becomes stale.
    pub fn set_registry(&self, registry: Registry) {
        *self
            .registry_cell()
            .write()
            .unwrap_or_else(|p| p.into_inner()) = Arc::new(registry);
    }

    /// The signature activity `a`'s metrics are computed under now.
    fn cache_signature_of(&self, a: &Activity) -> Result<String> {
        let channels =
            harrier_store::streams::channels_by_activity(&self.conn(), self.athlete(), Some(a.id))?
                .remove(&a.id)
                .unwrap_or_default();
        let rules = rules_signature(
            &self.processing_options()?,
            a.fields.sport,
            a.fields.sub_sport.as_deref(),
            &channels,
        );
        Ok(CacheSignature {
            registry: signature(&self.registry()),
            rules,
        }
        .to_string())
    }

    /// Each activity and whether its cached metrics are current, oldest
    /// first.
    fn freshness(&self) -> Result<Vec<(ActivityId, Freshness)>> {
        let registry = signature(&self.registry());
        let options = self.processing_options()?;
        let (caches, channels) = {
            let conn = self.conn();
            (
                repo::caches(&conn, self.athlete())?,
                harrier_store::streams::channels_by_activity(&conn, self.athlete(), None)?,
            )
        };
        let none = BTreeSet::new();
        Ok(caches
            .into_iter()
            .map(|c| {
                let now = CacheSignature {
                    registry: registry.clone(),
                    rules: rules_signature(
                        &options,
                        c.sport,
                        c.sub_sport.as_deref(),
                        channels.get(&c.id).unwrap_or(&none),
                    ),
                };
                (c.id, now.freshness_of(c.sig.as_deref()))
            })
            .collect())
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
        let signature = self.cache_signature_of(&activity)?;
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
    /// (done, total). Returns how many were computed. Activities only a
    /// change of the rules made stale wait for [`Library::recompute`]
    /// when the rules recompute on request.
    pub fn recompute_stale(&self, progress: &mut dyn FnMut(usize, usize)) -> Result<usize> {
        self.compute_all(&self.stale()?, progress)
    }

    /// Recomputes the activities `scope` covers, oldest first, reporting
    /// progress as (done, total). Returns how many were computed.
    pub fn recompute(
        &self,
        scope: RecomputeScope,
        progress: &mut dyn FnMut(usize, usize),
    ) -> Result<usize> {
        let ids: Vec<ActivityId> = self
            .freshness()?
            .into_iter()
            .filter(|(_, f)| scope == RecomputeScope::All || *f != Freshness::Current)
            .map(|(id, _)| id)
            .collect();
        self.compute_all(&ids, progress)
    }

    fn compute_all(
        &self,
        ids: &[ActivityId],
        progress: &mut dyn FnMut(usize, usize),
    ) -> Result<usize> {
        let profile = self.profile()?;
        for (i, id) in ids.iter().enumerate() {
            self.compute_metrics(*id, &profile)?;
            progress(i + 1, ids.len());
        }
        Ok(ids.len())
    }

    /// Number of activities [`Library::recompute_stale`] would compute.
    pub fn stale_count(&self) -> Result<usize> {
        Ok(self.stale()?.len())
    }

    /// How many activities' metrics are out of date, and why.
    pub fn metrics_status(&self) -> Result<MetricsStatus> {
        let freshness = self.freshness()?;
        let count = |f: Freshness| freshness.iter().filter(|(_, g)| *g == f).count() as u32;
        Ok(MetricsStatus {
            stale: count(Freshness::Stale),
            rules_changed: count(Freshness::RulesChanged),
            activities: freshness.len() as u32,
        })
    }

    /// Activities [`Library::recompute_stale`] computes, oldest first.
    fn stale(&self) -> Result<Vec<ActivityId>> {
        let rules_too = self.rules_recompute()? == RulesRecompute::Immediately;
        Ok(self
            .freshness()?
            .into_iter()
            .filter(|(_, f)| match f {
                Freshness::Current => false,
                Freshness::Stale => true,
                Freshness::RulesChanged => rules_too,
            })
            .map(|(id, _)| id)
            .collect())
    }
}

/// Which activities a recompute asked for covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum RecomputeScope {
    /// Those whose metrics are out of date, a change of the rules included.
    OutOfDate,
    /// Every activity, out of date or not.
    All,
}

/// How many activities' metrics are out of date, and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct MetricsStatus {
    /// Never computed, or changed since: edits, thresholds, metric
    /// definitions.
    pub stale: u32,
    /// Computed under processing rules that now do something else to
    /// their streams.
    pub rules_changed: u32,
    /// Every activity.
    pub activities: u32,
}

/// Whether an activity's cached metrics are current.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Freshness {
    Current,
    /// Never computed, marked stale (by edits, profile changes), or from
    /// another registry.
    Stale,
    /// Computed under rules that now do something else to its streams.
    RulesChanged,
}

/// What an activity's metrics are computed under: the registry, and what
/// the processing rules do to its streams. Stored as `registry` or
/// `registry+rules`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct CacheSignature {
    registry: String,
    rules: Option<String>,
}

impl CacheSignature {
    fn parse(saved: &str) -> Self {
        let (registry, rules) = match saved.split_once('+') {
            Some((r, p)) => (r, Some(p.to_string())),
            None => (saved, None),
        };
        Self {
            registry: registry.to_string(),
            rules,
        }
    }

    /// How metrics computed under `saved` stand against `self`.
    fn freshness_of(&self, saved: Option<&str>) -> Freshness {
        match saved.map(Self::parse) {
            None => Freshness::Stale,
            Some(s) if s.registry != self.registry => Freshness::Stale,
            Some(s) if s.rules != self.rules => Freshness::RulesChanged,
            Some(_) => Freshness::Current,
        }
    }
}

impl std::fmt::Display for CacheSignature {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.rules {
            Some(rules) => write!(f, "{}+{rules}", self.registry),
            None => f.write_str(&self.registry),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DuplicatePolicy;
    use chrono::NaiveDate;
    use harrier_core::{Sport, Threshold, ThresholdKind};

    #[test]
    fn signatures_tell_rule_changes_from_stale_caches() {
        let now = |rules: Option<&str>| CacheSignature {
            registry: "reg".into(),
            rules: rules.map(str::to_string),
        };
        assert_eq!(now(None).to_string(), "reg");
        assert_eq!(now(Some("abc")).to_string(), "reg+abc");
        assert_eq!(
            now(Some("abc")).freshness_of(Some("reg+abc")),
            Freshness::Current
        );
        assert_eq!(now(None).freshness_of(Some("reg")), Freshness::Current);
        assert_eq!(now(None).freshness_of(None), Freshness::Stale);
        assert_eq!(now(None).freshness_of(Some("old+abc")), Freshness::Stale);
        assert_eq!(
            now(Some("abc")).freshness_of(Some("reg")),
            Freshness::RulesChanged
        );
        assert_eq!(
            now(None).freshness_of(Some("reg+abc")),
            Freshness::RulesChanged
        );
    }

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
