//! TCX reader: one activity per `Activity` element, with laps, track points
//! and the `TPX` extension for speed, watts and run cadence.

use chrono::{DateTime, Utc};
use harrier_core::{RawActivity, RawLap, RawSample, SourceFormat, Sport};

use crate::xml::{Node, ends_with, walk};
use crate::{ImportError, Result, parse_time};

#[derive(Default)]
struct Activity {
    sport: Option<String>,
    id: Option<DateTime<Utc>>,
    notes: Option<String>,
    device: Option<String>,
    laps: Vec<(DateTime<Utc>, Option<f64>, Option<String>)>,
    points: Vec<(DateTime<Utc>, RawSample)>,
    distance: f64,
    seconds: f64,
}

pub fn parse(bytes: &[u8]) -> Result<Vec<RawActivity>> {
    let mut done: Vec<Activity> = Vec::new();
    let mut act: Option<Activity> = None;
    let mut point: Option<(Option<DateTime<Utc>>, RawSample)> = None;

    walk(bytes, |node| match node {
        Node::Open { path, attrs } => {
            if ends_with(path, &["Activities", "Activity"]) {
                let sport = attrs
                    .iter()
                    .find(|(k, _)| k == "Sport")
                    .map(|(_, v)| v.clone());
                act = Some(Activity {
                    sport,
                    ..Default::default()
                });
            } else if ends_with(path, &["Activity", "Lap"]) {
                let start = attrs
                    .iter()
                    .find(|(k, _)| k == "StartTime")
                    .and_then(|(_, v)| parse_time(v));
                if let (Some(a), Some(s)) = (act.as_mut(), start) {
                    a.laps.push((s, None, None));
                }
            } else if ends_with(path, &["Trackpoint"]) {
                point = Some((None, RawSample::default()));
            }
        }
        Node::Text { path, text } => {
            let Some(a) = act.as_mut() else { return };
            let v = text.parse::<f64>().ok();
            if let Some((time, s)) = point.as_mut() {
                match path.last().map(String::as_str) {
                    Some("Time") => *time = parse_time(text),
                    Some("LatitudeDegrees") => s.lat = v,
                    Some("LongitudeDegrees") => s.lon = v,
                    Some("AltitudeMeters") => s.alt = v,
                    Some("DistanceMeters") => s.distance = v,
                    Some("Value") if ends_with(path, &["HeartRateBpm", "Value"]) => s.hr = v,
                    Some("Cadence") | Some("RunCadence") => s.cadence = v,
                    Some("Speed") => s.speed = v,
                    Some("Watts") => s.power = v,
                    _ => {}
                }
            } else if ends_with(path, &["Activity", "Id"]) {
                a.id = parse_time(text);
            } else if ends_with(path, &["Activity", "Notes"]) {
                a.notes = Some(text.to_string());
            } else if ends_with(path, &["Creator", "Name"]) {
                a.device = Some(text.to_string());
            } else if ends_with(path, &["Lap", "TotalTimeSeconds"]) {
                if let Some(l) = a.laps.last_mut() {
                    l.1 = v;
                }
                a.seconds += v.unwrap_or(0.0);
            } else if ends_with(path, &["Lap", "DistanceMeters"]) {
                a.distance += v.unwrap_or(0.0);
            } else if ends_with(path, &["Lap", "TriggerMethod"]) {
                if let Some(l) = a.laps.last_mut() {
                    l.2 = Some(text.to_string());
                }
            }
        }
        Node::Close { path } => {
            if ends_with(path, &["Trackpoint"]) {
                if let (Some(a), Some((Some(t), s))) = (act.as_mut(), point.take()) {
                    a.points.push((t, s));
                }
                point = None;
            } else if ends_with(path, &["Activities", "Activity"]) {
                done.extend(act.take());
            }
        }
    })?;

    if done.is_empty() {
        return Err(ImportError::Invalid("TCX file has no activities".into()));
    }
    done.into_iter().map(to_raw).collect()
}

fn to_raw(a: Activity) -> Result<RawActivity> {
    let start = a
        .laps
        .first()
        .map(|l| l.0)
        .or(a.id)
        .or_else(|| a.points.first().map(|p| p.0))
        .ok_or_else(|| ImportError::Invalid("TCX activity has no start time".into()))?;
    let secs = |t: DateTime<Utc>| (t - start).num_milliseconds() as f64 / 1000.0;
    let sport = a.sport.as_deref().map_or(Sport::Other, |s| match s {
        "Biking" => Sport::Bike,
        "Running" => Sport::Run,
        other => Sport::from_label(other),
    });
    let mut raw = RawActivity::new(SourceFormat::Tcx, start, sport);
    raw.notes = a.notes;
    raw.device = a.device;
    raw.laps = a
        .laps
        .iter()
        .map(|(s, dur, trigger)| RawLap {
            start_s: secs(*s),
            end_s: secs(*s) + dur.unwrap_or(0.0),
            trigger: trigger.clone(),
        })
        .collect();
    raw.samples = a
        .points
        .into_iter()
        .map(|(t, s)| RawSample { t: secs(t), ..s })
        .collect();
    raw.totals.distance_m = (a.distance > 0.0).then_some(a.distance);
    raw.totals.moving_s = (a.seconds > 0.0).then_some(a.seconds);
    Ok(raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TCX: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<TrainingCenterDatabase xmlns="http://www.garmin.com/xmlschemas/TrainingCenterDatabase/v2"
  xmlns:ns3="http://www.garmin.com/xmlschemas/ActivityExtension/v2">
 <Activities>
  <Activity Sport="Running">
   <Id>2025-06-01T06:00:00Z</Id>
   <Lap StartTime="2025-06-01T06:00:00Z">
    <TotalTimeSeconds>2.0</TotalTimeSeconds><DistanceMeters>8.0</DistanceMeters>
    <TriggerMethod>Manual</TriggerMethod>
    <Track>
     <Trackpoint><Time>2025-06-01T06:00:00Z</Time>
      <Position><LatitudeDegrees>51.5</LatitudeDegrees><LongitudeDegrees>-0.1</LongitudeDegrees></Position>
      <AltitudeMeters>20</AltitudeMeters><DistanceMeters>0</DistanceMeters>
      <HeartRateBpm><Value>140</Value></HeartRateBpm>
      <Extensions><ns3:TPX><ns3:Speed>3.9</ns3:Speed><ns3:RunCadence>88</ns3:RunCadence><ns3:Watts>250</ns3:Watts></ns3:TPX></Extensions>
     </Trackpoint>
     <Trackpoint><Time>2025-06-01T06:00:02Z</Time><DistanceMeters>8</DistanceMeters>
      <HeartRateBpm><Value>142</Value></HeartRateBpm></Trackpoint>
    </Track>
   </Lap>
   <Notes>Easy &amp; steady</Notes>
   <Creator><Name>Forerunner 265</Name></Creator>
  </Activity>
  <Activity Sport="Biking"><Id>2025-06-02T06:00:00Z</Id>
   <Lap StartTime="2025-06-02T06:00:00Z"><TotalTimeSeconds>1</TotalTimeSeconds>
    <Track><Trackpoint><Time>2025-06-02T06:00:00Z</Time><Cadence>90</Cadence></Trackpoint></Track>
   </Lap>
  </Activity>
 </Activities>
</TrainingCenterDatabase>"#;

    #[test]
    fn reads_activities_laps_and_extensions() {
        let raws = parse(TCX.as_bytes()).unwrap();
        assert_eq!(raws.len(), 2);
        let run = &raws[0];
        assert_eq!(run.sport, Sport::Run);
        assert_eq!(run.notes.as_deref(), Some("Easy & steady"));
        assert_eq!(run.device.as_deref(), Some("Forerunner 265"));
        assert_eq!(
            run.laps,
            vec![RawLap {
                start_s: 0.0,
                end_s: 2.0,
                trigger: Some("Manual".into())
            }]
        );
        assert_eq!(run.totals.distance_m, Some(8.0));
        let p = &run.samples[0];
        assert_eq!(
            (p.lat, p.lon, p.alt, p.distance),
            (Some(51.5), Some(-0.1), Some(20.0), Some(0.0))
        );
        assert_eq!(
            (p.hr, p.speed, p.cadence, p.power),
            (Some(140.0), Some(3.9), Some(88.0), Some(250.0))
        );
        assert_eq!((run.samples[1].t, run.samples[1].hr), (2.0, Some(142.0)));
        assert_eq!(raws[1].sport, Sport::Bike);
        assert_eq!(raws[1].samples[0].cadence, Some(90.0));
    }
}
