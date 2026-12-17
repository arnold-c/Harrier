//! Offline reverse geocoding: the nearest named place to a point, from the
//! GeoNames places of 1000 or more people that `reverse_geocoder` bundles.
//! Nothing leaves the computer.
//!
//! GeoNames lists the former boroughs of some merged cities as places of
//! their own (North York and Scarborough beside Toronto), so a route is
//! described by every place it passes, not only where it starts.

use std::sync::OnceLock;

use harrier_core::geo::haversine_m;
use reverse_geocoder::ReverseGeocoder;

/// Seconds between the fixes looked up along a 1 Hz track.
pub const PLACE_SAMPLE_S: usize = 60;

/// Metres between the points looked up along a segment polyline.
pub const PLACE_SAMPLE_M: f64 = 500.0;

fn geocoder() -> &'static ReverseGeocoder {
    static GEOCODER: OnceLock<ReverseGeocoder> = OnceLock::new();
    GEOCODER.get_or_init(ReverseGeocoder::new)
}

/// "Toronto, Ontario, CA": the nearest place, its region and country code.
pub fn place_at(lat: f64, lon: f64) -> Option<String> {
    if !(lat.is_finite() && lon.is_finite()) {
        return None;
    }
    let r = geocoder().search((lat, lon)).record;
    let parts = [r.name.as_str(), r.admin1.as_str(), r.cc.as_str()];
    Some(
        parts
            .iter()
            .filter(|p| !p.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join(", "),
    )
}

/// The distinct places a 1 Hz track passes, in the order first reached: the
/// first fix, one fix every [`PLACE_SAMPLE_S`] seconds, and the last fix.
pub fn places_along(lat: &[f32], lon: &[f32]) -> Vec<String> {
    let fixes = crate::fixes(lat, lon);
    let last = fixes.len().saturating_sub(1);
    distinct_places(
        fixes
            .iter()
            .enumerate()
            .filter(|(k, _)| k % PLACE_SAMPLE_S == 0 || *k == last)
            .map(|(_, (_, la, lo))| (*la, *lo)),
    )
}

/// The distinct places a `[lat, lon]` polyline (a segment's geometry)
/// passes, in order: its first point, one point every [`PLACE_SAMPLE_M`]
/// metres, and its last point.
pub fn places_along_polyline(polyline: &[[f64; 2]]) -> Vec<String> {
    let last = polyline.len().saturating_sub(1);
    let mut since = f64::INFINITY;
    let sampled = polyline.iter().enumerate().filter_map(|(k, p)| {
        if k > 0 {
            let q = polyline[k - 1];
            since += haversine_m(q[0], q[1], p[0], p[1]);
        }
        (since >= PLACE_SAMPLE_M || k == last).then(|| {
            since = 0.0;
            (p[0], p[1])
        })
    });
    distinct_places(sampled)
}

fn distinct_places(points: impl Iterator<Item = (f64, f64)>) -> Vec<String> {
    points
        .filter_map(|(la, lo)| place_at(la, lo))
        .fold(Vec::new(), |mut out, place| {
            if !out.contains(&place) {
                out.push(place);
            }
            out
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_the_nearest_place() {
        assert_eq!(
            place_at(43.6532, -79.3832).as_deref(),
            Some("Toronto, Ontario, CA")
        );
        assert_eq!(place_at(f64::NAN, 0.0), None);
    }

    #[test]
    fn lists_each_place_a_track_passes_once() {
        // North York to downtown Toronto and back, at 1 Hz, with a gap.
        let leg: Vec<(f32, f32)> = (0..600)
            .map(|i| (43.77 - 0.0001 * i as f32, -79.41))
            .collect();
        let mut track: Vec<(f32, f32)> = leg.clone();
        track.push((f32::NAN, f32::NAN));
        track.extend(leg.iter().rev());
        let (lat, lon): (Vec<f32>, Vec<f32>) = track.into_iter().unzip();
        assert_eq!(
            places_along(&lat, &lon),
            vec!["North York, Ontario, CA", "Toronto, Ontario, CA"]
        );
        assert!(places_along(&[], &[]).is_empty());
    }

    #[test]
    fn lists_each_place_a_polyline_passes_once() {
        // North York to downtown Toronto, sparse points like a simplified line.
        let line: Vec<[f64; 2]> = (0..=12)
            .map(|i| [43.77 - 0.01 * i as f64, -79.41])
            .collect();
        assert_eq!(
            places_along_polyline(&line),
            vec!["North York, Ontario, CA", "Toronto, Ontario, CA"]
        );
        assert!(places_along_polyline(&[]).is_empty());
    }
}
