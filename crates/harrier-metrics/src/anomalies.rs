//! Samples that look wrong, found for review. Detectors only flag: nothing
//! here changes a stream except [`fill`], which the user's processing
//! rules may ask for. Each detector reads 1 Hz streams; gaps (`NaN`) are
//! never flagged.

use harrier_core::geo::haversine_m;
use harrier_core::{Channel, Sport, Streams};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::smoothing::median;

/// Why a stretch of samples looks wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum AnomalyKind {
    /// Outside what the sport makes possible.
    OutOfRange,
    /// Far from the median of the samples around it.
    Spike,
    /// Changed faster than a body or a device can, or a position far from
    /// the fixes either side of it.
    Jump,
    /// The same value for longer than the stream holds one.
    Stuck,
    /// A drop to zero between values, as when a sensor drops out.
    Dropout,
    /// Distance going backwards.
    Backwards,
    /// Speed that disagrees with the change in distance.
    SpeedDistance,
    /// Heart rate following cadence, as optical sensors can lock onto it.
    CadenceLock,
}

/// A stretch of one stream that looks wrong: seconds `start..end`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Anomaly {
    pub channel: Channel,
    pub start: u32,
    /// The second after the last flagged one.
    pub end: u32,
    pub kind: AnomalyKind,
}

/// The default sensitivity: how many robust standard deviations (MAD ×
/// 1.4826) from the local median a sample may be before it is a spike.
/// Lower finds more.
pub const DEFAULT_SENSITIVITY: f64 = 4.0;

/// The channels detectors read.
pub const DETECTED: &[Channel] = &[
    Channel::Hr,
    Channel::Speed,
    Channel::Power,
    Channel::Cadence,
    Channel::Alt,
    Channel::Lat,
    Channel::Distance,
    Channel::Temp,
];

/// What a channel may read in a sport, and how a spike is measured.
struct Limits {
    range: (f32, f32),
    /// Largest change from one second to the next.
    step: f32,
    /// Half-width of the spike filter's window, s.
    half: usize,
    /// Smallest departure from the local median that can be a spike.
    floor: f32,
    /// Longest a value may stay the same while moving, s.
    stuck_s: Option<usize>,
    /// Whether a drop is never a spike: power and cadence fall to zero
    /// whenever the athlete coasts.
    rises_only: bool,
}

fn limits(channel: Channel, sport: Sport) -> Option<Limits> {
    let max_speed = sport.max_speed_mps() as f32;
    Some(match channel {
        Channel::Hr => Limits {
            range: (30.0, 230.0),
            step: 20.0,
            half: 7,
            floor: 12.0,
            stuck_s: Some(180),
            rises_only: false,
        },
        Channel::Speed => Limits {
            range: (0.0, max_speed),
            step: (max_speed / 4.0).max(2.0),
            half: 5,
            floor: (max_speed / 20.0).max(0.4),
            stuck_s: None,
            rises_only: false,
        },
        Channel::Power => Limits {
            range: (0.0, 2500.0),
            step: 1500.0,
            half: 10,
            floor: 150.0,
            stuck_s: Some(300),
            rises_only: true,
        },
        Channel::Cadence => Limits {
            range: (0.0, 250.0),
            step: 120.0,
            half: 5,
            floor: 25.0,
            stuck_s: None,
            rises_only: true,
        },
        Channel::Alt => Limits {
            range: (-500.0, 9000.0),
            step: 8.0,
            half: 7,
            floor: 10.0,
            stuck_s: None,
            rises_only: false,
        },
        Channel::Temp => Limits {
            range: (-40.0, 60.0),
            step: 4.0,
            half: 15,
            floor: 5.0,
            stuck_s: None,
            rises_only: false,
        },
        _ => return None,
    })
}

/// Every anomaly of `channel` in `s`, a `sport` activity. `sensitivity`
/// scales the spike filter (see [`DEFAULT_SENSITIVITY`]).
pub fn detect(s: &Streams, sport: Sport, channel: Channel, sensitivity: f64) -> Vec<Anomaly> {
    let mut flags: Vec<(usize, AnomalyKind)> = Vec::new();
    match channel {
        Channel::Lat => flags.extend(position_jumps(s, sport)),
        Channel::Distance => flags.extend(backwards(s)),
        c => {
            let (Some(v), Some(l)) = (s.get(c), limits(c, sport)) else {
                return Vec::new();
            };
            flags.extend(out_of_range(v, &l));
            flags.extend(spikes(v, &l, sensitivity));
            flags.extend(jumps(v, &l));
            if let Some(stuck_s) = l.stuck_s {
                flags.extend(stuck(v, s.get(Channel::Moving), stuck_s));
            }
            match c {
                Channel::Speed => flags.extend(dropouts(v, &l)),
                // Power falls to zero whenever the rider coasts: a dropout
                // only while the pedals turn.
                Channel::Power => {
                    let pedalling = |i: usize| {
                        s.get(Channel::Cadence)
                            .and_then(|cad| cad.get(i))
                            .is_some_and(|c| *c > 0.0)
                    };
                    flags.extend(dropouts(v, &l).into_iter().filter(|(i, _)| pedalling(*i)));
                }
                _ => {}
            }
            if c == Channel::Speed {
                flags.extend(speed_against_distance(s));
            }
            if c == Channel::Hr {
                flags.extend(cadence_lock(s));
            }
        }
    }
    ranges(channel, flags)
}

/// Every anomaly of every detected channel `s` holds.
pub fn detect_all(s: &Streams, sport: Sport, sensitivity: f64) -> Vec<Anomaly> {
    DETECTED
        .iter()
        .flat_map(|c| detect(s, sport, *c, sensitivity))
        .collect()
}

/// Flagged seconds as ranges, one per run of a kind.
fn ranges(channel: Channel, mut flags: Vec<(usize, AnomalyKind)>) -> Vec<Anomaly> {
    flags.sort_by_key(|(i, k)| (*k as u8, *i));
    flags.dedup();
    let mut out: Vec<Anomaly> = Vec::new();
    for (i, kind) in flags {
        match out.last_mut() {
            Some(a) if a.kind == kind && a.end as usize == i => a.end += 1,
            _ => out.push(Anomaly {
                channel,
                start: i as u32,
                end: i as u32 + 1,
                kind,
            }),
        }
    }
    out.sort_by_key(|a| (a.start, a.kind as u8));
    out
}

fn out_of_range(v: &[f32], l: &Limits) -> Vec<(usize, AnomalyKind)> {
    v.iter()
        .enumerate()
        .filter(|(_, x)| x.is_finite() && (**x < l.range.0 || **x > l.range.1))
        .map(|(i, _)| (i, AnomalyKind::OutOfRange))
        .collect()
}

/// Longest run of outlying samples that is a spike rather than an effort
/// (a sprint, a climb), s.
const SPIKE_MAX_S: usize = 3;

/// Samples further than `sensitivity` robust standard deviations (and
/// the channel's floor) from the median of the window around them, in
/// runs of at most [`SPIKE_MAX_S`]: a Hampel filter.
fn spikes(v: &[f32], l: &Limits, sensitivity: f64) -> Vec<(usize, AnomalyKind)> {
    let outlying = |i: usize| {
        if !v[i].is_finite() {
            return false;
        }
        let window = &v[i.saturating_sub(l.half)..(i + l.half + 1).min(v.len())];
        let m = median(window);
        let deviations: Vec<f32> = window.iter().map(|x| (x - m).abs()).collect();
        let sigma = 1.4826 * median(&deviations);
        let off = if l.rises_only {
            v[i] - m
        } else {
            (v[i] - m).abs()
        };
        off > l.floor && off as f64 > sensitivity * sigma as f64
    };
    let flagged = runs_of(v.len(), 1, outlying, AnomalyKind::Spike);
    let mut out = Vec::new();
    for run in flagged.chunk_by(|a, b| b.0 == a.0 + 1) {
        if run.len() <= SPIKE_MAX_S {
            out.extend_from_slice(run);
        }
    }
    out
}

/// Changes from one second to the next larger than the channel allows.
fn jumps(v: &[f32], l: &Limits) -> Vec<(usize, AnomalyKind)> {
    (1..v.len())
        .filter(|&i| (v[i] - v[i - 1]).abs() > l.step)
        .map(|i| (i, AnomalyKind::Jump))
        .collect()
}

/// Runs of one value longer than `stuck_s` while moving.
fn stuck(v: &[f32], moving: Option<&[f32]>, stuck_s: usize) -> Vec<(usize, AnomalyKind)> {
    let is_moving = |i: usize| moving.is_none_or(|m| m.get(i).is_some_and(|x| *x > 0.5));
    let mut out = Vec::new();
    let mut start = 0;
    for i in 1..=v.len() {
        let same = i < v.len() && v[i].is_finite() && v[i] == v[start] && v[i] != 0.0;
        if !same {
            let run = start..i;
            let moved = run.clone().filter(|&j| is_moving(j)).count();
            if v[start].is_finite() && moved > stuck_s {
                out.extend(run.map(|j| (j, AnomalyKind::Stuck)));
            }
            start = i;
        }
    }
    out
}

/// Zeros lasting at most 3 s between values well above zero.
fn dropouts(v: &[f32], l: &Limits) -> Vec<(usize, AnomalyKind)> {
    let high = |x: f32| x.is_finite() && x > l.floor;
    let mut out = Vec::new();
    let mut i = 1;
    while i < v.len() {
        if v[i] == 0.0 && high(v[i - 1]) {
            let end = (i..v.len()).find(|&j| v[j] != 0.0).unwrap_or(v.len());
            if end - i <= 3 && end < v.len() && high(v[end]) {
                out.extend((i..end).map(|j| (j, AnomalyKind::Dropout)));
            }
            i = end;
        } else {
            i += 1;
        }
    }
    out
}

/// Distance lower than the most reached before it.
fn backwards(s: &Streams) -> Vec<(usize, AnomalyKind)> {
    let Some(d) = s.get(Channel::Distance) else {
        return Vec::new();
    };
    let mut best = f32::NEG_INFINITY;
    let mut out = Vec::new();
    for (i, x) in d.iter().enumerate().filter(|(_, x)| x.is_finite()) {
        if *x < best - 0.5 {
            out.push((i, AnomalyKind::Backwards));
        }
        best = best.max(*x);
    }
    out
}

/// Fixes faster than the sport allows from both the fix before and the
/// one after, while those two are close: a point thrown off the track.
fn position_jumps(s: &Streams, sport: Sport) -> Vec<(usize, AnomalyKind)> {
    let (Some(lat), Some(lon)) = (s.get(Channel::Lat), s.get(Channel::Lon)) else {
        return Vec::new();
    };
    let max_speed = sport.max_speed_mps() * 1.5;
    let fixes: Vec<(usize, f64, f64)> = (0..lat.len())
        .filter(|&i| lat[i].is_finite() && lon[i].is_finite())
        .map(|i| (i, lat[i] as f64, lon[i] as f64))
        .collect();
    fixes
        .windows(3)
        .filter(|w| {
            let [(ia, la, oa), (ib, lb, ob), (ic, lc, oc)] = [w[0], w[1], w[2]];
            let fast = |d: f64, dt: usize| d / dt.max(1) as f64 > max_speed;
            let ab = haversine_m(la, oa, lb, ob);
            let bc = haversine_m(lb, ob, lc, oc);
            let ac = haversine_m(la, oa, lc, oc);
            fast(ab, ib - ia) && fast(bc, ic - ib) && !fast(ac, ic - ia) && ab > 20.0
        })
        .map(|w| (w[1].0, AnomalyKind::Jump))
        .collect()
}

/// Seconds in a run of at least 10 where speed differs from the change in
/// distance (over ±5 s) by more than 0.5 m/s and 25 %.
fn speed_against_distance(s: &Streams) -> Vec<(usize, AnomalyKind)> {
    let (Some(v), Some(d)) = (s.get(Channel::Speed), s.get(Channel::Distance)) else {
        return Vec::new();
    };
    let n = v.len().min(d.len());
    let differs = |i: usize| {
        let (a, b) = (i.saturating_sub(5), (i + 5).min(n.saturating_sub(1)));
        if b <= a || !(v[i].is_finite() && d[a].is_finite() && d[b].is_finite()) {
            return false;
        }
        let from_distance = (d[b] - d[a]) / (b - a) as f32;
        let gap = (v[i] - from_distance).abs();
        gap > 0.5 && gap > 0.25 * v[i].abs().max(from_distance.abs())
    };
    runs_of(n, 10, differs, AnomalyKind::SpeedDistance)
}

/// Seconds in a run of at least 60 where heart rate is within 3 bpm of
/// cadence or twice cadence (running cadence is stored per leg).
fn cadence_lock(s: &Streams) -> Vec<(usize, AnomalyKind)> {
    let (Some(hr), Some(cad)) = (s.get(Channel::Hr), s.get(Channel::Cadence)) else {
        return Vec::new();
    };
    let n = hr.len().min(cad.len());
    let locked = |i: usize| {
        let (h, c) = (hr[i], cad[i]);
        h.is_finite()
            && c.is_finite()
            && c > 40.0
            && ((h - c).abs() <= 3.0 || (h - 2.0 * c).abs() <= 3.0)
    };
    runs_of(n, 60, locked, AnomalyKind::CadenceLock)
}

/// Seconds `0..n` in runs of at least `min_len` where `hit` holds.
fn runs_of(
    n: usize,
    min_len: usize,
    hit: impl Fn(usize) -> bool,
    kind: AnomalyKind,
) -> Vec<(usize, AnomalyKind)> {
    let mut out = Vec::new();
    let mut start = None;
    for i in 0..=n {
        match (i < n && hit(i), start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                if i - s >= min_len {
                    out.extend((s..i).map(|j| (j, kind)));
                }
                start = None;
            }
            _ => {}
        }
    }
    out
}

/// `values` with the seconds of `anomalies` filled by a straight line
/// between the samples either side, or left as gaps where a side is
/// missing. Pinned samples (where true) are never changed.
pub fn fill(values: &[f32], anomalies: &[Anomaly], pinned: &[bool]) -> Vec<f32> {
    let mut bad = vec![false; values.len()];
    for a in anomalies {
        for slot in bad.iter_mut().take(a.end as usize).skip(a.start as usize) {
            *slot = true;
        }
    }
    for (i, keep) in pinned.iter().enumerate().take(values.len()) {
        if *keep {
            bad[i] = false;
        }
    }
    let good = |i: usize| !bad[i] && values[i].is_finite();
    let mut out = values.to_vec();
    let mut i = 0;
    while i < values.len() {
        if !bad[i] {
            i += 1;
            continue;
        }
        let end = (i..values.len()).find(|&j| !bad[j]).unwrap_or(values.len());
        let before = i.checked_sub(1).filter(|&j| good(j));
        let after = Some(end).filter(|&j| j < values.len() && good(j));
        for (j, slot) in out.iter_mut().enumerate().take(end).skip(i) {
            *slot = match (before, after) {
                (Some(a), Some(b)) => {
                    let t = (j - a) as f32 / (b - a) as f32;
                    values[a] + t * (values[b] - values[a])
                }
                _ => f32::NAN,
            };
        }
        i = end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn streams(channel: Channel, v: Vec<f32>) -> Streams {
        let mut s = Streams::new(v.len());
        s.insert(channel, v);
        s
    }

    fn kinds(a: &[Anomaly]) -> Vec<(u32, u32, AnomalyKind)> {
        a.iter().map(|a| (a.start, a.end, a.kind)).collect()
    }

    /// A steady heart rate with a little noise.
    fn steady_hr(n: usize) -> Vec<f32> {
        (0..n).map(|i| 140.0 + (i % 3) as f32).collect()
    }

    #[test]
    fn a_heart_rate_spike_is_flagged_once() {
        let mut hr = steady_hr(60);
        hr[30] = 190.0;
        let a = detect(
            &streams(Channel::Hr, hr),
            Sport::Run,
            Channel::Hr,
            DEFAULT_SENSITIVITY,
        );
        assert_eq!(
            kinds(&a),
            vec![(30, 31, AnomalyKind::Spike), (30, 32, AnomalyKind::Jump)]
        );
    }

    #[test]
    fn steady_data_and_gaps_are_not_flagged() {
        let mut hr = steady_hr(300);
        hr[100..120].fill(f32::NAN);
        let a = detect(
            &streams(Channel::Hr, hr),
            Sport::Run,
            Channel::Hr,
            DEFAULT_SENSITIVITY,
        );
        assert!(a.is_empty(), "{a:?}");
    }

    #[test]
    fn power_spikes_but_not_sprints_or_coasting() {
        let mut p: Vec<f32> = (0..120).map(|i| 200.0 + (i % 5) as f32 * 5.0).collect();
        p[20] = 1400.0;
        p[40..43].fill(0.0);
        p[60..72].fill(800.0);
        let mut s = streams(Channel::Power, p);
        let a = detect(&s, Sport::Bike, Channel::Power, DEFAULT_SENSITIVITY);
        assert_eq!(kinds(&a), vec![(20, 21, AnomalyKind::Spike)]);
        // Zero power while pedalling is a dropout.
        s.insert(Channel::Cadence, vec![90.0; 120]);
        let a = detect(&s, Sport::Bike, Channel::Power, DEFAULT_SENSITIVITY);
        assert!(kinds(&a).contains(&(40, 43, AnomalyKind::Dropout)), "{a:?}");
    }

    #[test]
    fn a_lower_sensitivity_number_finds_more() {
        let mut hr = steady_hr(60);
        hr[30] = 156.0;
        let s = streams(Channel::Hr, hr);
        assert!(detect(&s, Sport::Run, Channel::Hr, 12.0).is_empty());
        assert!(!detect(&s, Sport::Run, Channel::Hr, 2.0).is_empty());
    }

    #[test]
    fn speed_beyond_the_sport_and_dropouts() {
        let mut v = vec![3.0f32; 40];
        v[10] = 20.0;
        v[20..22].fill(0.0);
        let a = detect(
            &streams(Channel::Speed, v),
            Sport::Run,
            Channel::Speed,
            DEFAULT_SENSITIVITY,
        );
        let k = kinds(&a);
        assert!(k.contains(&(10, 11, AnomalyKind::OutOfRange)), "{k:?}");
        assert!(k.contains(&(20, 22, AnomalyKind::Dropout)), "{k:?}");
    }

    #[test]
    fn a_stuck_heart_rate_while_moving() {
        let mut s = streams(Channel::Hr, vec![150.0; 200]);
        s.insert(Channel::Moving, vec![1.0; 200]);
        let a = detect(&s, Sport::Run, Channel::Hr, DEFAULT_SENSITIVITY);
        assert_eq!(kinds(&a), vec![(0, 200, AnomalyKind::Stuck)]);
        s.insert(Channel::Moving, vec![0.0; 200]);
        assert!(detect(&s, Sport::Run, Channel::Hr, DEFAULT_SENSITIVITY).is_empty());
    }

    #[test]
    fn heart_rate_locked_onto_running_cadence() {
        let mut s = streams(Channel::Hr, vec![172.0; 90]);
        s.insert(
            Channel::Hr,
            (0..90).map(|i| 170.0 + (i % 4) as f32).collect(),
        );
        s.insert(
            Channel::Cadence,
            (0..90).map(|i| 85.0 + (i % 4) as f32 / 2.0).collect(),
        );
        let a = detect(&s, Sport::Run, Channel::Hr, DEFAULT_SENSITIVITY);
        assert!(
            kinds(&a).contains(&(0, 90, AnomalyKind::CadenceLock)),
            "{a:?}"
        );
    }

    #[test]
    fn distance_going_backwards_and_a_position_thrown_off() {
        let mut s = streams(Channel::Distance, vec![0.0, 3.0, 6.0, 4.0, 9.0, 12.0]);
        let lat: Vec<f32> = (0..6).map(|i| 50.0 + 0.00003 * i as f32).collect();
        let mut lat_off = lat.clone();
        lat_off[3] += 0.01; // about 1.1 km away for a second
        s.insert(Channel::Lat, lat_off);
        s.insert(Channel::Lon, vec![8.0; 6]);
        let all = detect_all(&s, Sport::Run, DEFAULT_SENSITIVITY);
        let k: Vec<_> = all.iter().map(|a| (a.channel, a.start, a.kind)).collect();
        assert!(
            k.contains(&(Channel::Distance, 3, AnomalyKind::Backwards)),
            "{k:?}"
        );
        assert!(k.contains(&(Channel::Lat, 3, AnomalyKind::Jump)), "{k:?}");
    }

    #[test]
    fn speed_that_disagrees_with_distance() {
        let n = 60;
        let mut s = streams(Channel::Speed, vec![3.0; n]);
        s.insert(Channel::Distance, (0..n).map(|i| 3.0 * i as f32).collect());
        assert!(detect(&s, Sport::Run, Channel::Speed, DEFAULT_SENSITIVITY).is_empty());
        // A treadmill watch reading double for 20 s.
        let mut v = vec![3.0f32; n];
        v[20..40].fill(6.0);
        s.insert(Channel::Speed, v);
        let a = detect(&s, Sport::Run, Channel::Speed, DEFAULT_SENSITIVITY);
        assert!(
            a.iter().any(|a| a.kind == AnomalyKind::SpeedDistance),
            "{a:?}"
        );
    }

    #[test]
    fn fill_draws_a_line_and_keeps_pinned_samples() {
        let v = [10.0, 99.0, 99.0, 40.0, 99.0];
        let flagged = [
            Anomaly {
                channel: Channel::Hr,
                start: 1,
                end: 3,
                kind: AnomalyKind::Spike,
            },
            Anomaly {
                channel: Channel::Hr,
                start: 4,
                end: 5,
                kind: AnomalyKind::Spike,
            },
        ];
        assert_eq!(&fill(&v, &flagged, &[])[..4], &[10.0, 20.0, 30.0, 40.0]);
        assert!(fill(&v, &flagged, &[])[4].is_nan(), "nothing after it");
        let kept = fill(&v, &flagged, &[false, false, true]);
        assert_eq!(&kept[..3], &[10.0, 54.5, 99.0]);
    }
}
