//! Simplified routes for the map, with a map from each point back to its
//! stream index so the map and plots can share hover and selection.

use geo::{Coord, LineString, Simplify};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{Projection, fixes};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
pub struct Bounds {
    pub min_lat: f64,
    pub min_lon: f64,
    pub max_lat: f64,
    pub max_lon: f64,
}

impl Bounds {
    pub fn intersects(&self, o: &Bounds) -> bool {
        self.min_lat <= o.max_lat
            && o.min_lat <= self.max_lat
            && self.min_lon <= o.max_lon
            && o.min_lon <= self.max_lon
    }

    /// Grows the box by roughly `metres` on every side.
    pub fn expanded(&self, metres: f64) -> Bounds {
        let dlat = metres / 111_320.0;
        let dlon = dlat
            / ((self.min_lat + self.max_lat) / 2.0)
                .to_radians()
                .cos()
                .max(0.01);
        Bounds {
            min_lat: self.min_lat - dlat,
            min_lon: self.min_lon - dlon,
            max_lat: self.max_lat + dlat,
            max_lon: self.max_lon + dlon,
        }
    }
}

/// A simplified route. `coordinates` are `[lon, lat]` (GeoJSON order) and
/// `index[i]` is the stream sample of coordinate `i`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Route {
    pub coordinates: Vec<[f64; 2]>,
    pub index: Vec<u32>,
    pub bounds: Option<Bounds>,
}

pub fn bounds(lat: &[f32], lon: &[f32]) -> Option<Bounds> {
    fixes(lat, lon).into_iter().fold(None, |b, (_, a, o)| {
        Some(match b {
            None => Bounds {
                min_lat: a,
                min_lon: o,
                max_lat: a,
                max_lon: o,
            },
            Some(b) => Bounds {
                min_lat: b.min_lat.min(a),
                min_lon: b.min_lon.min(o),
                max_lat: b.max_lat.max(a),
                max_lon: b.max_lon.max(o),
            },
        })
    })
}

/// Douglas–Peucker simplification to `tolerance_m` metres.
pub fn route(lat: &[f32], lon: &[f32], tolerance_m: f64) -> Route {
    let pts = fixes(lat, lon);
    let Some(first) = pts.first() else {
        return Route {
            coordinates: vec![],
            index: vec![],
            bounds: None,
        };
    };
    let proj = Projection::around(first.1);
    let line: LineString<f64> = pts
        .iter()
        .map(|(_, a, o)| {
            let [x, y] = proj.xy(*a, *o);
            Coord { x, y }
        })
        .collect();
    let keep = line.simplify_idx(tolerance_m.max(0.0));
    Route {
        coordinates: keep.iter().map(|k| [pts[*k].2, pts[*k].1]).collect(),
        index: keep.iter().map(|k| pts[*k].0 as u32).collect(),
        bounds: bounds(lat, lon),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn straight_line_simplifies_to_its_ends() {
        let lat: Vec<f32> = (0..100).map(|i| 47.0 + i as f32 * 1e-4).collect();
        let lon = vec![8.0f32; 100];
        let r = route(&lat, &lon, 5.0);
        assert_eq!(r.index, vec![0, 99]);
        assert_eq!(r.coordinates[0], [8.0, 47.0]);
        let b = r.bounds.unwrap();
        assert!((b.max_lat - 47.0099).abs() < 1e-4);
    }

    #[test]
    fn keeps_corners_and_skips_gaps() {
        let mut lat: Vec<f32> = (0..50)
            .map(|i| 47.0 + i as f32 * 1e-4)
            .chain((0..50).map(|_| 47.0049))
            .collect();
        let mut lon: Vec<f32> = (0..50)
            .map(|_| 8.0)
            .chain((0..50).map(|i| 8.0 + i as f32 * 1e-4))
            .collect();
        lat[10] = f32::NAN;
        lon[10] = f32::NAN;
        let r = route(&lat, &lon, 5.0);
        assert_eq!(r.index.len(), 3, "{:?}", r.index);
        assert!(!r.index.contains(&10));
        assert!(route(&[], &[], 5.0).bounds.is_none());
    }

    #[test]
    fn bounds_intersection() {
        let a = Bounds {
            min_lat: 0.0,
            min_lon: 0.0,
            max_lat: 1.0,
            max_lon: 1.0,
        };
        let b = Bounds {
            min_lat: 1.5,
            min_lon: 0.0,
            max_lat: 2.0,
            max_lon: 1.0,
        };
        assert!(!a.intersects(&b));
        assert!(a.expanded(60_000.0).intersects(&b));
    }
}
