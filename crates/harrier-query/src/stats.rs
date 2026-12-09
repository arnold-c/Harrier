//! Summary numbers for a selected range of an activity.

use harrier_core::geo::ascent_with_hysteresis;
use harrier_core::{ActivityId, Channel};
use harrier_metrics::drift::{self, Drift, DriftInput};
use harrier_metrics::formulas::grade_adjusted_speed;
use harrier_metrics::series;
use harrier_service::{Library, ServiceError};
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct ChannelStats {
    pub channel: Option<Channel>,
    pub avg: Option<f64>,
    pub max: Option<f64>,
    pub min: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct RangeStats {
    pub start_s: f64,
    pub end_s: f64,
    pub duration_s: f64,
    pub moving_s: f64,
    pub distance_m: Option<f64>,
    pub ascent_m: Option<f64>,
    /// Vertical ascent rate, m/h.
    pub vam: Option<f64>,
    pub np: Option<f64>,
    pub work_kj: Option<f64>,
    pub avg_power_wkg: Option<f64>,
    pub np_wkg: Option<f64>,
    /// Mean grade-adjusted speed, m/s (moving samples).
    pub avg_gap_speed: Option<f64>,
    /// HR drift between the range's halves.
    pub drift: Option<Drift>,
    pub channels: Vec<ChannelStats>,
}

/// Stats over samples `start_s..end_s` (seconds from the start).
pub fn range_stats(
    lib: &Library,
    id: ActivityId,
    start_s: f64,
    end_s: f64,
) -> Result<RangeStats, ServiceError> {
    let s = lib.streams(id, &[])?;
    let a = (start_s.max(0.0).floor() as usize).min(s.len());
    let b = (end_s.ceil().max(0.0) as usize).min(s.len());
    if a >= b {
        return Ok(RangeStats {
            start_s,
            end_s,
            ..Default::default()
        });
    }
    let slice = |c| s.get(c).map(|v| &v[a..b]);
    let activity = lib.activity(id)?;
    let weight = lib
        .profile()?
        .activity_weight(activity.fields.weight_kg, activity.local_date())
        .map(|w| w.kg)
        .filter(|w| *w > 0.0);
    let power = slice(Channel::Power);
    let np = power.and_then(|p| series::normalised(p, &vec![true; p.len()]));
    let avg_power =
        power.map(|p| p.iter().map(|v| series::finite_or_zero(*v)).sum::<f64>() / p.len() as f64);
    let ascent = slice(Channel::Alt).map(|alt| ascent_with_hysteresis(alt, 3.0));
    let duration = (b - a) as f64;
    let distance = slice(Channel::Distance).and_then(|d| {
        let first = d.iter().find(|v| v.is_finite())?;
        let last = d.iter().rev().find(|v| v.is_finite())?;
        Some((last - first) as f64)
    });
    let gap = s
        .get(Channel::Speed)
        .map(|sp| grade_adjusted_speed(sp, s.get(Channel::Grade)));
    let moving: Vec<bool> = match s.get(Channel::Moving) {
        Some(m) => m.iter().map(|v| *v > 0.5).collect(),
        None => vec![true; s.len()],
    };
    let drift = s.get(Channel::Hr).and_then(|hr| {
        let input = DriftInput {
            hr,
            power: s.get(Channel::Power),
            speed: gap.as_deref(),
            moving: &moving,
        };
        drift::drift(&input, a, b)
    });
    let avg_gap_speed = gap
        .as_deref()
        .and_then(|g| series::masked_mean(&g[a..b], &moving[a..b]));
    let channels = [
        Channel::Hr,
        Channel::Power,
        Channel::Speed,
        Channel::Cadence,
        Channel::Alt,
        Channel::Temp,
    ]
    .into_iter()
    .filter_map(|c| {
        let v = slice(c)?;
        Some(ChannelStats {
            channel: Some(c),
            avg: series::mean(v),
            max: series::max(v),
            min: v
                .iter()
                .filter(|x| x.is_finite())
                .fold(None, |m: Option<f64>, x| {
                    Some(m.map_or(*x as f64, |m| m.min(*x as f64)))
                }),
        })
    })
    .collect();
    Ok(RangeStats {
        start_s,
        end_s,
        duration_s: duration,
        moving_s: slice(Channel::Moving)
            .map_or(duration, |m| m.iter().filter(|v| **v > 0.5).count() as f64),
        distance_m: distance,
        ascent_m: ascent,
        vam: ascent.map(|g| g / duration * 3600.0),
        np,
        work_kj: power.map(|p| p.iter().map(|v| series::finite_or_zero(*v)).sum::<f64>() / 1000.0),
        avg_power_wkg: avg_power.zip(weight).map(|(p, w)| p / w),
        np_wkg: np.zip(weight).map(|(p, w)| p / w),
        avg_gap_speed,
        drift,
        channels,
    })
}
