//! Athlete profile operations: settings, body metrics, thresholds, zones.

use chrono::NaiveDate;
use harrier_core::{Athlete, BodyMetric, Profile, Threshold, ZonePriority, ZoneSet};
use harrier_store::profile as repo;
use harrier_store::rusqlite::params;

use crate::food_tracker::TREND_KIND;
use crate::{Library, Result};

impl Library {
    pub fn athlete_settings(&self) -> Result<Athlete> {
        Ok(repo::athlete(&self.conn(), self.athlete())?)
    }

    pub fn update_athlete_settings(&self, a: &Athlete) -> Result<Athlete> {
        let a = Athlete {
            id: self.athlete(),
            zone_priorities: a.zone_priorities.iter().map(without_repeats).collect(),
            ..a.clone()
        };
        repo::update_athlete(&self.conn(), &a)?;
        self.profile_changed(None)?;
        Ok(a)
    }

    /// Everything dated about the athlete, for metric computation, with
    /// the trend weights when activities use them.
    pub fn profile(&self) -> Result<Profile> {
        let trend_weights = self.trend_weights_in_use()?;
        Ok(Profile {
            trend_weights,
            ..repo::load_profile(&self.conn(), self.athlete())?
        })
    }

    pub fn body_metrics(
        &self,
        kinds: &[String],
        from: Option<NaiveDate>,
        to: Option<NaiveDate>,
    ) -> Result<Vec<BodyMetric>> {
        Ok(repo::body_metrics(
            &self.conn(),
            self.athlete(),
            kinds,
            from,
            to,
        )?)
    }

    /// Saves a body metric, replacing any value of the same kind that day.
    pub fn upsert_body_metric(&self, m: &BodyMetric) -> Result<BodyMetric> {
        let id = match repo::upsert_body_metric(&self.conn(), self.athlete(), m, true)? {
            repo::Upsert::Added(id) | repo::Upsert::Overwritten(id) | repo::Upsert::Skipped(id) => {
                id
            }
        };
        if m.kind == "weight" || m.kind == TREND_KIND {
            self.profile_changed(Some(m.date))?;
        }
        Ok(BodyMetric {
            id: Some(id),
            ..m.clone()
        })
    }

    pub fn delete_body_metric(&self, id: i64) -> Result<()> {
        let conn = self.conn();
        let date: Option<String> = conn
            .query_row(
                "SELECT local_date FROM body_metric WHERE id = ?1 AND kind IN ('weight', ?2)",
                params![id, TREND_KIND],
                |r| r.get(0),
            )
            .ok();
        repo::delete_body_metric(&conn, id)?;
        drop(conn);
        if let Some(d) = date.and_then(|d| d.parse().ok()) {
            self.profile_changed(Some(d))?;
        }
        Ok(())
    }

    pub fn thresholds(&self) -> Result<Vec<Threshold>> {
        Ok(repo::thresholds(&self.conn(), self.athlete())?)
    }

    pub fn upsert_threshold(&self, t: &Threshold) -> Result<Threshold> {
        let conn = self.conn();
        let before = t.id.and_then(|id| {
            repo::thresholds(&conn, self.athlete())
                .ok()?
                .into_iter()
                .find(|x| x.id == Some(id))
        });
        let id = repo::upsert_threshold(&conn, self.athlete(), t)?;
        drop(conn);
        self.profile_changed(Some(earliest(t.valid_from, before.map(|b| b.valid_from))))?;
        Ok(Threshold {
            id: Some(id),
            ..t.clone()
        })
    }

    pub fn delete_threshold(&self, id: i64) -> Result<()> {
        let removed = repo::delete_threshold(&self.conn(), id)?;
        if let Some(t) = removed {
            self.profile_changed(Some(t.valid_from))?;
        }
        Ok(())
    }

    pub fn zone_sets(&self) -> Result<Vec<ZoneSet>> {
        Ok(repo::zone_sets(&self.conn(), self.athlete())?)
    }

    pub fn upsert_zone_set(&self, z: &ZoneSet) -> Result<ZoneSet> {
        let id = repo::upsert_zone_set(&self.conn(), self.athlete(), z)?;
        if let Some(fit_id) = z
            .source
            .strip_prefix("cp_fit:")
            .and_then(|s| s.parse::<i64>().ok())
        {
            let _ = harrier_store::cp::mark_cp_fit_saved(&self.conn(), fit_id);
        }
        self.profile_changed(Some(z.valid_from))?;
        Ok(ZoneSet {
            id: Some(id),
            ..z.clone()
        })
    }

    pub fn delete_zone_set(&self, id: i64) -> Result<()> {
        repo::delete_zone_set(&self.conn(), id)?;
        self.profile_changed(None)?;
        Ok(())
    }

    /// Called after any dated profile value changes. `from` is the first
    /// date affected, or `None` for everything. Metric recomputation hooks
    /// in here.
    pub(crate) fn profile_changed(&self, from: Option<NaiveDate>) -> Result<()> {
        harrier_store::metrics::mark_stale(&self.conn(), self.athlete(), from)?;
        Ok(())
    }
}

/// A priority naming each kind once, where it first appears.
fn without_repeats(p: &ZonePriority) -> ZonePriority {
    let mut kinds = Vec::new();
    for k in &p.kinds {
        if !kinds.contains(k) {
            kinds.push(*k);
        }
    }
    ZonePriority { kinds, ..p.clone() }
}

fn earliest(a: NaiveDate, b: Option<NaiveDate>) -> NaiveDate {
    b.map_or(a, |b| a.min(b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use harrier_core::{Sport, ThresholdKind, ZoneKind};

    #[test]
    fn profile_operations() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let mut a = lib.athlete_settings().unwrap();
        a.default_weight_kg = Some(70.0);
        a.zone_priorities = vec![ZonePriority {
            sport: None,
            sub_sport: None,
            kinds: vec![ZoneKind::Hr, ZoneKind::Power, ZoneKind::Hr],
        }];
        lib.update_athlete_settings(&a).unwrap();
        assert_eq!(
            lib.athlete_settings().unwrap().zone_priorities[0].kinds,
            [ZoneKind::Hr, ZoneKind::Power]
        );

        let d = NaiveDate::from_ymd_opt(2025, 1, 1).unwrap();
        let w = BodyMetric {
            id: None,
            date: d,
            time: None,
            kind: "weight".into(),
            value: 71.0,
            unit: "kg".into(),
            source: "manual".into(),
        };
        let saved = lib.upsert_body_metric(&w).unwrap();
        lib.upsert_body_metric(&BodyMetric { value: 72.0, ..w })
            .unwrap();
        assert_eq!(lib.body_metrics(&[], None, None).unwrap().len(), 1);
        assert_eq!(lib.profile().unwrap().weight(d).unwrap().kg, 72.0);
        lib.delete_body_metric(saved.id.unwrap()).unwrap();
        assert_eq!(lib.profile().unwrap().weight(d).unwrap().kg, 70.0);

        let t = lib
            .upsert_threshold(&Threshold {
                id: None,
                sport: Some(Sport::Bike),
                sub_sport: None,
                kind: ThresholdKind::Ftp,
                value: 250.0,
                valid_from: d,
                source: "manual".into(),
            })
            .unwrap();
        assert_eq!(lib.thresholds().unwrap().len(), 1);
        lib.delete_threshold(t.id.unwrap()).unwrap();
        assert!(lib.thresholds().unwrap().is_empty());
    }
}
