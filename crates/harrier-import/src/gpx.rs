//! GPX reader: track points with elevation and time, Garmin
//! `TrackPointExtension` (hr, cad, atemp, speed) and the common power tags
//! (`power`, `pwr:PowerInWatts`). All tracks in a file form one activity.

use chrono::{DateTime, Utc};
use harrier_core::{RawActivity, RawSample, SourceFormat, Sport};

use crate::xml::{Node, ends_with, walk};
use crate::{ImportError, Result, parse_time};

#[derive(Default)]
struct Point {
    time: Option<DateTime<Utc>>,
    sample: RawSample,
}

pub fn parse(bytes: &[u8]) -> Result<RawActivity> {
    let mut points: Vec<Point> = Vec::new();
    let mut current: Option<Point> = None;
    let mut name = None;
    let mut kind = None;
    let mut meta_time = None;
    let mut desc = None;
    let mut creator = None;

    walk(bytes, |node| match node {
        Node::Open { path, attrs } => {
            if ends_with(path, &["gpx"]) {
                creator = attrs
                    .iter()
                    .find(|(k, _)| k == "creator")
                    .map(|(_, v)| v.clone());
            }
            if ends_with(path, &["trkpt"]) {
                let get = |k: &str| {
                    attrs
                        .iter()
                        .find(|(a, _)| a == k)
                        .and_then(|(_, v)| v.parse().ok())
                };
                let mut p = Point::default();
                p.sample.lat = get("lat");
                p.sample.lon = get("lon");
                current = Some(p);
            }
        }
        Node::Text { path, text } => {
            if let Some(p) = current.as_mut() {
                let v = text.parse::<f64>().ok();
                match path.last().map(String::as_str) {
                    Some("time") => p.time = parse_time(text),
                    Some("ele") => p.sample.alt = v,
                    Some("hr") | Some("heartrate") => p.sample.hr = v,
                    Some("cad") | Some("cadence") => p.sample.cadence = v,
                    Some("atemp") | Some("temp") => p.sample.temp = v,
                    Some("speed") => p.sample.speed = v,
                    Some("power") | Some("PowerInWatts") | Some("watts") => p.sample.power = v,
                    _ => {}
                }
            } else if ends_with(path, &["trk", "name"])
                || (name.is_none() && ends_with(path, &["metadata", "name"]))
            {
                name = Some(text.to_string());
            } else if ends_with(path, &["trk", "type"]) {
                kind = Some(text.to_string());
            } else if ends_with(path, &["trk", "desc"]) {
                desc = Some(text.to_string());
            } else if ends_with(path, &["metadata", "time"]) {
                meta_time = parse_time(text);
            }
        }
        Node::Close { path } => {
            if ends_with(path, &["trkpt"]) {
                points.extend(current.take());
            }
        }
    })?;

    let start = points
        .iter()
        .find_map(|p| p.time)
        .or(meta_time)
        .ok_or_else(|| ImportError::Invalid("GPX file has no timed track points".into()))?;
    let mut raw = RawActivity::new(
        SourceFormat::Gpx,
        start,
        kind.as_deref().map_or(Sport::Other, Sport::from_label),
    );
    raw.name = name;
    raw.notes = desc;
    raw.device = creator;
    raw.samples = points
        .into_iter()
        .filter_map(|p| {
            let t = p.time?;
            Some(RawSample {
                t: (t - start).num_milliseconds() as f64 / 1000.0,
                ..p.sample
            })
        })
        .collect();
    Ok(raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GPX: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<gpx creator="StravaGPX" version="1.1" xmlns="http://www.topografix.com/GPX/1/1"
  xmlns:gpxtpx="http://www.garmin.com/xmlschemas/TrackPointExtension/v1"
  xmlns:pwr="http://www.garmin.com/xmlschemas/PowerExtension/v1">
 <metadata><time>2025-04-05T08:00:00Z</time></metadata>
 <trk>
  <name>Lunch Ride</name>
  <type>cycling</type>
  <trkseg>
   <trkpt lat="47.0" lon="11.0">
    <ele>600.0</ele><time>2025-04-05T08:00:00Z</time>
    <extensions><power>210</power><gpxtpx:TrackPointExtension>
      <gpxtpx:atemp>12</gpxtpx:atemp><gpxtpx:hr>130</gpxtpx:hr><gpxtpx:cad>85</gpxtpx:cad>
    </gpxtpx:TrackPointExtension></extensions>
   </trkpt>
   <trkpt lat="47.0001" lon="11.0">
    <ele>601.0</ele><time>2025-04-05T08:00:01.500Z</time>
    <extensions><pwr:PowerInWatts>220</pwr:PowerInWatts>
     <gpxtpx:TrackPointExtension><gpxtpx:hr>131</gpxtpx:hr></gpxtpx:TrackPointExtension>
    </extensions>
   </trkpt>
   <trkpt lat="47.0002" lon="11.0"><ele>602.0</ele></trkpt>
  </trkseg>
 </trk>
</gpx>"#;

    #[test]
    fn reads_points_and_extensions() {
        let raw = parse(GPX.as_bytes()).unwrap();
        assert_eq!(raw.sport, Sport::Bike);
        assert_eq!(raw.name.as_deref(), Some("Lunch Ride"));
        assert_eq!(raw.device.as_deref(), Some("StravaGPX"));
        assert_eq!(raw.start_utc.to_rfc3339(), "2025-04-05T08:00:00+00:00");
        assert_eq!(raw.samples.len(), 2, "untimed points are dropped");
        let (a, b) = (&raw.samples[0], &raw.samples[1]);
        assert_eq!((a.lat, a.lon, a.alt), (Some(47.0), Some(11.0), Some(600.0)));
        assert_eq!(
            (a.hr, a.cadence, a.temp, a.power),
            (Some(130.0), Some(85.0), Some(12.0), Some(210.0))
        );
        assert_eq!((b.t, b.power, b.hr), (1.5, Some(220.0), Some(131.0)));
    }

    #[test]
    fn rejects_untimed_routes() {
        let route = r#"<gpx><trk><trkseg><trkpt lat="1" lon="2"/></trkseg></trk></gpx>"#;
        assert!(parse(route.as_bytes()).is_err());
    }
}
