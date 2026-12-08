//! Time zone of an activity from its first GPS fix, for formats (GPX, TCX)
//! that store only UTC.

use std::sync::OnceLock;

use chrono::{Offset, TimeZone};
use chrono_tz::Tz;
use harrier_core::RawActivity;
use tzf_rs::DefaultFinder;

fn finder() -> &'static DefaultFinder {
    static FINDER: OnceLock<DefaultFinder> = OnceLock::new();
    FINDER.get_or_init(DefaultFinder::new)
}

/// IANA zone name at a point, if any.
pub fn zone_at(lat: f64, lon: f64) -> Option<Tz> {
    finder().get_tz_name(lon, lat).parse().ok()
}

/// Sets `tz_offset_s` from the first GPS fix when the file did not say.
pub fn fill_offset(mut raw: RawActivity) -> RawActivity {
    if raw.tz_offset_s.is_none() {
        raw.tz_offset_s = raw
            .samples
            .iter()
            .find_map(|s| Some((s.lat?, s.lon?)))
            .and_then(|(lat, lon)| zone_at(lat, lon))
            .map(|tz| {
                tz.offset_from_utc_datetime(&raw.start_utc.naive_utc())
                    .fix()
                    .local_minus_utc()
            });
    }
    raw
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use harrier_core::{RawSample, SourceFormat, Sport};

    #[test]
    fn offset_follows_location_and_dst() {
        assert_eq!(zone_at(51.5, -0.12), Some(chrono_tz::Europe::London));
        let at = |m| {
            let mut raw = RawActivity::new(
                SourceFormat::Gpx,
                Utc.with_ymd_and_hms(2025, m, 1, 12, 0, 0).unwrap(),
                Sport::Run,
            );
            raw.samples = vec![RawSample {
                lat: Some(40.7),
                lon: Some(-74.0),
                ..Default::default()
            }];
            fill_offset(raw).tz_offset_s
        };
        assert_eq!(at(1), Some(-5 * 3600));
        assert_eq!(at(7), Some(-4 * 3600));
    }
}
