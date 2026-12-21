//! Training load over time: the PMC, mean-max curves, test intervals and
//! critical power fitting.

use std::collections::BTreeMap;

use chrono::{Duration, NaiveDate, Utc};
use harrier_core::{ActivityId, Channel, Sport, Threshold, ThresholdKind, ZoneSet};
use harrier_metrics::cp::{self, CpFit, CpModel, Effort};
use harrier_metrics::pmc::{self, Lens, PmcConstants, PmcPoint};
use harrier_metrics::{curves, series, zones};
use harrier_model::capacity::{
    FilterStep, KalmanState, StateParams, predict_step, rts_smoother, update_exact_student_t,
    update_lower_bound,
};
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

/// One smoothed point on the rolling Kalman CP / W′ / Pmax history series.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct KalmanCpPoint {
    pub date: NaiveDate,
    pub cp: f64,
    pub cp_sd: f64,
    pub w_prime: f64,
    pub w_prime_sd: f64,
    pub pmax: f64,
    pub pmax_sd: f64,
    /// Unsmoothed rolling-window eCP estimate on this date, when enough efforts existed.
    pub raw_cp: Option<f64>,
}

/// One horizontal CP fit or manual-threshold span overlaid on the Kalman CP chart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct CpFitSpan {
    pub id: Option<i64>,
    /// `"extended"`, `"three_param"`, `"two_param"`, or `"manual"`.
    pub model: String,
    pub cp: f64,
    pub w_prime: Option<f64>,
    pub pmax: Option<f64>,
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// True when backed by an active dated CP threshold used for load calculations.
    pub active: bool,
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
        Ok(pmc::pmc(&self.daily_load(lens, to)?, from, to, k))
    }

    /// A lens's load per day of activities up to `to`.
    pub fn daily_load(&self, lens: &Lens, to: NaiveDate) -> Result<BTreeMap<NaiveDate, f64>> {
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
        Ok(daily)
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
            saved: false,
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

    /// Marks a cached draft fit as saved so it stays in "Previous fits".
    pub fn save_cp_fit(&self, id: i64) -> Result<()> {
        Ok(repo::mark_cp_fit_saved(&self.conn(), id)?)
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
        repo::mark_cp_fit_saved(&self.conn(), fit_id)?;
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

    /// Rolling Kalman-smoothed `CP`, `W′`, and `Pmax` trajectory computed from
    /// stored mean-max power curves over a trailing window (default 60 days).
    ///
    /// Works directly from raw power curves without requiring saved thresholds:
    /// each weekly step combines the trailing window's MMP curve, runs the
    /// outlier-resistant Extended CP (`eCP`) envelope fit, feeds it into a
    /// Student-t / censored Kalman filter, and applies an RTS backward smoother.
    pub fn kalman_cp_history(
        &self,
        sport: Sport,
        from: NaiveDate,
        to: NaiveDate,
        window_days: u32,
    ) -> Result<Vec<KalmanCpPoint>> {
        let window_days = window_days.clamp(14, 365) as i64;
        let mut rows: Vec<_> = metric_repo::curves(
            &self.conn(),
            self.athlete(),
            Channel::Power,
            None,
            Some(to),
            None,
        )?
        .into_iter()
        .filter(|r| r.sport == sport)
        .collect();
        if rows.is_empty() {
            return Ok(Vec::new());
        }
        rows.sort_by_key(|r| r.date);

        let first_date = rows[0].date;
        let last_activity_date = rows.last().unwrap().date;
        let effective_to = to.min(last_activity_date + Duration::days(14));
        if effective_to < first_date {
            return Ok(Vec::new());
        }
        let all_time_sentinel = NaiveDate::from_ymd_opt(2000, 1, 1).unwrap();
        let warmup_from = if from <= all_time_sentinel {
            first_date
        } else {
            (from - Duration::days(180)).max(first_date)
        };
        let output_from = if from <= all_time_sentinel {
            first_date
        } else {
            from.max(first_date)
        };

        let grid = curves::grid();
        let cand_idx: Vec<(usize, f64)> = CANDIDATE_DURATIONS
            .iter()
            .copied()
            .filter(|&d| d >= 5 && d <= 3600)
            .filter_map(|d| grid.binary_search(&d).ok().map(|i| (i, d as f64)))
            .collect();

        let step_days = 7i64;
        let mut dates: Vec<NaiveDate> = Vec::new();
        let mut d = warmup_from;
        while d <= effective_to {
            dates.push(d);
            d += Duration::days(step_days);
        }
        if dates.last().is_none_or(|&last| last < effective_to) {
            dates.push(effective_to);
        }

        // First pass: evaluate rolling-window eCP fits (caching unchanged windows).
        let mut raw_fits: Vec<(NaiveDate, Option<(CpFit, bool, bool)>, bool)> =
            Vec::with_capacity(dates.len());
        let mut prev_fp: Option<(i64, i64, usize)> = None;
        let mut prev_fit: Option<(CpFit, bool, bool)> = None;

        for &day in &dates {
            let win_start = day - Duration::days(window_days);
            let lo = rows.partition_point(|r| r.date < win_start);
            let hi = rows.partition_point(|r| r.date <= day);
            let slice = &rows[lo..hi];
            let recent_activity = slice
                .last()
                .is_some_and(|r| r.date > day - Duration::days(step_days));

            if slice.is_empty() {
                raw_fits.push((day, None, false));
                continue;
            }
            let fp = (
                slice.first().unwrap().activity_id,
                slice.last().unwrap().activity_id,
                slice.len(),
            );
            let fit_entry = if prev_fp == Some(fp) {
                prev_fit.clone()
            } else {
                let mut efforts = Vec::with_capacity(cand_idx.len());
                for &(idx, dur_s) in &cand_idx {
                    let mut best: Option<(f64, NaiveDate, ActivityId)> = None;
                    for row in slice {
                        if let Some(&v) = row.curve.get(idx) {
                            let v = v as f64;
                            if v.is_finite() && v > 0.0 && best.is_none_or(|b| v > b.0) {
                                best = Some((v, row.date, row.activity_id));
                            }
                        }
                    }
                    if let Some((power, date, aid)) = best {
                        efforts.push(Effort {
                            key: format!("curve:{}", dur_s as u32),
                            duration_s: dur_s,
                            power,
                            activity_id: Some(aid),
                            date: Some(date),
                            excluded: false,
                        });
                    }
                }
                let has_long = efforts.iter().any(|e| e.duration_s >= cp::LONG_EFFORT_S);
                let has_short = efforts.iter().any(|e| e.duration_s <= 60.0);
                let fitted = if efforts.len() >= 3 && efforts.iter().any(|e| e.duration_s >= 300.0)
                {
                    cp::fit_envelope(&efforts, CpModel::Extended)
                        .or_else(|_| cp::fit_envelope(&efforts, CpModel::TwoParam))
                        .ok()
                        .map(|f| (f, has_long, has_short))
                } else {
                    None
                };
                prev_fp = Some(fp);
                prev_fit = fitted.clone();
                fitted
            };
            raw_fits.push((day, fit_entry, recent_activity));
        }

        // Seed the three Kalman filters from the first valid rolling eCP fit.
        let Some((first_fit, _, _)) = raw_fits.iter().find_map(|(_, f, _)| f.as_ref()) else {
            return Ok(Vec::new());
        };

        let mut cp_params = StateParams::default_bike_cp();
        cp_params.process_noise_b = 1.6;
        let mut wp_params = StateParams::default_bike_w_prime();
        wp_params.process_noise_b = 350.0;
        let mut pm_params = StateParams::default_bike_pmax();
        pm_params.process_noise_b = 10.0;

        let mut cp_state = KalmanState::initial(first_fit.cp, 18.0);
        let mut wp_state = KalmanState::initial(first_fit.w_prime, 4000.0);
        let mut pm_state =
            KalmanState::initial(first_fit.pmax.unwrap_or(first_fit.cp * 3.5), 120.0);

        let mut cp_steps = Vec::with_capacity(raw_fits.len());
        let mut wp_steps = Vec::with_capacity(raw_fits.len());
        let mut pm_steps = Vec::with_capacity(raw_fits.len());
        let mut gap_days = 0.0;

        for (i, &(_day, ref fit_opt, recent_activity)) in raw_fits.iter().enumerate() {
            let dt = if i == 0 {
                1.0
            } else {
                (raw_fits[i].0 - raw_fits[i - 1].0).num_days().max(1) as f64
            };
            if recent_activity {
                gap_days = 0.0;
            } else {
                gap_days += dt;
            }
            // Advance state across the weekly step.
            let mut cp_pred = cp_state.clone();
            let mut wp_pred = wp_state.clone();
            let mut pm_pred = pm_state.clone();
            let n_sub = (dt as usize).clamp(1, 14);
            for _ in 0..n_sub {
                cp_pred = predict_step(&cp_pred, &cp_params, 0.0, gap_days);
                wp_pred = predict_step(&wp_pred, &wp_params, 0.0, gap_days);
                pm_pred = predict_step(&pm_pred, &pm_params, 0.0, gap_days);
            }

            let mut cp_filt = cp_pred.clone();
            let mut wp_filt = wp_pred.clone();
            let mut pm_filt = pm_pred.clone();

            if let Some((f, has_long, has_short)) = fit_opt {
                if recent_activity || i == 0 {
                    if *has_long {
                        cp_filt = update_exact_student_t(&cp_pred, &cp_params, f.cp, 9.0, 4.0).0;
                    } else {
                        cp_filt = update_lower_bound(&cp_pred, &cp_params, f.cp * 0.90, 14.0).0;
                    }
                    wp_filt =
                        update_exact_student_t(&wp_pred, &wp_params, f.w_prime, 2800.0, 4.0).0;
                    if let Some(pm) = f.pmax {
                        if *has_short {
                            pm_filt = update_exact_student_t(&pm_pred, &pm_params, pm, 65.0, 4.0).0;
                        } else {
                            pm_filt = update_lower_bound(&pm_pred, &pm_params, pm * 0.85, 95.0).0;
                        }
                    }
                }
            }

            cp_steps.push(FilterStep {
                predicted: cp_pred,
                filtered: cp_filt.clone(),
                load_w: 0.0,
                gap_days,
            });
            wp_steps.push(FilterStep {
                predicted: wp_pred,
                filtered: wp_filt.clone(),
                load_w: 0.0,
                gap_days,
            });
            pm_steps.push(FilterStep {
                predicted: pm_pred,
                filtered: pm_filt.clone(),
                load_w: 0.0,
                gap_days,
            });

            cp_state = cp_filt;
            wp_state = wp_filt;
            pm_state = pm_filt;
        }

        let cp_smooth = rts_smoother(&cp_steps, &cp_params, &[]);
        let wp_smooth = rts_smoother(&wp_steps, &wp_params, &[]);
        let pm_smooth = rts_smoother(&pm_steps, &pm_params, &[]);

        let mut out = Vec::new();
        for i in 0..raw_fits.len() {
            let day = raw_fits[i].0;
            if day < output_from || day > to {
                continue;
            }
            let (cp_m, cp_sd) = cp_smooth[i].predicted_capacity(&cp_params);
            let (wp_m, wp_sd) = wp_smooth[i].predicted_capacity(&wp_params);
            let (pm_m, pm_sd) = pm_smooth[i].predicted_capacity(&pm_params);
            out.push(KalmanCpPoint {
                date: day,
                cp: cp_m.max(1.0),
                cp_sd: cp_sd.max(0.5),
                w_prime: wp_m.max(500.0),
                w_prime_sd: wp_sd.max(100.0),
                pmax: pm_m.max(cp_m + 20.0),
                pmax_sd: pm_sd.max(5.0),
                raw_cp: raw_fits[i].1.as_ref().map(|(f, _, _)| f.cp),
            });
        }
        Ok(out)
    }

    /// Computes horizontal applicable CP fit spans for the Kalman CP chart:
    /// - Active spans (`active = true`): piecewise-constant dated CP thresholds
    ///   (carrying their linked fit model or `"manual"`), each extending from
    ///   `valid_from` until superseded by the next active threshold (or `to`).
    /// - Exploratory spans (`active = false`): saved CP fits without an active
    ///   threshold, grouped by model type (`eCP`, `3P`, `2P`) so a newer fit of
    ///   the same model caps the previous fit's applicability window.
    pub fn cp_fit_spans(
        &self,
        sport: Sport,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<CpFitSpan>> {
        let fits = self.cp_fits(Some(sport))?;
        let thresholds = self.thresholds()?;

        let fit_by_id: BTreeMap<i64, &SavedCpFit> = fits.iter().map(|f| (f.id, f)).collect();
        let matches_sport = |s: Option<Sport>| s == Some(sport) || s.is_none();

        // Active CP thresholds deduplicated per valid_from (exact sport > all-sport, then newest id).
        let mut cp_by_date: BTreeMap<NaiveDate, &Threshold> = BTreeMap::new();
        let mut cp_ths: Vec<&Threshold> = thresholds
            .iter()
            .filter(|t| t.kind == ThresholdKind::Cp && matches_sport(t.sport))
            .collect();
        cp_ths.sort_by_key(|t| (t.valid_from, t.sport == Some(sport), t.id));
        for t in cp_ths {
            cp_by_date.insert(t.valid_from, t);
        }
        let ordered_active: Vec<&Threshold> = cp_by_date.into_values().collect();

        let wp_ths: Vec<&Threshold> = thresholds
            .iter()
            .filter(|t| t.kind == ThresholdKind::WPrime && matches_sport(t.sport))
            .collect();

        let mut spans: Vec<CpFitSpan> = Vec::new();
        let mut active_fit_ids = std::collections::HashSet::new();

        for (i, t) in ordered_active.iter().enumerate() {
            let next_start = ordered_active.get(i + 1).map(|n| n.valid_from);
            let span_end = next_start.unwrap_or(to).min(to);
            if span_end < t.valid_from || span_end < from || t.valid_from > to {
                continue;
            }
            let linked_id = t
                .source
                .strip_prefix("cp_fit:")
                .and_then(|s| s.parse::<i64>().ok());
            let linked = linked_id.and_then(|id| fit_by_id.get(&id).copied());
            if let Some(f) = linked {
                active_fit_ids.insert(f.id);
            }
            let model = match linked.map(|f| f.request.model) {
                Some(CpModel::Extended) => "extended",
                Some(CpModel::ThreeParam) => "three_param",
                Some(CpModel::TwoParam) => "two_param",
                None if t.source.starts_with("goldencheetah") => "gc",
                None => "manual",
            }
            .to_string();
            let wp = linked.map(|f| f.fit.w_prime).or_else(|| {
                wp_ths
                    .iter()
                    .filter(|w| w.valid_from <= t.valid_from)
                    .max_by_key(|w| (w.sport == Some(sport), w.valid_from, w.id))
                    .map(|w| w.value)
            });
            spans.push(CpFitSpan {
                id: linked.map(|f| f.id),
                model,
                cp: t.value,
                w_prime: wp,
                pmax: linked.and_then(|f| f.fit.pmax),
                from: t.valid_from,
                to: span_end,
                active: true,
            });
        }

        // Exploratory saved fits: group by model type; within each model, a newer fit
        // replaces the earlier one at its start date (and same-start ties keep the latest created_at).
        let sentinel = NaiveDate::from_ymd_opt(2000, 1, 1).unwrap();
        let mut by_model: BTreeMap<&'static str, Vec<(NaiveDate, NaiveDate, &SavedCpFit)>> =
            BTreeMap::new();
        for f in &fits {
            if active_fit_ids.contains(&f.id) {
                continue;
            }
            let model_key = match f.request.model {
                CpModel::Extended => "extended",
                CpModel::ThreeParam => "three_param",
                CpModel::TwoParam => "two_param",
            };
            let eff_min = f
                .fit
                .efforts
                .iter()
                .filter(|e| !e.excluded)
                .filter_map(|e| e.date)
                .min();
            let eff_max = f
                .fit
                .efforts
                .iter()
                .filter(|e| !e.excluded)
                .filter_map(|e| e.date)
                .max();
            let f_from = f
                .request
                .from
                .filter(|&d| d > sentinel)
                .or(eff_min)
                .unwrap_or(from);
            let f_to = f.request.to.or(eff_max).unwrap_or(to).max(f_from);
            by_model
                .entry(model_key)
                .or_default()
                .push((f_from, f_to, f));
        }

        for (model_key, mut group) in by_model {
            // Sort by start ascending, then created_at ascending so same-start dedupe keeps newest.
            group.sort_by_key(|(f_from, _, f)| (*f_from, f.created_at, f.id));
            let mut deduped: Vec<(NaiveDate, NaiveDate, &SavedCpFit)> = Vec::new();
            for item in group {
                if let Some(last) = deduped.last_mut() {
                    if last.0 == item.0 {
                        *last = item;
                        continue;
                    }
                }
                deduped.push(item);
            }
            for (i, (f_from, f_to, f)) in deduped.iter().enumerate() {
                let next_start = deduped.get(i + 1).map(|(nf, _, _)| *nf);
                let end = match next_start {
                    Some(ns) => (*f_to).min(ns),
                    None => *f_to,
                };
                if end < *f_from || end < from || *f_from > to {
                    continue;
                }
                spans.push(CpFitSpan {
                    id: Some(f.id),
                    model: model_key.to_string(),
                    cp: f.fit.cp,
                    w_prime: Some(f.fit.w_prime),
                    pmax: f.fit.pmax,
                    from: *f_from,
                    to: end,
                    active: false,
                });
            }
        }

        Ok(spans)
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
        let fixtures = harrier_fixtures::path("activities");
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
        harrier_fixtures::require!("activities");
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
        harrier_fixtures::require!("activities");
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

    #[test]
    fn kalman_cp_history_tracks_power_curves() {
        harrier_fixtures::require!("activities");
        let (_dir, lib) = library_with_fixtures();
        lib.recompute_stale(&mut |_, _| {}).unwrap();
        let pts = lib
            .kalman_cp_history(
                Sport::Ski,
                NaiveDate::from_ymd_opt(2000, 1, 1).unwrap(),
                NaiveDate::from_ymd_opt(2025, 2, 1).unwrap(),
                60,
            )
            .unwrap();
        assert!(!pts.is_empty(), "expected Kalman CP points for ski fixture");
        for p in &pts {
            assert!(p.cp.is_finite() && p.cp > 0.0);
            assert!(p.w_prime.is_finite() && p.w_prime > 0.0);
            assert!(p.pmax.is_finite() && p.pmax > p.cp);
            assert!(p.cp_sd > 0.0);
        }

        // Verify cp_fit_spans returns model-coloured active & exploratory spans clipped cleanly.
        let req2024 = CpFitRequest {
            sport: Sport::Ski,
            sub_sport: None,
            season_id: None,
            from: NaiveDate::from_ymd_opt(2024, 1, 1),
            to: NaiveDate::from_ymd_opt(2025, 1, 10),
            source: CpSource::All,
            model: CpModel::Extended,
            window_min_s: 5.0,
            window_max_s: 3600.0,
            excluded: vec![],
        };
        let f1 = lib.fit_cp(&req2024).unwrap();
        lib.save_cp_thresholds(f1.id, NaiveDate::from_ymd_opt(2024, 6, 1))
            .unwrap();
        let f2 = lib
            .fit_cp(&CpFitRequest {
                model: CpModel::ThreeParam,
                ..req2024.clone()
            })
            .unwrap();
        lib.save_cp_fit(f2.id).unwrap();
        lib.upsert_threshold(&Threshold {
            id: None,
            sport: Some(Sport::Ski),
            sub_sport: None,
            kind: ThresholdKind::Cp,
            value: 155.0,
            valid_from: NaiveDate::from_ymd_opt(2025, 1, 1).unwrap(),
            source: "manual".into(),
        })
        .unwrap();
        let spans = lib
            .cp_fit_spans(
                Sport::Ski,
                NaiveDate::from_ymd_opt(2024, 1, 1).unwrap(),
                NaiveDate::from_ymd_opt(2025, 2, 1).unwrap(),
            )
            .unwrap();
        let active: Vec<_> = spans.iter().filter(|s| s.active).collect();
        let explor: Vec<_> = spans.iter().filter(|s| !s.active).collect();
        assert_eq!(active.len(), 2);
        // Active eCP from 2024-06-01 is capped at 2025-01-01 when manual CP supersedes it!
        assert_eq!(active[0].model, "extended");
        assert_eq!(active[0].to, NaiveDate::from_ymd_opt(2025, 1, 1).unwrap());
        assert_eq!(active[1].model, "manual");
        assert_eq!(explor.len(), 1);
        assert_eq!(explor[0].model, "three_param");
    }
}
