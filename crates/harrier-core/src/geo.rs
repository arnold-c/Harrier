//! Small geodesy helpers shared by the importers and the geo crate.

/// Mean Earth radius in metres.
pub const EARTH_RADIUS_M: f64 = 6_371_008.8;

/// Great-circle distance in metres between two points in degrees.
pub fn haversine_m(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let (p1, p2) = (lat1.to_radians(), lat2.to_radians());
    let dp = p2 - p1;
    let dl = (lon2 - lon1).to_radians();
    let a = (dp / 2.0).sin().powi(2) + p1.cos() * p2.cos() * (dl / 2.0).sin().powi(2);
    2.0 * EARTH_RADIUS_M * a.sqrt().asin()
}

/// Initial bearing in degrees (0 = north, clockwise) from point 1 to point 2.
pub fn bearing_deg(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    let (p1, p2) = (lat1.to_radians(), lat2.to_radians());
    let dl = (lon2 - lon1).to_radians();
    let y = dl.sin() * p2.cos();
    let x = p1.cos() * p2.sin() - p1.sin() * p2.cos() * dl.cos();
    (y.atan2(x).to_degrees() + 360.0) % 360.0
}

/// Total climb in metres, counting a rise only once it exceeds `hysteresis`
/// metres above the last low point. Gaps (`NaN`) are skipped.
pub fn ascent_with_hysteresis(alt: &[f32], hysteresis: f64) -> f64 {
    let mut total = 0.0;
    let mut low: Option<f64> = None;
    let mut high: Option<f64> = None;
    for a in alt.iter().filter(|a| a.is_finite()).map(|a| *a as f64) {
        match (low, high) {
            (None, _) => low = Some(a),
            (Some(l), None) => {
                if a < l {
                    low = Some(a);
                } else if a - l >= hysteresis {
                    high = Some(a);
                }
            }
            (Some(l), Some(h)) => {
                if a > h {
                    high = Some(a);
                } else if h - a >= hysteresis {
                    total += h - l;
                    low = Some(a);
                    high = None;
                }
            }
        }
    }
    if let (Some(l), Some(h)) = (low, high) {
        total += h - l;
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_degree_of_latitude() {
        let d = haversine_m(0.0, 0.0, 1.0, 0.0);
        assert!((d - 111_195.0).abs() < 10.0, "{d}");
    }

    #[test]
    fn bearings() {
        assert!((bearing_deg(0.0, 0.0, 1.0, 0.0) - 0.0).abs() < 1e-6);
        assert!((bearing_deg(0.0, 0.0, 0.0, 1.0) - 90.0).abs() < 1e-6);
    }

    #[test]
    fn ascent_ignores_noise_below_hysteresis() {
        let noisy = [100.0, 101.0, 100.0, 101.0, 100.0];
        assert_eq!(ascent_with_hysteresis(&noisy, 3.0), 0.0);
        let climb = [100.0, 105.0, 103.0, 110.0, 104.0, 120.0];
        assert_eq!(ascent_with_hysteresis(&climb, 3.0), 26.0);
    }
}
