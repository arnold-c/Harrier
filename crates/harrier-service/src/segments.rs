//! Routes for the map, segments and effort matching.

use std::collections::BTreeMap;

use chrono::Utc;
use harrier_core::geo::ascent_with_hysteresis;
use harrier_core::{ActivityId, Channel, Sport, Streams};
use harrier_geo::{
    Bounds, BoundsIndex, Route, Segment, create_segment, create_segment_from_points, match_segment,
    route,
};
use harrier_metrics::series;
use harrier_store::segments::{self as repo, SegmentEffort, SegmentRow};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{Library, Result, ServiceError};

fn default_true() -> bool {
    true
}

/// A segment with its geometry and effort summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct SegmentInfo {
    pub id: i64,
    pub name: String,
    pub sport: Sport,
    pub length_m: f64,
    pub gain_m: f64,
    pub avg_grade: f64,
    pub geometry: Segment,
    pub effort_count: u32,
    pub best_s: Option<f64>,
    /// `false` when the segment was imported with an inferred sport and awaits
    /// user confirmation.
    #[serde(default = "default_true")]
    pub confirmed: bool,
}

fn to_box(b: Bounds) -> repo::Box4 {
    [b.min_lat, b.min_lon, b.max_lat, b.max_lon]
}

fn from_box(b: repo::Box4) -> Bounds {
    Bounds {
        min_lat: b[0],
        min_lon: b[1],
        max_lat: b[2],
        max_lon: b[3],
    }
}

/// Averages over `[start_s, end_s)` of a channel.
fn range_mean(streams: &Streams, c: Channel, start_s: f64, end_s: f64) -> Option<f64> {
    let v = streams.get(c)?;
    let (a, b) = (
        start_s.floor().max(0.0) as usize,
        (end_s.ceil() as usize).min(v.len()),
    );
    (a < b).then(|| series::mean(&v[a..b])).flatten()
}

fn effort_from(
    seg: &Segment,
    id: i64,
    sport: Sport,
    confirmed: bool,
    activity: ActivityId,
    streams: &Streams,
    start_s: f64,
    end_s: f64,
) -> SegmentEffort {
    let elapsed = end_s - start_s;
    SegmentEffort {
        id: None,
        segment_id: id,
        activity_id: activity,
        date: None,
        segment_name: None,
        segment_confirmed: confirmed,
        segment_sport: Some(sport),
        activity_name: None,
        start_s,
        end_s,
        elapsed_s: elapsed,
        avg_speed: (elapsed > 0.0).then(|| seg.length_m / elapsed),
        avg_power: range_mean(streams, Channel::Power, start_s, end_s),
        avg_hr: range_mean(streams, Channel::Hr, start_s, end_s),
        vam: (elapsed > 0.0 && seg.gain_m > 0.0).then(|| seg.gain_m / elapsed * 3600.0),
    }
}

impl Library {
    /// The route simplified to `tolerance_m`, with stream indices.
    pub fn route(&self, id: ActivityId, tolerance_m: f64) -> Result<Route> {
        let s = self.streams(id, &[Channel::Lat, Channel::Lon])?;
        Ok(match (s.get(Channel::Lat), s.get(Channel::Lon)) {
            (Some(lat), Some(lon)) => route(lat, lon, tolerance_m),
            _ => Route {
                coordinates: vec![],
                index: vec![],
                bounds: None,
            },
        })
    }

    /// Stores the activity's bounding box for the segment index.
    pub(crate) fn update_bounds(&self, id: ActivityId, streams: &Streams) -> Result<()> {
        let b = match (streams.get(Channel::Lat), streams.get(Channel::Lon)) {
            (Some(lat), Some(lon)) => harrier_geo::bounds(lat, lon).map(to_box),
            _ => None,
        };
        Ok(repo::save_bounds(&self.conn(), id, b)?)
    }

    fn segment_info(&self, row: SegmentRow) -> Result<SegmentInfo> {
        let geometry: Segment = serde_json::from_str(&row.geometry_json)
            .map_err(|e| ServiceError::Invalid(e.to_string()))?;
        let id = row.id.unwrap_or_default();
        let (effort_count, best_s) = repo::effort_summary(&self.conn(), id)?;
        Ok(SegmentInfo {
            id,
            name: row.name,
            sport: row.sport,
            length_m: row.length_m,
            gain_m: row.gain_m,
            avg_grade: geometry.avg_grade(),
            geometry,
            effort_count,
            best_s,
            confirmed: row.confirmed,
        })
    }

    pub fn segments(&self) -> Result<Vec<SegmentInfo>> {
        let rows = repo::segments(&self.conn(), self.athlete())?;
        rows.into_iter().map(|r| self.segment_info(r)).collect()
    }

    pub fn segment(&self, id: i64) -> Result<SegmentInfo> {
        let row = repo::segment(&self.conn(), id)?;
        self.segment_info(row)
    }

    /// Creates a segment from `start_s..end_s` of an activity. Call
    /// [`Library::rematch_segment`] (a background job) to find efforts.
    pub fn create_segment(
        &self,
        activity: ActivityId,
        start_s: f64,
        end_s: f64,
        name: &str,
    ) -> Result<SegmentInfo> {
        let a = self.activity(activity)?;
        let s = self.streams(activity, &[Channel::Lat, Channel::Lon, Channel::Alt])?;
        let (Some(lat), Some(lon)) = (s.get(Channel::Lat), s.get(Channel::Lon)) else {
            return Err(ServiceError::Invalid("activity has no GPS track".into()));
        };
        let seg = create_segment(
            lat,
            lon,
            s.get(Channel::Alt),
            start_s.max(0.0) as usize,
            end_s as usize,
        )
        .ok_or_else(|| ServiceError::Invalid("selection has too few GPS points".into()))?;
        let row = SegmentRow {
            id: None,
            name: if name.trim().is_empty() {
                format!("Segment from {}", a.fields.name)
            } else {
                name.trim().into()
            },
            sport: a.fields.sport,
            geometry_json: serde_json::to_string(&seg)
                .map_err(|e| ServiceError::Invalid(e.to_string()))?,
            length_m: seg.length_m,
            gain_m: seg.gain_m,
            created_at: Utc::now().timestamp(),
            confirmed: true,
        };
        let id = repo::insert_segment(&self.conn(), self.athlete(), &row)?;
        self.segment(id)
    }

    /// Imports a segment from raw `(lat, lon)` coordinates (e.g. GoldenCheetah
    /// `routes.xml`), inferring its most likely sport from overlapping stored
    /// activities without locking it in (`confirmed = false`). Also populates
    /// elevation gain from a matching activity when available, and stores the
    /// initial matched efforts.
    pub fn import_segment_polyline(
        &self,
        name: &str,
        points: &[(f64, f64)],
    ) -> Result<SegmentInfo> {
        let mut seg = create_segment_from_points(points)
            .ok_or_else(|| ServiceError::Invalid("route has too few GPS points".into()))?;

        // Check all stored GPS activities across every sport to infer the most
        // likely sport for this segment.
        let index = BoundsIndex::new(
            repo::all_bounds(&self.conn(), self.athlete(), None)?
                .into_iter()
                .map(|(a, b)| (a, from_box(b))),
        );
        let candidates = index.intersecting(&seg.bounds.expanded(seg.start_gate.radius_m));

        let mut counts: BTreeMap<Sport, usize> = BTreeMap::new();
        let mut matched: Vec<(ActivityId, Sport, Vec<(f64, f64)>, Streams)> = Vec::new();
        for activity in candidates {
            let Ok(act) = self.activity(activity) else {
                continue;
            };
            let Ok(streams) = self.streams(
                activity,
                &[
                    Channel::Lat,
                    Channel::Lon,
                    Channel::Alt,
                    Channel::Power,
                    Channel::Hr,
                ],
            ) else {
                continue;
            };
            let found = match (streams.get(Channel::Lat), streams.get(Channel::Lon)) {
                (Some(lat), Some(lon)) => match_segment(&seg, lat, lon),
                _ => vec![],
            };
            if !found.is_empty() {
                *counts.entry(act.fields.sport).or_default() += found.len();
                let spans: Vec<(f64, f64)> = found.iter().map(|m| (m.start_s, m.end_s)).collect();
                matched.push((activity, act.fields.sport, spans, streams));
            }
        }

        let inferred_sport = counts
            .into_iter()
            .max_by_key(|&(_, c)| c)
            .map_or(Sport::Bike, |(s, _)| s);

        // Estimate gain_m from the first matching activity's altitude stream.
        if seg.gain_m == 0.0 {
            for &(_, sp, ref spans, ref streams) in &matched {
                if sp != inferred_sport {
                    continue;
                }
                if let (Some(alt), Some(&(start_s, end_s))) =
                    (streams.get(Channel::Alt), spans.first())
                {
                    let a = (start_s.floor().max(0.0) as usize).min(alt.len());
                    let b = (end_s.ceil() as usize).min(alt.len());
                    if a < b {
                        seg.gain_m = ascent_with_hysteresis(&alt[a..b], 3.0);
                        break;
                    }
                }
            }
        }

        let row = SegmentRow {
            id: None,
            name: if name.trim().is_empty() {
                "Imported segment".into()
            } else {
                name.trim().into()
            },
            sport: inferred_sport,
            geometry_json: serde_json::to_string(&seg)
                .map_err(|e| ServiceError::Invalid(e.to_string()))?,
            length_m: seg.length_m,
            gain_m: seg.gain_m,
            created_at: Utc::now().timestamp(),
            confirmed: false,
        };
        let id = repo::insert_segment(&self.conn(), self.athlete(), &row)?;

        // Save matched efforts for the inferred sport right away so activities
        // can highlight the unconfirmed segment immediately.
        for (activity, sp, spans, streams) in matched {
            if sp != inferred_sport {
                continue;
            }
            let efforts: Vec<SegmentEffort> = spans
                .into_iter()
                .map(|(start_s, end_s)| {
                    effort_from(&seg, id, inferred_sport, false, activity, &streams, start_s, end_s)
                })
                .collect();
            repo::replace_efforts(&self.conn(), id, activity, &efforts)?;
        }

        self.segment(id)
    }

    /// Confirms a segment (optionally changing its sport). If the sport changed,
    /// clears old efforts and re-matches against activities of the chosen sport.
    pub fn confirm_segment(&self, id: i64, sport: Option<Sport>) -> Result<SegmentInfo> {
        let current = self.segment(id)?;
        let next_sport = sport.unwrap_or(current.sport);
        let sport_changed = next_sport != current.sport;
        repo::update_segment_sport(&self.conn(), id, next_sport, true)?;
        if sport_changed {
            repo::clear_segment_efforts(&self.conn(), id)?;
            self.rematch_segment(id, &mut |_, _| {})?;
        }
        self.segment(id)
    }

    /// Updates a segment's sport (keeping its confirmation state) and rematches
    /// its efforts when the sport changes.
    pub fn set_segment_sport(&self, id: i64, sport: Sport) -> Result<SegmentInfo> {
        let current = self.segment(id)?;
        if sport != current.sport {
            repo::update_segment_sport(&self.conn(), id, sport, current.confirmed)?;
            repo::clear_segment_efforts(&self.conn(), id)?;
            self.rematch_segment(id, &mut |_, _| {})?;
        }
        self.segment(id)
    }

    /// Activity IDs that match at least one unconfirmed segment.
    pub fn unconfirmed_segment_activities(&self) -> Result<Vec<ActivityId>> {
        Ok(repo::activities_with_unconfirmed_segments(
            &self.conn(),
            self.athlete(),
        )?)
    }

    pub fn rename_segment(&self, id: i64, name: &str) -> Result<()> {
        Ok(repo::rename_segment(&self.conn(), id, name)?)
    }

    pub fn delete_segment(&self, id: i64) -> Result<()> {
        Ok(repo::delete_segment(&self.conn(), id)?)
    }

    pub fn segment_efforts(&self, id: i64) -> Result<Vec<SegmentEffort>> {
        Ok(repo::efforts(&self.conn(), id)?)
    }

    pub fn activity_segment_efforts(&self, activity: ActivityId) -> Result<Vec<SegmentEffort>> {
        Ok(repo::activity_efforts(&self.conn(), activity)?)
    }

    fn match_one(
        &self,
        seg_id: i64,
        sport: Sport,
        confirmed: bool,
        seg: &Segment,
        activity: ActivityId,
    ) -> Result<usize> {
        let streams = self.streams(
            activity,
            &[Channel::Lat, Channel::Lon, Channel::Power, Channel::Hr],
        )?;
        let found = match (streams.get(Channel::Lat), streams.get(Channel::Lon)) {
            (Some(lat), Some(lon)) => match_segment(seg, lat, lon),
            _ => vec![],
        };
        let efforts: Vec<SegmentEffort> = found
            .iter()
            .map(|m| effort_from(seg, seg_id, sport, confirmed, activity, &streams, m.start_s, m.end_s))
            .collect();
        repo::replace_efforts(&self.conn(), seg_id, activity, &efforts)?;
        Ok(efforts.len())
    }

    /// Matches a segment against every stored activity of its sport whose
    /// box overlaps it. Returns the number of efforts found.
    pub fn rematch_segment(
        &self,
        id: i64,
        progress: &mut dyn FnMut(usize, usize),
    ) -> Result<usize> {
        let info = self.segment(id)?;
        let index = BoundsIndex::new(
            repo::all_bounds(&self.conn(), self.athlete(), Some(info.sport))?
                .into_iter()
                .map(|(a, b)| (a, from_box(b))),
        );
        let candidates = index.intersecting(
            &info
                .geometry
                .bounds
                .expanded(info.geometry.start_gate.radius_m),
        );
        let mut total = 0;
        for (i, activity) in candidates.iter().enumerate() {
            total += self.match_one(id, info.sport, info.confirmed, &info.geometry, *activity)?;
            progress(i + 1, candidates.len());
        }
        Ok(total)
    }

    /// Matches one (newly imported) activity against every segment.
    pub fn match_activity_segments(&self, activity: ActivityId) -> Result<usize> {
        let a = self.activity(activity)?;
        let bounds = repo::all_bounds(&self.conn(), self.athlete(), Some(a.fields.sport))?
            .into_iter()
            .find(|(id, _)| *id == activity)
            .map(|(_, b)| from_box(b));
        let Some(bounds) = bounds else { return Ok(0) };
        let mut total = 0;
        for seg in self
            .segments()?
            .into_iter()
            .filter(|s| s.sport == a.fields.sport)
        {
            if seg
                .geometry
                .bounds
                .expanded(seg.geometry.start_gate.radius_m)
                .intersects(&bounds)
            {
                total += self.match_one(seg.id, seg.sport, seg.confirmed, &seg.geometry, activity)?;
            }
        }
        Ok(total)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DuplicatePolicy;

    #[test]
    fn segment_from_a_ride_matches_that_ride() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let ride = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../test-files/activities/20260201-110758-activity_21769983496.fit");
        lib.import_file(&ride, DuplicatePolicy::Ask);
        lib.recompute_stale(&mut |_, _| {}).unwrap();
        let id = lib.list_activities(&Default::default()).unwrap()[0].id;

        let r = lib.route(id, 10.0).unwrap();
        assert!(r.coordinates.len() > 10 && r.coordinates.len() < 5000);
        assert!(r.bounds.is_some());

        // A 10-minute stretch an hour in.
        let seg = lib
            .create_segment(id, 3600.0, 4200.0, "Test climb")
            .unwrap();
        assert!(seg.length_m > 500.0, "{}", seg.length_m);
        let mut calls = 0;
        let found = lib.rematch_segment(seg.id, &mut |_, _| calls += 1).unwrap();
        assert_eq!(found, 1);
        assert_eq!(calls, 1);
        let e = &lib.segment_efforts(seg.id).unwrap()[0];
        assert!((e.start_s - 3600.0).abs() < 30.0, "{e:?}");
        assert!(e.avg_hr.is_some());
        assert_eq!(lib.segments().unwrap()[0].effort_count, 1);
        assert_eq!(lib.match_activity_segments(id).unwrap(), 1);
    }
}
