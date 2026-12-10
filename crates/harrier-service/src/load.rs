//! Training load over time: the PMC, mean-max curves, test intervals and
//! critical power fitting.

use std::collections::BTreeMap;

use chrono::{NaiveDate, Utc};
use harrier_core::{ActivityId, Channel, Sport, Threshold, ThresholdKind, ZoneSet};
use harrier_metrics::cp::{self, CpFit, CpModel, Effort};
use harrier_metrics::pmc::{self, Lens, PmcConstants, PmcPoint};
use harrier_metrics::{curves, series, zones};
use harrier_store::cp::{self as repo, CpFitRow, TestInterval};
use harrier_store::metrics as metric_repo;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{Library, Result, ServiceError};

/// A best-effort curve on the duration grid. `activity_ids[i]` is the
/// activity that set `values[i]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct MeanMaxCurve {
    pub channel: Channel,
    pub durations: Vec<u32>,
    pub values: Vec<Option<f64>>,
    pub activity_ids: Vec<Option<ActivityId>>,
    pub per_kg: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum CpSource {
    /// Best efforts from the range's mean-max curve.
    All,
    /// Test intervals of activities marked as tests.
    Tests,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct CpFitRequest {
    pub sport: Sport,
    pub sub_sport: Option<String>,
    pub season_id: Option<i64>,
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    pub source: CpSource,
    pub model: CpModel,
    pub window_min_s: f64,
    pub window_max_s: f64,
    /// Effort keys to leave out.
    pub excluded: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct SavedCpFit {
    pub id: i64,
    pub sport: Sport,
    pub sub_sport: Option<String>,
    pub created_at: i64,
    pub fit: CpFit,
    /// The settings it was fitted with, to refit from.
    pub request: CpFitRequest,
}

/// Durations offered as candidate efforts from a curve, in seconds.
/// Includes short sprint efforts (1–45 s) for 3-parameter Morton fits alongside
/// standard severe-domain durations (1–60 min).
pub const CANDIDATE_DURATIONS: &[usize] = &[
    1, 5, 10, 15, 30, 45, 60, 120, 150, 180, 240, 300, 360, 420, 480, 600, 720, 900, 1200, 1500,
    1800, 2400, 3600, 5400, 7200, 10800,
];

impl Library {
    /// Daily load, CTL, ATL and TSB for a lens over an inclusive range.
    pub fn pmc(
        &self,
        lens: &Lens,
        from: NaiveDate,
        to: NaiveDate,
        k: PmcConstants,
    ) -> Result<Vec<PmcPoint>> {
        let mut daily: BTreeMap<NaiveDate, f64> = BTreeMap::new();
        let conn = self.conn();
        for src in &lens.sources {
            for row in metric_repo::rows(
                &conn,
                self.athlete(),
                &src.metric,
                None,
                Some(to),
                &src.sports,
            )? {
                *daily.entry(row.date).or_default() += row.value * src.scale;
            }
        }
        Ok(pmc::pmc(&daily, from, to, k))
    }

    /// The best-effort curve over a date range (or one activity), optionally
    /// in W/kg using each activity's weight on its date.
    pub fn mean_max(
        &self,
        channel: Channel,
        sports: &[Sport],
        from: Option<NaiveDate>,
        to: Option<NaiveDate>,
        activity: Option<ActivityId>,
        per_kg: bool,
    ) -> Result<MeanMaxCurve> {
        let rows = metric_repo::curves(&self.conn(), self.athlete(), channel, from, to, activity)?;
        let profile = if per_kg { Some(self.profile()?) } else { None };
        let grid = curves::grid();
        let mut values = vec![None::<f64>; grid.len()];
        let mut ids = vec![None; grid.len()];
        for row in rows
            .iter()
            .filter(|r| sports.is_empty() || sports.contains(&r.sport))
        {
            let scale = match &profile {
                Some(p) => match p.activity_weight(row.weight_kg, row.date) {
                    Some(w) if w.kg > 0.0 => 1.0 / w.kg,
                    _ => continue,
                },
                None => 1.0,
            };
            for (i, v) in row.curve.iter().enumerate() {
                let v = *v as f64 * scale;
                if v.is_finite() && values[i].is_none_or(|b| v > b) {
                    values[i] = Some(v);
                    ids[i] = Some(row.activity_id);
                }
            }
        }
        Ok(MeanMaxCurve {
            channel,
            durations: grid.iter().map(|d| *d as u32).collect(),
            values,
            activity_ids: ids,
            per_kg,
        })
    }

    pub fn test_intervals(&self, activity: ActivityId) -> Result<Vec<TestInterval>> {
        Ok(repo::test_intervals(&self.conn(), activity)?)
    }

    /// Marks `start_s..end_s` of an activity as a test interval, storing its
    /// average power and speed.
    pub fn add_test_interval(
        &self,
        activity: ActivityId,
        start_s: f64,
        end_s: f64,
    ) -> Result<TestInterval> {
        if end_s <= start_s {
            return Err(ServiceError::Invalid(
                "interval must end after it starts".into(),
            ));
        }
        let streams = self.streams(activity, &[Channel::Power, Channel::Speed])?;
        let range = |c| {
            let v = streams.get(c)?;
            let (a, b) = (start_s.max(0.0) as usize, (end_s as usize).min(v.len()));
            (a < b).then(|| &v[a..b])
        };
        let mut t = TestInterval {
            id: None,
            activity_id: activity,
            start_s,
            end_s,
            duration_s: end_s - start_s,
            avg_power: range(Channel::Power).map(|v| {
                v.iter().map(|p| series::finite_or_zero(*p)).sum::<f64>() / v.len() as f64
            }),
            avg_speed: range(Channel::Speed).and_then(series::mean),
        };
        t.id = Some(repo::insert_test_interval(&self.conn(), &t)?);
        Ok(t)
    }

    /// Marks a whole lap as a test interval.
    pub fn add_test_interval_from_lap(
        &self,
        activity: ActivityId,
        lap_idx: u32,
    ) -> Result<TestInterval> {
        let lap = self
            .laps(activity)?
            .into_iter()
            .find(|l| l.idx == lap_idx)
            .ok_or_else(|| ServiceError::Invalid(format!("no lap {lap_idx}")))?;
        self.add_test_interval(activity, lap.start_s, lap.end_s)
    }

    pub fn delete_test_interval(&self, id: i64) -> Result<()> {
        Ok(repo::delete_test_interval(&self.conn(), id)?)
    }

    /// The efforts a fit would use, before fitting.
    pub fn cp_efforts(&self, req: &CpFitRequest) -> Result<Vec<Effort>> {
        let in_window = |d: f64| d >= req.window_min_s && d <= req.window_max_s;
        let mut efforts: Vec<Effort> = match req.source {
            CpSource::All => {
                let curve =
                    self.mean_max(Channel::Power, &[req.sport], req.from, req.to, None, false)?;
                let dates: BTreeMap<ActivityId, NaiveDate> = self
                    .list_activities(&harrier_store::activities::ActivityFilter {
                        from: req.from,
                        to: req.to,
                        sports: vec![req.sport],
                        ..Default::default()
                    })?
                    .into_iter()
                    .map(|a| (a.id, a.local_date()))
                    .collect();
                CANDIDATE_DURATIONS
                    .iter()
                    .filter(|d| in_window(**d as f64))
                    .filter_map(|d| {
                        let i = curve.durations.iter().position(|g| *g as usize == *d)?;
                        let id = curve.activity_ids[i];
                        Some(Effort {
                            key: format!("curve:{d}"),
                            duration_s: *d as f64,
                            power: curve.values[i]?,
                            activity_id: id,
                            date: id.and_then(|id| dates.get(&id).copied()),
                            excluded: false,
                        })
                    })
                    .collect()
            }
            CpSource::Tests => repo::test_intervals_in_range(
                &self.conn(),
                self.athlete(),
                req.sport,
                req.sub_sport.as_deref(),
                req.from,
                req.to,
            )?
            .into_iter()
            .filter(|(t, _)| in_window(t.duration_s))
            .filter_map(|(t, date)| {
                Some(Effort {
                    key: format!("test:{}", t.id?),
                    duration_s: t.duration_s,
                    power: t.avg_power?,
                    activity_id: Some(t.activity_id),
                    date: Some(date),
                    excluded: false,
                })
            })
            .collect(),
        };
        for e in &mut efforts {
            e.excluded = req.excluded.contains(&e.key);
        }
        Ok(efforts)
    }

    /// Fits CP and saves the fit, so a threshold saved from it can link back.
    ///
    /// When fitting from a mean-max curve (`CpSource::All`), uses upper-envelope
    /// fitting so the model curve never dips below observed best efforts. When
    /// fitting explicit `CpSource::Tests`, uses variable-projection least squares.
    pub fn fit_cp(&self, req: &CpFitRequest) -> Result<SavedCpFit> {
        let efforts = self.cp_efforts(req)?;
        let fit = match req.source {
            CpSource::All => cp::fit_envelope(&efforts, req.model),
            CpSource::Tests => cp::fit(&efforts, req.model),
        }
        .map_err(|e| ServiceError::Invalid(e.to_string()))?;
        let created_at = Utc::now().timestamp();
        let row = CpFitRow {
            id: None,
            sport: req.sport,
            sub_sport: req.sub_sport.clone(),
            season_id: req.season_id,
            date_from: req.from,
            date_to: req.to,
            source_mode: serde_json::to_value(req.source)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_default(),
            model: serde_json::to_value(req.model)
                .ok()
                .and_then(|v| v.as_str().map(str::to_string))
                .unwrap_or_default(),
            window_min_s: req.window_min_s,
            window_max_s: req.window_max_s,
            cp: fit.cp,
            w_prime: fit.w_prime,
            pmax: fit.pmax,
            r2: fit.r2,
            see: fit.see,
            fit_json: serde_json::to_string(&fit)
                .map_err(|e| ServiceError::Invalid(e.to_string()))?,
            created_at,
        };
        let id = repo::insert_cp_fit(&self.conn(), self.athlete(), &row)?;
        Ok(SavedCpFit {
            id,
            sport: req.sport,
            sub_sport: req.sub_sport.clone(),
            created_at,
            request: CpFitRequest {
                excluded: fit
                    .efforts
                    .iter()
                    .filter(|e| e.excluded)
                    .map(|e| e.key.clone())
                    .collect(),
                ..req.clone()
            },
            fit,
        })
    }

    /// Deletes a saved fit. Thresholds saved from it are kept; their source
    /// still names the fit id.
    pub fn delete_cp_fit(&self, id: i64) -> Result<()> {
        Ok(repo::delete_cp_fit(&self.conn(), id)?)
    }

    pub fn cp_fits(&self, sport: Option<Sport>) -> Result<Vec<SavedCpFit>> {
        repo::cp_fits(&self.conn(), self.athlete(), sport)?
            .into_iter()
            .map(saved)
            .collect()
    }

    pub fn cp_fit(&self, id: i64) -> Result<SavedCpFit> {
        saved(repo::cp_fit(&self.conn(), id)?)
    }

    /// Saves CP and W′ from a fit as thresholds valid from `valid_from`
    /// (default: the latest effort's date).
    pub fn save_cp_thresholds(
        &self,
        fit_id: i64,
        valid_from: Option<NaiveDate>,
    ) -> Result<Vec<Threshold>> {
        let s = self.cp_fit(fit_id)?;
        let from = valid_from
            .or_else(|| {
                s.fit
                    .efforts
                    .iter()
                    .filter(|e| !e.excluded)
                    .filter_map(|e| e.date)
                    .max()
            })
            .unwrap_or_else(|| Utc::now().date_naive());
        let source = format!("cp_fit:{fit_id}");
        [
            (ThresholdKind::Cp, s.fit.cp),
            (ThresholdKind::WPrime, s.fit.w_prime),
        ]
        .into_iter()
        .map(|(kind, value)| {
            self.upsert_threshold(&Threshold {
                id: None,
                sport: Some(s.sport),
                sub_sport: s.sub_sport.clone(),
                kind,
                value,
                valid_from: from,
                source: source.clone(),
            })
        })
        .collect()
    }

    pub fn zone_templates(&self) -> Vec<zones::ZoneTemplate> {
        zones::builtin_templates()
    }

    /// A zone set from a template for a fit's sport, not yet saved.
    pub fn propose_zones(
        &self,
        template_id: &str,
        fit_id: Option<i64>,
        valid_from: NaiveDate,
    ) -> Result<ZoneSet> {
        let t = self
            .zone_templates()
            .into_iter()
            .find(|t| t.id == template_id)
            .ok_or_else(|| ServiceError::Invalid(format!("no zone template {template_id}")))?;
        let (sport, sub, source) = match fit_id {
            Some(id) => {
                let f = self.cp_fit(id)?;
                (Some(f.sport), f.sub_sport, format!("cp_fit:{id}"))
            }
            None => (None, None, format!("template:{template_id}")),
        };
        Ok(zones::propose(&t, sport, sub, valid_from, &source))
    }
}

fn saved(row: CpFitRow) -> Result<SavedCpFit> {
    let invalid = |e: serde_json::Error| ServiceError::Invalid(e.to_string());
    let fit: CpFit = serde_json::from_str(&row.fit_json).map_err(invalid)?;
    let source: CpSource =
        serde_json::from_value(serde_json::Value::String(row.source_mode)).map_err(invalid)?;
    let model: CpModel =
        serde_json::from_value(serde_json::Value::String(row.model)).map_err(invalid)?;
    let request = CpFitRequest {
        sport: row.sport,
        sub_sport: row.sub_sport.clone(),
        season_id: row.season_id,
        from: row.date_from,
        to: row.date_to,
        source,
        model,
        window_min_s: row.window_min_s,
        window_max_s: row.window_max_s,
        excluded: fit
            .efforts
            .iter()
            .filter(|e| e.excluded)
            .map(|e| e.key.clone())
            .collect(),
    };
    Ok(SavedCpFit {
        id: row.id.unwrap_or_default(),
        sport: row.sport,
        sub_sport: row.sub_sport,
        created_at: row.created_at,
        fit,
        request,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DuplicatePolicy;
    use harrier_store::activities::ActivityPatch;

    fn library_with_fixtures() -> (tempfile::TempDir, Library) {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let fixtures = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../activities");
        for f in crate::import::collect_files(&[fixtures]).unwrap() {
            lib.import_file(&f, DuplicatePolicy::Ask);
        }
        (dir, lib)
    }

    fn ski(lib: &Library) -> ActivityId {
        lib.list_activities(&Default::default())
            .unwrap()
            .into_iter()
            .find(|a| a.fields.sport == Sport::Ski)
            .unwrap()
            .id
    }

    #[test]
    fn pmc_from_cached_loads() {
        let (_d, lib) = library_with_fixtures();
        let d = NaiveDate::from_ymd_opt(2025, 1, 2).unwrap();
        lib.upsert_threshold(&Threshold {
            id: None,
            sport: Some(Sport::Ski),
            sub_sport: None,
            kind: ThresholdKind::Ftp,
            value: 139.0,
            valid_from: d,
            source: "manual".into(),
        })
        .unwrap();
        lib.recompute_stale(&mut |_, _| {}).unwrap();
        let lens = Lens {
            name: "ski".into(),
            sources: vec![pmc::LoadSource {
                metric: "load".into(),
                sports: vec![Sport::Ski],
                scale: 1.0,
            }],
        };
        let p = lib
            .pmc(&lens, d, d + chrono::Days::new(6), PmcConstants::default())
            .unwrap();
        assert_eq!(p.len(), 7);
        assert!(p[0].load > 100.0);
        // One hard day: fitness decays slowly, fatigue quickly but from
        // higher, so form stays negative for the week.
        assert!(p[6].ctl < p[0].ctl && p[6].ctl > 0.0);
        assert!(p[6].tsb < 0.0);
    }

    #[test]
    fn curve_and_cp_from_all_activities_and_tests() {
        let (_d, lib) = library_with_fixtures();
        lib.recompute_stale(&mut |_, _| {}).unwrap();
        let curve = lib
            .mean_max(Channel::Power, &[Sport::Ski], None, None, None, false)
            .unwrap();
        assert!(curve.values[0].unwrap() >= 418.0 - 1e-3);
        assert!(curve.activity_ids[0].is_some());

        let mut req = CpFitRequest {
            sport: Sport::Ski,
            sub_sport: None,
            season_id: None,
            from: None,
            to: None,
            source: CpSource::All,
            model: CpModel::TwoParam,
            window_min_s: 120.0,
            window_max_s: 1200.0,
            excluded: vec!["curve:120".into()],
        };
        let efforts = lib.cp_efforts(&req).unwrap();
        assert!(efforts.len() >= 8);
        assert!(
            efforts
                .iter()
                .find(|e| e.key == "curve:120")
                .unwrap()
                .excluded
        );
        let saved = lib.fit_cp(&req).unwrap();
        assert!(saved.fit.cp > 0.0);
        let thresholds = lib.save_cp_thresholds(saved.id, None).unwrap();
        assert_eq!(thresholds[0].source, format!("cp_fit:{}", saved.id));
        assert_eq!(
            thresholds[0].valid_from,
            NaiveDate::from_ymd_opt(2025, 1, 2).unwrap()
        );
        let zones = lib
            .propose_zones("bike-cp-5", Some(saved.id), thresholds[0].valid_from)
            .unwrap();
        assert_eq!(zones.sport, Some(Sport::Ski));

        // Test-effort mode uses only intervals of activities marked as tests.
        let id = ski(&lib);
        lib.update_activity(
            id,
            &ActivityPatch {
                is_test: Some(true),
                ..Default::default()
            },
        )
        .unwrap();
        lib.add_test_interval(id, 0.0, 300.0).unwrap();
        lib.add_test_interval_from_lap(id, 0).unwrap();
        lib.add_test_interval(id, 3000.0, 4200.0).unwrap();
        req.source = CpSource::Tests;
        req.excluded.clear();
        assert_eq!(lib.cp_efforts(&req).unwrap().len(), 3);
        let fits = lib.cp_fits(Some(Sport::Ski)).unwrap();
        assert_eq!(fits.len(), 1);
        // A saved fit carries the settings to refit from.
        assert_eq!(fits[0].request.excluded, vec!["curve:120".to_string()]);
        assert_eq!(fits[0].request.source, CpSource::All);
        lib.delete_cp_fit(fits[0].id).unwrap();
        assert!(lib.cp_fits(Some(Sport::Ski)).unwrap().is_empty());
        assert!(lib.cp_fit(fits[0].id).is_err());
    }
}
