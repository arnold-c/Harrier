//! Resolves data requests against a library.

use std::collections::BTreeMap;

use chrono::{Datelike, Days, NaiveDate};
use harrier_core::{Channel, StreamKey};
use harrier_metrics::pmc::Lens;
use harrier_service::processing::StreamView;
use harrier_service::{Library, ServiceError};

use crate::lttb;
use crate::request::*;

/// Default point budget for streams without `max_points`.
pub const DEFAULT_MAX_POINTS: u32 = 4000;

type Result<T> = std::result::Result<T, ServiceError>;

/// Resolves every request; a failing request yields an `error` result, not
/// a failed batch.
pub fn resolve_all(lib: &Library, requests: &[RequestEnvelope]) -> Vec<ResultEnvelope> {
    requests
        .iter()
        .map(|r| ResultEnvelope {
            id: r.id.clone(),
            result: if r.schema > SCHEMA {
                DataResult::Error {
                    message: format!("request schema {} is newer than {SCHEMA}", r.schema),
                }
            } else {
                resolve(lib, &r.request).unwrap_or_else(|e| DataResult::Error {
                    message: e.to_string(),
                })
            },
        })
        .collect()
}

pub fn resolve(lib: &Library, req: &DataRequest) -> Result<DataResult> {
    Ok(match req {
        DataRequest::Streams {
            activity,
            channels,
            x_axis,
            window,
            max_points,
            units,
            processing,
            edits,
        } => streams(
            lib,
            *activity,
            channels,
            StreamShape {
                x_axis: *x_axis,
                window: *window,
                max_points: max_points.unwrap_or(DEFAULT_MAX_POINTS),
                units: *units,
            },
            &StreamView {
                processing: processing.clone(),
                edits: *edits,
            },
        )?,
        DataRequest::MetricSeries {
            metric,
            aggregation,
            stat,
            sports,
            from,
            to,
        } => DataResult::MetricSeries {
            metric: metric.clone(),
            points: metric_series(lib, metric, *aggregation, *stat, sports, *from, *to)?,
        },
        DataRequest::Activities { filter, metrics } => DataResult::Activities {
            rows: lib
                .list_activities(filter)?
                .into_iter()
                .map(|a| {
                    let all = lib.activity_metrics(a.id)?;
                    let metrics = if metrics.is_empty() {
                        all
                    } else {
                        all.into_iter()
                            .filter(|(k, _)| metrics.contains(k))
                            .collect()
                    };
                    Ok(ActivityRow {
                        activity: a,
                        metrics,
                    })
                })
                .collect::<Result<_>>()?,
        },
        DataRequest::Pmc {
            lens,
            from,
            to,
            constants,
            lift_scale,
            load_model,
            include_planned,
        } => {
            let lens = match lens {
                LensSpec::Named(name) => {
                    Lens::builtin_with(name, lift_scale.unwrap_or(1.0), *load_model)
                        .ok_or_else(|| ServiceError::Invalid(format!("unknown lens {name}")))?
                }
                LensSpec::Custom(l) => l.clone(),
            };
            let k = constants.unwrap_or_default();
            let points = if *include_planned {
                lib.pmc_with_plan(&lens, *from, *to, k, chrono::Local::now().date_naive())?
            } else {
                lib.pmc(&lens, *from, *to, k)?
            };
            DataResult::Pmc {
                points,
                lens: lens.name,
                load_model: *load_model,
            }
        }
        DataRequest::MeanMax {
            channel,
            scope,
            sports,
            units,
        } => {
            let per_kg = *units == PowerUnits::WattsPerKg;
            let curve = match scope {
                CurveScope::Activity { activity } => {
                    lib.mean_max(*channel, &[], None, None, Some(*activity), per_kg)?
                }
                CurveScope::Range { from, to } => {
                    lib.mean_max(*channel, sports, *from, *to, None, per_kg)?
                }
                CurveScope::Season { season } => {
                    let s = lib
                        .seasons()?
                        .into_iter()
                        .find(|s| s.id == Some(*season))
                        .ok_or_else(|| ServiceError::Invalid(format!("no season {season}")))?;
                    lib.mean_max(
                        *channel,
                        sports,
                        Some(s.start_date),
                        Some(s.end_date),
                        None,
                        per_kg,
                    )?
                }
            };
            DataResult::MeanMax { curve }
        }
        DataRequest::CpFit {
            fit,
            sport,
            from: _from,
            as_of,
        } => {
            let resolved: Option<(Option<i64>, harrier_metrics::cp::CpFit)> = match fit {
                Some(id) => {
                    let s = lib.cp_fit(*id)?;
                    Some((Some(s.id), s.fit))
                }
                None => resolve_active_cp_fit(lib, *sport, *as_of)?,
            };
            DataResult::CpFit {
                id: resolved.as_ref().and_then(|(id, _)| *id),
                fit: resolved.map(|(_, f)| f),
            }
        }
        DataRequest::Sets {
            exercise,
            from,
            to,
            activity,
        } => DataResult::Sets {
            rows: match activity {
                Some(id) => {
                    let date = lib.activity(*id)?.local_date();
                    lib.strength_sets(*id)?
                        .into_iter()
                        .filter(|s| exercise.as_ref().is_none_or(|e| &s.exercise_key == e))
                        .map(|set| SetRow { date, set })
                        .collect()
                }
                None => lib
                    .sets_in_range(exercise.as_deref(), *from, *to)?
                    .into_iter()
                    .map(|(date, set)| SetRow { date, set })
                    .collect(),
            },
        },
        DataRequest::StrengthProgress {
            exercise,
            measure,
            from,
            to,
        } => DataResult::StrengthProgress {
            exercise: exercise.clone(),
            points: lib.strength_progress(exercise, *measure, *from, *to)?,
        },
        DataRequest::BodyMetrics {
            kinds,
            from,
            to,
            smoothing_days,
        } => DataResult::BodyMetrics {
            points: body_metrics(lib, kinds, *from, *to, smoothing_days.unwrap_or(0))?,
        },
        DataRequest::Zones {
            sport,
            zone_kind: kind,
            from,
            to,
        } => {
            let all = lib.zone_sets()?;
            let mut sets: Vec<_> = all
                .into_iter()
                .filter(|z| z.kind == *kind && z.sport.is_none_or(|s| s == *sport))
                .filter(|z| to.is_none_or(|t| z.valid_from <= t))
                .collect();
            // Keep the set already in effect at `from` plus later ones.
            if let Some(f) = from {
                let in_effect = sets
                    .iter()
                    .filter(|z| z.valid_from <= *f)
                    .map(|z| z.valid_from)
                    .max();
                sets.retain(|z| z.valid_from >= in_effect.unwrap_or(*f));
            }
            let profile = lib.profile()?;
            let bound_values = sets
                .iter()
                .map(|z| {
                    let on = from.map_or(z.valid_from, |f| f.max(z.valid_from));
                    profile.zone_bounds(z, *sport, z.sub_sport.as_deref(), on)
                })
                .collect();
            DataResult::Zones { sets, bound_values }
        }
        DataRequest::Annotations {
            from,
            to,
            tags,
            event_kinds,
        } => DataResult::Annotations {
            events: lib
                .events(*from, *to)?
                .into_iter()
                .filter(|e| event_kinds.is_empty() || event_kinds.contains(&e.kind))
                .collect(),
            notes: lib
                .day_notes(*from, *to)?
                .into_iter()
                .filter(|n| {
                    !n.tags.is_empty()
                        && (tags.is_empty() || n.tags.iter().any(|t| tags.contains(t)))
                })
                .collect(),
            seasons: lib
                .seasons()?
                .into_iter()
                .filter(|s| {
                    from.is_none_or(|f| s.end_date >= f) && to.is_none_or(|t| s.start_date <= t)
                })
                .collect(),
        },
        DataRequest::Laps { activity } => DataResult::Laps {
            laps: lib.laps(*activity)?,
            parts: lib.activity_parts(*activity)?,
        },
        DataRequest::Route {
            activity,
            tolerance_m,
        } => DataResult::Route {
            route: lib.route(*activity, tolerance_m.unwrap_or(5.0))?,
        },
        DataRequest::SegmentEfforts { segment } => DataResult::SegmentEfforts {
            efforts: lib.segment_efforts(*segment)?,
        },
        DataRequest::ActivityEfforts { activity } => DataResult::ActivityEfforts {
            efforts: lib.activity_segment_efforts(*activity)?,
        },
        DataRequest::Segment { segment } => DataResult::Segment {
            segment: lib.segment(*segment)?,
        },
        DataRequest::ActivityZones { activity } => {
            let a = lib.activity(*activity)?;
            let channels = lib.available_channels(*activity)?;
            let profile = lib.profile()?;
            let f = &a.fields;
            let zones = profile
                .preferred_zones(f.sport, f.sub_sport.as_deref(), a.local_date(), |k| {
                    channels.contains(&k.channel())
                })
                .map(|(kind, set, bound_values)| PreferredZones {
                    kind,
                    set: set.clone(),
                    bound_values,
                });
            DataResult::ActivityZones { zones }
        }
        DataRequest::StreamInfo { activity } => DataResult::StreamInfo {
            channels: {
                let mut c = lib.available_channels(*activity)?;
                c.sort();
                c
            },
            fields: lib.available_fields(*activity)?,
        },
        DataRequest::CapacityForecast {
            capacity,
            from,
            to,
            include_planned,
        } => DataResult::CapacityForecast {
            series: lib.capacities_get(capacity, *from, *to, *include_planned)?,
        },
        DataRequest::Plan { from, to } => DataResult::Plan {
            days: lib.plan_vs_actual(*from, *to)?,
        },
        DataRequest::KalmanCp {
            sport,
            from,
            to,
            window_days,
        } => {
            let win = window_days.unwrap_or(60).clamp(14, 365);
            DataResult::KalmanCp {
                sport: *sport,
                window_days: win,
                points: lib.kalman_cp_history(*sport, *from, *to, win)?,
                fits: lib.cp_fit_spans(*sport, *from, *to)?,
            }
        }
        DataRequest::ZoneHistory {
            sport,
            zone_kind,
            from,
            to,
        } => DataResult::ZoneHistory {
            sport: *sport,
            zone_kind: *zone_kind,
            segments: resolve_zone_history(lib, *sport, *zone_kind, *from, *to)?,
        },
    })
}

/// How a streams request lays its series out.
struct StreamShape {
    x_axis: XAxis,
    window: Option<[f64; 2]>,
    max_points: u32,
    units: PowerUnits,
}

fn streams(
    lib: &Library,
    activity: i64,
    channels: &[StreamKey],
    shape: StreamShape,
    view: &StreamView,
) -> Result<DataResult> {
    let StreamShape {
        x_axis,
        window,
        max_points,
        units,
    } = shape;
    let mut wanted = channels.to_vec();
    if x_axis == XAxis::Distance {
        wanted.push(Channel::Distance.into());
    }
    let s = lib.streams_by_key_as(activity, &wanted, view)?;
    let x: Vec<f64> = match (x_axis, s.get(Channel::Distance)) {
        (XAxis::Distance, Some(d)) => d.iter().map(|v| *v as f64).collect(),
        _ => (0..s.len()).map(|i| i as f64).collect(),
    };
    let x_axis = if x_axis == XAxis::Distance && s.has(Channel::Distance) {
        XAxis::Distance
    } else {
        XAxis::Time
    };
    let in_window = |i: usize| window.is_none_or(|[a, b]| x[i] >= a && x[i] <= b);
    let first = (0..x.len()).find(|i| in_window(*i)).unwrap_or(x.len());
    let last = (0..x.len())
        .rev()
        .find(|i| in_window(*i))
        .map_or(first, |i| i + 1);
    let weight = if units == PowerUnits::WattsPerKg {
        let a = lib.activity(activity)?;
        lib.profile()?
            .activity_weight(a.fields.weight_kg, a.local_date())
            .map(|w| w.kg)
    } else {
        None
    };

    let mut series = Vec::new();
    for c in channels {
        let Some(v) = s.get_key(c) else { continue };
        let scale = match (c, weight) {
            (StreamKey::Channel(Channel::Power | Channel::NpPower | Channel::Xpower), Some(kg))
                if kg > 0.0 =>
            {
                1.0 / kg as f32
            }
            _ => 1.0,
        };
        let unit = match c {
            StreamKey::Field(k) => s.field(k).map(|f| f.unit.clone()),
            StreamKey::Channel(_) => None,
        };
        let (xs, ys) = (&x[first..last], &v[first..last]);
        let picked = lttb::downsample(xs, ys, max_points as usize);
        let mut out = Series {
            channel: c.clone(),
            unit,
            x: Vec::with_capacity(picked.len()),
            y: Vec::with_capacity(picked.len()),
        };
        for (k, p) in picked.iter().enumerate() {
            match p {
                Some(i) => {
                    out.x.push(xs[*i] as f32);
                    out.y.push(ys[*i] * scale);
                }
                None => {
                    // Gap marker halfway between its neighbours.
                    let prev = picked[..k]
                        .iter()
                        .rev()
                        .flatten()
                        .next()
                        .map_or(0.0, |i| xs[*i]);
                    let next = picked[k + 1..]
                        .iter()
                        .flatten()
                        .next()
                        .map_or(prev, |i| xs[*i]);
                    out.x.push(((prev + next) / 2.0) as f32);
                    out.y.push(f32::NAN);
                }
            }
        }
        series.push(out);
    }
    Ok(DataResult::Streams {
        x_axis,
        series,
        length: s.len() as u32,
    })
}

fn period_start(d: NaiveDate, agg: Aggregation) -> NaiveDate {
    match agg {
        Aggregation::None | Aggregation::Day => d,
        Aggregation::Week => d - Days::new(d.weekday().num_days_from_monday().into()),
        Aggregation::Month => d.with_day(1).unwrap_or(d),
    }
}

fn metric_series(
    lib: &Library,
    metric: &str,
    agg: Aggregation,
    stat: Stat,
    sports: &[harrier_core::Sport],
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
) -> Result<Vec<MetricPoint>> {
    let conn = lib.conn();
    let rows = harrier_store::metrics::rows(&conn, lib.athlete(), metric, from, to, sports)?;
    drop(conn);
    if agg == Aggregation::None {
        return Ok(rows
            .into_iter()
            .map(|r| MetricPoint {
                date: r.date,
                value: r.value,
                count: 1,
                activity_id: Some(r.activity_id),
                sport: Some(r.sport),
            })
            .collect());
    }
    let mut groups: BTreeMap<NaiveDate, Vec<f64>> = BTreeMap::new();
    for r in rows {
        groups
            .entry(period_start(r.date, agg))
            .or_default()
            .push(r.value);
    }
    Ok(groups
        .into_iter()
        .map(|(date, v)| {
            let value = match stat {
                Stat::Sum => v.iter().sum(),
                Stat::Mean => v.iter().sum::<f64>() / v.len() as f64,
                Stat::Max => v.iter().cloned().fold(f64::MIN, f64::max),
                Stat::Min => v.iter().cloned().fold(f64::MAX, f64::min),
            };
            MetricPoint {
                date,
                value,
                count: v.len() as u32,
                activity_id: None,
                sport: None,
            }
        })
        .collect())
}

fn body_metrics(
    lib: &Library,
    kinds: &[String],
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
    smoothing_days: u32,
) -> Result<Vec<BodyPoint>> {
    // Read back far enough that the first smoothed value is complete.
    let read_from = from.map(|f| f - Days::new(smoothing_days.into()));
    let all = lib.body_metrics(kinds, read_from, to)?;
    let mut out = Vec::new();
    for m in all.iter().filter(|m| from.is_none_or(|f| m.date >= f)) {
        let smoothed = (smoothing_days > 0).then(|| {
            let start = m.date - Days::new((smoothing_days - 1).into());
            let window: Vec<f64> = all
                .iter()
                .filter(|o| o.kind == m.kind && o.date >= start && o.date <= m.date)
                .map(|o| o.value)
                .collect();
            window.iter().sum::<f64>() / window.len() as f64
        });
        out.push(BodyPoint {
            date: m.date,
            kind: m.kind.clone(),
            value: m.value,
            smoothed,
        });
    }
    Ok(out)
}

/// Resolves the CP fit that was actually active (via dated CP thresholds) at `as_of`.
///
/// If multiple thresholds were active during a season, the most recently active one
/// (`valid_from <= as_of`, latest `valid_from` then highest `id`) wins. When `as_of`
/// is set and no CP threshold was active by that date, returns `None` so exploratory
/// fits are never drawn as active on the Mean-Max chart.
fn resolve_active_cp_fit(
    lib: &Library,
    sport: Option<harrier_core::Sport>,
    as_of: Option<NaiveDate>,
) -> Result<Option<(Option<i64>, harrier_metrics::cp::CpFit)>> {
    use harrier_core::{Sport, ThresholdKind};
    use harrier_metrics::cp::{CpFit, CpModel};

    let thresholds = lib.thresholds()?;
    let matches_sport = |t_sport: Option<Sport>| match sport {
        Some(s) => t_sport == Some(s) || t_sport.is_none(),
        None => true,
    };
    let mut cp_candidates: Vec<_> = thresholds
        .iter()
        .filter(|t| {
            t.kind == ThresholdKind::Cp
                && matches_sport(t.sport)
                && as_of.is_none_or(|d| t.valid_from <= d)
        })
        .collect();
    // Prefer exact sport match over all-sport fallback, then latest valid_from, then newest id.
    cp_candidates.sort_by(|a, b| {
        let a_exact = sport.is_some() && a.sport == sport;
        let b_exact = sport.is_some() && b.sport == sport;
        b_exact
            .cmp(&a_exact)
            .then_with(|| b.valid_from.cmp(&a.valid_from))
            .then_with(|| b.id.cmp(&a.id))
    });

    if let Some(active) = cp_candidates.first() {
        if let Some(fit_id) = active
            .source
            .strip_prefix("cp_fit:")
            .and_then(|s| s.parse::<i64>().ok())
        {
            if let Ok(saved) = lib.cp_fit(fit_id) {
                return Ok(Some((Some(saved.id), saved.fit)));
            }
        }
        // Manual CP threshold (or deleted fit): look up companion W′ threshold at the same date.
        let wp = thresholds
            .iter()
            .filter(|t| {
                t.kind == ThresholdKind::WPrime
                    && matches_sport(t.sport)
                    && as_of.is_none_or(|d| t.valid_from <= d)
            })
            .max_by_key(|t| (sport.is_some() && t.sport == sport, t.valid_from, t.id))
            .map(|t| t.value)
            .unwrap_or(0.0);
        let curve = (0..=80)
            .map(|i| 10f64.powf(i as f64 * 3.5563 / 80.0))
            .map(|t| (t, active.value + if wp > 0.0 { wp / t } else { 0.0 }))
            .collect();
        return Ok(Some((
            None,
            CpFit {
                model: CpModel::TwoParam,
                cp: active.value,
                w_prime: wp,
                pmax: None,
                aerobic_decay: None,
                r2: 1.0,
                see: 0.0,
                cp_se: None,
                w_prime_se: None,
                efforts: Vec::new(),
                warnings: Vec::new(),
                curve,
            },
        )));
    }

    if as_of.is_some() {
        return Ok(None);
    }
    Ok(lib
        .cp_fits(sport)?
        .into_iter()
        .next()
        .map(|s| (Some(s.id), s.fit)))
}

fn resolve_zone_history(
    lib: &Library,
    sport: harrier_core::Sport,
    zone_kind: harrier_core::ZoneKind,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<ZoneHistorySegment>> {
    use harrier_core::{ThresholdKind, ZoneKind};
    use std::collections::BTreeSet;

    let profile = lib.profile()?;
    let matches_sport = |s: Option<harrier_core::Sport>| s == Some(sport) || s.is_none();

    let mut change_dates: BTreeSet<NaiveDate> = BTreeSet::new();
    for zs in &profile.zone_sets {
        if zs.kind == zone_kind && matches_sport(zs.sport) {
            change_dates.insert(zs.valid_from);
        }
    }
    for t in &profile.thresholds {
        if matches_sport(t.sport) {
            change_dates.insert(t.valid_from);
        }
    }

    let sentinel = NaiveDate::from_ymd_opt(2000, 1, 1).unwrap();
    let effective_from = if from <= sentinel {
        match change_dates.iter().next().copied() {
            Some(first) if first <= to => first,
            _ => return Ok(Vec::new()),
        }
    } else {
        from
    };
    if effective_from > to {
        return Ok(Vec::new());
    }

    let mut breaks: Vec<NaiveDate> = Vec::new();
    breaks.push(effective_from);
    for d in change_dates {
        if d > effective_from && d < to {
            breaks.push(d);
        }
    }
    breaks.push(to);

    let threshold_on = |d: NaiveDate| -> (Option<f64>, Option<String>) {
        match zone_kind {
            ZoneKind::Power => {
                if let Some(cp) = profile.threshold_value(ThresholdKind::Cp, sport, None, d) {
                    (Some(cp), Some("CP".into()))
                } else if let Some(ftp) =
                    profile.threshold_value(ThresholdKind::Ftp, sport, None, d)
                {
                    (Some(ftp), Some("FTP".into()))
                } else {
                    (None, None)
                }
            }
            ZoneKind::Hr => {
                if let Some(lthr) = profile.threshold_value(ThresholdKind::Lthr, sport, None, d) {
                    (Some(lthr), Some("LTHR".into()))
                } else if let Some(aet) =
                    profile.threshold_value(ThresholdKind::AetHr, sport, None, d)
                {
                    (Some(aet), Some("AeT HR".into()))
                } else {
                    (None, None)
                }
            }
            ZoneKind::Pace => {
                if let Some(tp) =
                    profile.threshold_value(ThresholdKind::ThresholdPace, sport, None, d)
                {
                    (Some(tp), Some("Threshold pace".into()))
                } else {
                    (None, None)
                }
            }
        }
    };

    let mut segments: Vec<ZoneHistorySegment> = Vec::new();
    for win in breaks.windows(2) {
        let seg_from = win[0];
        let seg_to = win[1];
        let (names, bounds) = profile
            .zones(zone_kind, sport, None, seg_from)
            .and_then(|set| {
                profile
                    .zone_bounds(set, sport, None, seg_from)
                    .map(|b| (set.names.clone(), b))
            })
            .unwrap_or_default();
        let (threshold_value, threshold_label) = threshold_on(seg_from);
        if bounds.is_empty() && threshold_value.is_none() {
            continue;
        }
        if let Some(prev) = segments.last_mut() {
            if prev.to == seg_from
                && prev.zone_names == names
                && prev.bounds == bounds
                && prev.threshold_value == threshold_value
                && prev.threshold_label == threshold_label
            {
                prev.to = seg_to;
                continue;
            }
        }
        segments.push(ZoneHistorySegment {
            from: seg_from,
            to: seg_to,
            zone_names: names,
            bounds,
            threshold_value,
            threshold_label,
        });
    }

    Ok(segments)
}
