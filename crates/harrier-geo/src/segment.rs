//! User-defined segments and effort matching.
//!
//! A segment is a simplified polyline with a start and an end gate (a
//! point, a radius and a bearing). A track matches when it passes the start
//! gate roughly along its bearing, then the end gate, and in between keeps
//! most of the segment within a corridor and covers about its length. That
//! rejects shortcuts, partial passes and the opposite direction.

use harrier_core::geo::{ascent_with_hysteresis, bearing_deg, haversine_m};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::route::{Bounds, bounds, route};
use crate::{Projection, fixes};

/// Gate radius in metres.
pub const GATE_RADIUS_M: f64 = 25.0;
/// Largest difference between track heading and gate bearing, degrees.
pub const BEARING_TOLERANCE_DEG: f64 = 60.0;
/// Half-width of the corridor the track must stay in, metres.
pub const CORRIDOR_M: f64 = 25.0;
/// Share of segment points that must lie inside the corridor.
pub const MIN_COVERAGE: f64 = 0.9;
/// Allowed relative difference between distance covered and segment length.
pub const LENGTH_TOLERANCE: f64 = 0.1;
/// Spacing of points checked against the corridor, metres.
const CHECK_SPACING_M: f64 = 10.0;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
pub struct Gate {
    pub lat: f64,
    pub lon: f64,
    pub radius_m: f64,
    pub bearing_deg: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Segment {
    /// `[lat, lon]` points.
    pub polyline: Vec<[f64; 2]>,
    pub start_gate: Gate,
    pub end_gate: Gate,
    pub length_m: f64,
    pub gain_m: f64,
    pub bounds: Bounds,
}

impl Segment {
    pub fn avg_grade(&self) -> f64 {
        if self.length_m > 0.0 {
            100.0 * self.gain_m / self.length_m
        } else {
            0.0
        }
    }
}

/// One matched pass, in (fractional) seconds from the activity start.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
pub struct SegmentMatch {
    pub start_s: f64,
    pub end_s: f64,
}

/// Heading at fix `k` of `pts`, looking about `metres` ahead (or behind
/// when `ahead` is false).
fn heading(pts: &[(usize, f64, f64)], k: usize, metres: f64, ahead: bool) -> Option<f64> {
    let (_, a0, o0) = pts[k];
    let walk: Box<dyn Iterator<Item = &(usize, f64, f64)>> = if ahead {
        Box::new(pts[k + 1..].iter())
    } else {
        Box::new(pts[..k].iter().rev())
    };
    let far = walk
        .into_iter()
        .find(|(_, a, o)| haversine_m(a0, o0, *a, *o) >= metres)
        .or(if ahead { pts.last() } else { pts.first() })?;
    if far.0 == pts[k].0 {
        return None;
    }
    Some(if ahead {
        bearing_deg(a0, o0, far.1, far.2)
    } else {
        bearing_deg(far.1, far.2, a0, o0)
    })
}

fn angle_between(a: f64, b: f64) -> f64 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}

/// Builds a segment from samples `start..=end` of a track.
pub fn create_segment(
    lat: &[f32],
    lon: &[f32],
    alt: Option<&[f32]>,
    start: usize,
    end: usize,
) -> Option<Segment> {
    let end = end.min(lat.len().saturating_sub(1));
    if start >= end {
        return None;
    }
    let (la, lo) = (&lat[start..=end], &lon[start..=end]);
    let pts = fixes(la, lo);
    if pts.len() < 2 {
        return None;
    }
    let simplified = route(la, lo, 5.0);
    let polyline: Vec<[f64; 2]> = simplified
        .coordinates
        .iter()
        .map(|c| [c[1], c[0]])
        .collect();
    let length_m = pts
        .windows(2)
        .map(|w| haversine_m(w[0].1, w[0].2, w[1].1, w[1].2))
        .sum();
    let gate = |k: usize, ahead: bool| Gate {
        lat: pts[k].1,
        lon: pts[k].2,
        radius_m: GATE_RADIUS_M,
        bearing_deg: heading(&pts, k, 30.0, ahead).unwrap_or(0.0),
    };
    Some(Segment {
        start_gate: gate(0, true),
        end_gate: gate(pts.len() - 1, false),
        polyline,
        length_m,
        gain_m: alt.map_or(0.0, |a| ascent_with_hysteresis(&a[start..=end], 3.0)),
        bounds: bounds(la, lo)?,
    })
}

/// Builds a segment directly from a list of `(lat, lon)` coordinates (for
/// example, imported from GoldenCheetah's `routes.xml`).
pub fn create_segment_from_points(points: &[(f64, f64)]) -> Option<Segment> {
    if points.len() < 2 {
        return None;
    }
    let lat: Vec<f32> = points.iter().map(|&(a, _)| a as f32).collect();
    let lon: Vec<f32> = points.iter().map(|&(_, o)| o as f32).collect();
    create_segment(&lat, &lon, None, 0, lat.len() - 1)
}

/// Runs of consecutive fixes inside a gate, each reduced to its closest fix
/// whose heading agrees with the gate.
fn gate_passes(pts: &[(usize, f64, f64)], gate: &Gate, ahead: bool) -> Vec<usize> {
    let mut passes = Vec::new();
    let mut best: Option<(usize, f64)> = None;
    let mut flush = |best: &mut Option<(usize, f64)>| {
        if let Some((k, _)) = best.take() {
            let ok = heading(pts, k, 20.0, ahead)
                .is_some_and(|h| angle_between(h, gate.bearing_deg) <= BEARING_TOLERANCE_DEG);
            if ok {
                passes.push(k);
            }
        }
    };
    for (k, (_, a, o)) in pts.iter().enumerate() {
        let d = haversine_m(gate.lat, gate.lon, *a, *o);
        if d <= gate.radius_m {
            if best.is_none_or(|(_, bd)| d < bd) {
                best = Some((k, d));
            }
        } else {
            flush(&mut best);
        }
    }
    flush(&mut best);
    passes
}

/// Fractional sample time at which the track comes closest to the gate,
/// interpolating between neighbouring fixes.
fn crossing_time(pts: &[(usize, f64, f64)], k: usize, gate: &Gate, proj: &Projection) -> f64 {
    let g = proj.xy(gate.lat, gate.lon);
    let p = |i: usize| proj.xy(pts[i].1, pts[i].2);
    let mut best = (pts[k].0 as f64, f64::INFINITY);
    for (a, b) in [(k.wrapping_sub(1), k), (k, k + 1)] {
        if a >= pts.len() || b >= pts.len() {
            continue;
        }
        let (pa, pb) = (p(a), p(b));
        let (dx, dy) = (pb[0] - pa[0], pb[1] - pa[1]);
        let len2 = dx * dx + dy * dy;
        let u = if len2 > 0.0 {
            (((g[0] - pa[0]) * dx + (g[1] - pa[1]) * dy) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (cx, cy) = (pa[0] + u * dx, pa[1] + u * dy);
        let d = ((g[0] - cx).powi(2) + (g[1] - cy).powi(2)).sqrt();
        if d < best.1 {
            best = (pts[a].0 as f64 + u * (pts[b].0 as f64 - pts[a].0 as f64), d);
        }
    }
    best.0
}

/// Points along the polyline every [`CHECK_SPACING_M`] metres, projected.
fn check_points(seg: &Segment, proj: &Projection) -> Vec<[f64; 2]> {
    let mut out = Vec::new();
    for w in seg.polyline.windows(2) {
        let (a, b) = (proj.xy(w[0][0], w[0][1]), proj.xy(w[1][0], w[1][1]));
        let len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        let steps = (len / CHECK_SPACING_M).ceil().max(1.0) as usize;
        for s in 0..steps {
            let u = s as f64 / steps as f64;
            out.push([a[0] + u * (b[0] - a[0]), a[1] + u * (b[1] - a[1])]);
        }
    }
    if let Some(last) = seg.polyline.last() {
        out.push(proj.xy(last[0], last[1]));
    }
    out
}

/// Every pass of the track over the segment, in order and not overlapping.
pub fn match_segment(seg: &Segment, lat: &[f32], lon: &[f32]) -> Vec<SegmentMatch> {
    let pts = fixes(lat, lon);
    if pts.len() < 2 {
        return vec![];
    }
    let proj = Projection::around(seg.start_gate.lat);
    let xy: Vec<[f64; 2]> = pts.iter().map(|(_, a, o)| proj.xy(*a, *o)).collect();
    let mut along = vec![0.0; pts.len()];
    for k in 1..pts.len() {
        along[k] = along[k - 1] + haversine_m(pts[k - 1].1, pts[k - 1].2, pts[k].1, pts[k].2);
    }
    let checks = check_points(seg, &proj);
    let starts = gate_passes(&pts, &seg.start_gate, true);
    let ends = gate_passes(&pts, &seg.end_gate, false);

    let mut out = Vec::new();
    let mut after = 0usize;
    for &s in &starts {
        if s < after {
            continue;
        }
        let Some(&e) = ends.iter().find(|e| {
            **e > s && along[**e] - along[s] <= seg.length_m * (1.0 + 5.0 * LENGTH_TOLERANCE)
        }) else {
            continue;
        };
        let covered = along[e] - along[s];
        if (covered - seg.length_m).abs()
            > seg.length_m * LENGTH_TOLERANCE + 2.0 * seg.start_gate.radius_m
        {
            continue;
        }
        let track = &xy[s..=e];
        let inside = checks
            .iter()
            .filter(|c| {
                track.iter().any(|t| {
                    (t[0] - c[0]).powi(2) + (t[1] - c[1]).powi(2) <= CORRIDOR_M * CORRIDOR_M
                })
            })
            .count();
        if (inside as f64) < MIN_COVERAGE * checks.len() as f64 {
            continue;
        }
        out.push(SegmentMatch {
            start_s: crossing_time(&pts, s, &seg.start_gate, &proj),
            end_s: crossing_time(&pts, e, &seg.end_gate, &proj),
        });
        after = e + 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A track at 10 m/s along a path given as (east, north) metres from
    /// (47, 8), one fix per second.
    fn track(path: &[(f64, f64)]) -> (Vec<f32>, Vec<f32>) {
        let deg_lat = 1.0 / 111_195.0;
        let deg_lon = deg_lat / 47f64.to_radians().cos();
        let mut lat = Vec::new();
        let mut lon = Vec::new();
        for w in path.windows(2) {
            let (a, b) = (w[0], w[1]);
            let len = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
            let n = (len / 10.0).round().max(1.0) as usize;
            for i in 0..n {
                let u = i as f64 / n as f64;
                lat.push((47.0 + (a.1 + u * (b.1 - a.1)) * deg_lat) as f32);
                lon.push((8.0 + (a.0 + u * (b.0 - a.0)) * deg_lon) as f32);
            }
        }
        let last = path.last().unwrap();
        lat.push((47.0 + last.1 * deg_lat) as f32);
        lon.push((8.0 + last.0 * deg_lon) as f32);
        (lat, lon)
    }

    /// An L-shaped 2 km segment: 1 km east, then 1 km north.
    fn segment() -> Segment {
        let (lat, lon) = track(&[(0.0, 0.0), (1000.0, 0.0), (1000.0, 1000.0)]);
        create_segment(&lat, &lon, None, 0, lat.len() - 1).unwrap()
    }

    #[test]
    fn creates_gates_and_length() {
        let s = segment();
        assert!((s.length_m - 2000.0).abs() < 5.0, "{}", s.length_m);
        assert!((s.start_gate.bearing_deg - 90.0).abs() < 2.0);
        assert!(s.end_gate.bearing_deg < 2.0 || s.end_gate.bearing_deg > 358.0);
        assert_eq!(s.polyline.len(), 3);
    }

    #[test]
    fn clean_pass_with_lead_in_and_out() {
        let (lat, lon) = track(&[(-500.0, 0.0), (1000.0, 0.0), (1000.0, 1500.0)]);
        let m = match_segment(&segment(), &lat, &lon);
        assert_eq!(m.len(), 1);
        assert!((m[0].start_s - 50.0).abs() < 0.6, "{:?}", m);
        assert!((m[0].end_s - 250.0).abs() < 0.6, "{:?}", m);
    }

    #[test]
    fn reversed_direction_does_not_match() {
        let (lat, lon) = track(&[(1000.0, 1500.0), (1000.0, 0.0), (-500.0, 0.0)]);
        assert!(match_segment(&segment(), &lat, &lon).is_empty());
    }

    #[test]
    fn shortcut_does_not_match() {
        // Diagonal from start to end gate.
        let (lat, lon) = track(&[
            (-200.0, 0.0),
            (0.0, 0.0),
            (1000.0, 1000.0),
            (1000.0, 1200.0),
        ]);
        assert!(match_segment(&segment(), &lat, &lon).is_empty());
    }

    #[test]
    fn partial_pass_does_not_match() {
        let (lat, lon) = track(&[
            (-200.0, 0.0),
            (1000.0, 0.0),
            (1000.0, 400.0),
            (2000.0, 400.0),
        ]);
        assert!(match_segment(&segment(), &lat, &lon).is_empty());
    }

    #[test]
    fn short_gps_dropout_still_matches() {
        let (mut lat, mut lon) = track(&[(-200.0, 0.0), (1000.0, 0.0), (1000.0, 1200.0)]);
        for i in 60..75 {
            lat[i] = f32::NAN;
            lon[i] = f32::NAN;
        }
        assert_eq!(match_segment(&segment(), &lat, &lon).len(), 1);
    }

    #[test]
    fn two_laps_give_two_efforts() {
        let (lat, lon) = track(&[
            (-100.0, 0.0),
            (1000.0, 0.0),
            (1000.0, 1100.0),
            (-100.0, 1100.0),
            (-100.0, 0.0),
            (1000.0, 0.0),
            (1000.0, 1100.0),
        ]);
        let m = match_segment(&segment(), &lat, &lon);
        assert_eq!(m.len(), 2, "{m:?}");
        assert!(m[1].start_s > m[0].end_s);
    }
}
