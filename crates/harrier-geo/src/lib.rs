//! Route simplification, bounds, segment matching and offline place names.
//!
//! Tracks are the 1 Hz `lat`/`lon` channels; `NaN` marks a gap. Geometry is
//! done in a local equirectangular projection in metres, which is accurate
//! enough at the scale of a ride.

pub mod index;
pub mod place;
pub mod route;
pub mod segment;

pub use index::BoundsIndex;
pub use place::{place_at, places_along, places_along_polyline};
pub use route::{Bounds, Route, bounds, route};
pub use segment::{
    Gate, Segment, SegmentMatch, create_segment, create_segment_from_points, match_segment,
};

/// A local projection around a reference latitude: x east, y north, metres.
#[derive(Debug, Clone, Copy)]
pub struct Projection {
    cos_lat: f64,
}

impl Projection {
    pub fn around(lat: f64) -> Self {
        Self {
            cos_lat: lat.to_radians().cos(),
        }
    }

    pub fn xy(&self, lat: f64, lon: f64) -> [f64; 2] {
        let r = harrier_core::geo::EARTH_RADIUS_M;
        [lon.to_radians() * self.cos_lat * r, lat.to_radians() * r]
    }
}

/// Finite `(index, lat, lon)` fixes of a track.
pub fn fixes(lat: &[f32], lon: &[f32]) -> Vec<(usize, f64, f64)> {
    lat.iter()
        .zip(lon)
        .enumerate()
        .filter(|(_, (a, o))| a.is_finite() && o.is_finite())
        .map(|(i, (a, o))| (i, *a as f64, *o as f64))
        .collect()
}
