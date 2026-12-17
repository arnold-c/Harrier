//! Matching done activities to planned workouts, how closely they followed
//! the plan, and what that teaches the models: a target met or missed is a
//! bounded observation for the capacity model, and planned against actual
//! load calibrates later estimates.

use std::collections::HashMap;

use chrono::{Duration, FixedOffset, NaiveDate, NaiveTime, Timelike};
use harrier_core::{Activity, ActivityId, Channel, Sport, ThresholdKind};
use harrier_metrics::series;
use harrier_model::response::ObservationKind;
use harrier_store::activities::ActivityFilter;
use harrier_store::planned as repo;
use harrier_store::planner::{SourcedObservation, replace_sourced_observations};
use harrier_workout::{Context, Measure, PlannedStatus, PlannedWorkout, StepLength, Workout};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::planned::PlannedView;
use crate::{Library, Result, ServiceError};

/// Work steps shorter than this say little about CP.
const MIN_TARGET_S: f64 = 180.0;
/// A step counts as done at this share of its target's low end.
const MET: f64 = 0.98;
/// Reported effort at or above which a missed target is a ceiling.
const HARD_RPE: f64 = 8.0;
/// W′ when the athlete has none, J.
const DEFAULT_W_PRIME: f64 = 20_000.0;
/// How far back calibration looks.
const CALIBRATION_DAYS: i64 = 180;

/// How closely an activity followed its planned workout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Compliance {
    pub activity_id: ActivityId,
    pub planned_duration_s: f64,
    pub actual_duration_s: f64,
    pub planned_distance_m: f64,
    pub actual_distance_m: Option<f64>,
    /// Coggan load (session RPE for strength), planned and done.
    pub planned_load: f64,
    pub actual_load: Option<f64>,
    /// 0 to 1: how near duration and load came to the plan.
    pub score: f64,
}

impl Compliance {
    pub fn new(view: &PlannedView, activity: &Activity, actual_load: Option<f64>) -> Self {
        let e = &view.estimate;
        let planned_load = e.load(Default::default(), view.workout.sport);
        let f = &activity.fields;
        let ratios: Vec<f64> = [
            (f.duration_s, e.duration_s),
            (actual_load.unwrap_or(f64::NAN), planned_load),
        ]
        .into_iter()
        .filter(|(a, p)| a.is_finite() && *p > 0.0)
        .map(|(a, p)| (1.0 - a / p).abs().min(1.0))
        .collect();
        let score = if ratios.is_empty() {
            1.0
        } else {
            1.0 - ratios.iter().sum::<f64>() / ratios.len() as f64
        };
        Self {
            activity_id: activity.id,
            planned_duration_s: e.duration_s,
            actual_duration_s: f.duration_s,
            planned_distance_m: e.distance_m,
            actual_distance_m: f.distance_m,
            planned_load,
            actual_load,
            score,
        }
    }
}

/// Factors planned load is multiplied by, learned from what was done.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct Calibration {
    /// By library workout id, from at least two matches.
    pub by_workout: HashMap<String, f64>,
    /// By sport, from at least three matches.
    pub by_sport: HashMap<Sport, f64>,
}

impl Calibration {
    /// The factor for a workout of `sport`, from its own matches, else its
    /// sport's, else 1.
    pub fn factor(&self, sport: Sport, workout_id: Option<&str>) -> f64 {
        workout_id
            .and_then(|id| self.by_workout.get(id))
            .or_else(|| self.by_sport.get(&sport))
            .copied()
            .unwrap_or(1.0)
    }
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        0.5 * (v[n / 2 - 1] + v[n / 2])
    }
}

fn local_time(a: &Activity) -> NaiveTime {
    let offset =
        FixedOffset::east_opt(a.fields.tz_offset_s).unwrap_or(FixedOffset::east_opt(0).unwrap());
    a.fields.start_utc.with_timezone(&offset).time()
}

/// Minutes between a planned time (noon when unset) and an activity's
/// start, for choosing among several planned workouts of a sport.
fn time_gap(p: &PlannedWorkout, a: &Activity) -> i64 {
    let planned = p
        .time
        .unwrap_or(NaiveTime::from_hms_opt(12, 0, 0).expect("noon"));
    let start = local_time(a);
    let minutes = |t: NaiveTime| (t.hour() * 60 + t.minute()) as i64;
    (minutes(planned) - minutes(start)).abs()
}

impl Library {
    /// Matches activity `id` to a planned workout of its sport on its day
    /// that nothing has done yet (the nearest in time), and records what
    /// the planned targets show. Returns the planned workout's id.
    pub fn match_activity_to_plan(&self, id: ActivityId) -> Result<Option<i64>> {
        let done = repo::for_activity(&self.conn(), self.athlete(), id)?;
        if let Some(p) = done {
            self.record_target_observations(&p)?;
            return Ok(p.id);
        }
        let a = self.activity(id)?;
        let date = a.local_date();
        let candidates = repo::list(&self.conn(), self.athlete(), Some(date), Some(date))?;
        let mut free: Vec<PlannedWorkout> = Vec::new();
        for p in candidates {
            if p.activity_id.is_some() || p.status != PlannedStatus::Planned {
                continue;
            }
            if self.planned_sport(&p)? == Some(a.fields.sport) {
                free.push(p);
            }
        }
        let Some(mut best) = free.into_iter().min_by_key(|p| time_gap(p, &a)) else {
            return Ok(None);
        };
        repo::set_activity(
            &self.conn(),
            self.athlete(),
            best.id.expect("stored"),
            Some(id),
        )?;
        best.activity_id = Some(id);
        self.record_target_observations(&best)?;
        self.plan_changed();
        Ok(best.id)
    }

    /// Matches the free planned workouts on `date` to that day's
    /// activities.
    pub fn match_planned_on(&self, date: NaiveDate) -> Result<()> {
        let acts = self.list_activities(&ActivityFilter {
            from: Some(date),
            to: Some(date),
            ..Default::default()
        })?;
        for a in acts {
            self.match_activity_to_plan(a.id)?;
        }
        Ok(())
    }

    /// Sets which activity did planned workout `id`, or none.
    pub fn link_planned_activity(
        &self,
        id: i64,
        activity: Option<ActivityId>,
    ) -> Result<PlannedView> {
        let conn = self.conn();
        if let Some(a) = activity {
            if let Some(other) = repo::for_activity(&conn, self.athlete(), a)? {
                repo::set_activity(&conn, self.athlete(), other.id.expect("stored"), None)?;
                replace_sourced_observations(&conn, self.athlete(), &source(other.id), &[])?;
            }
        }
        repo::set_activity(&conn, self.athlete(), id, activity)?;
        let p = repo::get(&conn, self.athlete(), id)?
            .ok_or_else(|| ServiceError::Invalid(format!("no planned workout {id}")))?;
        drop(conn);
        self.record_target_observations(&p)?;
        self.plan_changed();
        self.planned(p.date, p.date)?
            .into_iter()
            .find(|v| v.planned.id == Some(id))
            .ok_or_else(|| ServiceError::Invalid(format!("no planned workout {id}")))
    }

    fn planned_sport(&self, p: &PlannedWorkout) -> Result<Option<Sport>> {
        if let Some(w) = &p.own {
            return Ok(Some(w.sport));
        }
        Ok(match &p.workout_id {
            Some(id) => self.workout(id).ok().map(|w| w.workout.sport),
            None => None,
        })
    }

    fn effective_workout(&self, p: &PlannedWorkout) -> Option<Workout> {
        let lib = p.workout_id.as_deref().and_then(|id| self.workout(id).ok());
        p.effective(lib.as_ref().map(|l| &l.workout))
    }

    /// Replaces planned workout `p`'s capacity observations: the best
    /// effort held for each work step of at least three minutes with a
    /// power target either met it (CP is at least that effort less W′ over
    /// its length) or, on a hard day, missed it (CP is below the target
    /// less W′ over its length).
    fn record_target_observations(&self, p: &PlannedWorkout) -> Result<()> {
        let rows = match (p.activity_id, self.effective_workout(p)) {
            (Some(a), Some(w)) => self.target_observations(p, &w, a)?,
            _ => Vec::new(),
        };
        Ok(replace_sourced_observations(
            &self.conn(),
            self.athlete(),
            &source(p.id),
            &rows,
        )?)
    }

    fn target_observations(
        &self,
        p: &PlannedWorkout,
        w: &Workout,
        activity: ActivityId,
    ) -> Result<Vec<SourcedObservation>> {
        let capacity = match w.sport {
            Sport::Bike => "bike_cp_curve",
            Sport::Run => "run_cp_curve",
            _ => return Ok(Vec::new()),
        };
        let a = self.activity(activity)?;
        let streams = self.streams(activity, &[Channel::Power])?;
        let Some(power) = streams.get(Channel::Power) else {
            return Ok(Vec::new());
        };
        let profile = self.profile()?;
        let ctx = Context::new(&profile, w.sport, p.date);
        let w_prime = ctx
            .threshold(ThresholdKind::WPrime)
            .unwrap_or(DEFAULT_W_PRIME);
        // Its RPE, else its hardest set's with RIR read as RPE.
        let rpe = self.peak_effort(&a)?;
        let mut floor: Option<f64> = None;
        let mut ceiling: Option<f64> = None;
        for step in w.expanded() {
            let (StepLength::Time { seconds }, Some(t)) = (step.length, step.target.as_ref())
            else {
                continue;
            };
            let Some(target) = ctx.resolve(t).filter(|r| r.measure == Measure::Power) else {
                continue;
            };
            if !step.intensity.is_work() || seconds < MIN_TARGET_S || target.range.low <= 0.0 {
                continue;
            }
            let Some(best) = series::best_average(power, seconds as usize, true) else {
                continue;
            };
            if best >= MET * target.range.low {
                let v = best - w_prime / seconds;
                floor = Some(floor.map_or(v, |f: f64| f.max(v)));
            } else if rpe.is_some_and(|r| r >= HARD_RPE) {
                let v = target.range.low - w_prime / seconds;
                ceiling = Some(ceiling.map_or(v, |c: f64| c.min(v)));
            }
        }
        let obs = |value: f64, kind| SourcedObservation {
            capacity: capacity.into(),
            activity_id: Some(activity),
            date: p.date,
            value: value.max(50.0),
            kind,
            rpe,
        };
        Ok([
            floor.map(|v| obs(v, ObservationKind::LowerBound)),
            ceiling.map(|v| obs(v, ObservationKind::UpperBound)),
        ]
        .into_iter()
        .flatten()
        .collect())
    }

    /// What planned load should be multiplied by, from planned workouts
    /// done in the half year before `before`.
    pub fn load_calibration(&self, before: NaiveDate) -> Result<Calibration> {
        let from = before - Duration::days(CALIBRATION_DAYS);
        let matched: Vec<PlannedWorkout> = repo::matched_since(&self.conn(), self.athlete(), from)?
            .into_iter()
            .filter(|p| p.date < before)
            .collect();
        let views = match (matched.first(), matched.last()) {
            (Some(a), Some(b)) => self.planned(a.date, b.date)?,
            _ => return Ok(Calibration::default()),
        };
        let mut by_workout: HashMap<String, Vec<f64>> = HashMap::new();
        let mut by_sport: HashMap<Sport, Vec<f64>> = HashMap::new();
        for v in views.iter().filter(|v| v.planned.activity_id.is_some()) {
            let Some(c) = &v.compliance else { continue };
            let Some(actual) = c.actual_load else {
                continue;
            };
            if c.planned_load < 5.0 {
                continue;
            }
            let r = (actual / c.planned_load).clamp(0.5, 2.0);
            if let Some(id) = &v.planned.workout_id {
                by_workout.entry(id.clone()).or_default().push(r);
            }
            by_sport.entry(v.workout.sport).or_default().push(r);
        }
        Ok(Calibration {
            by_workout: by_workout
                .into_iter()
                .filter(|(_, r)| r.len() >= 2)
                .map(|(k, r)| (k, median(r)))
                .collect(),
            by_sport: by_sport
                .into_iter()
                .filter(|(_, r)| r.len() >= 3)
                .map(|(k, r)| (k, median(r)))
                .collect(),
        })
    }
}

fn source(planned: Option<i64>) -> String {
    format!("planned:{}", planned.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::ManualActivity;
    use harrier_core::Threshold;
    use harrier_store::planner::list_observations;

    fn d(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 3, day).unwrap()
    }

    fn manual(date: NaiveDate, sport: Sport, minutes: f64, hour: u32) -> ManualActivity {
        ManualActivity {
            date,
            time: NaiveTime::from_hms_opt(hour, 0, 0),
            sport,
            sub_sport: None,
            name: None,
            duration_s: minutes * 60.0,
            distance_m: None,
            rpe: Some(6.0),
            notes: String::new(),
        }
    }

    #[test]
    fn activities_match_planned_workouts_of_their_sport_and_day() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let ride = lib
            .place_workout(d(3), None, "builtin:bike-endurance-90")
            .unwrap();
        let mut am = lib
            .place_workout(d(3), None, "builtin:run-easy-45")
            .unwrap();
        am.planned.time = NaiveTime::from_hms_opt(7, 0, 0);
        lib.update_planned(&am.planned).unwrap();
        let pm = lib
            .place_workout(
                d(3),
                NaiveTime::from_hms_opt(18, 0, 0),
                "builtin:run-easy-45",
            )
            .unwrap();

        let evening = lib
            .create_manual_activity(&manual(d(3), Sport::Run, 40.0, 18))
            .unwrap();
        let morning = lib
            .create_manual_activity(&manual(d(3), Sport::Run, 45.0, 7))
            .unwrap();
        lib.create_manual_activity(&manual(d(4), Sport::Bike, 60.0, 9))
            .unwrap();

        let views = lib.planned(d(3), d(3)).unwrap();
        let get = |id: Option<i64>| views.iter().find(|v| v.planned.id == id).unwrap();
        assert_eq!(get(am.planned.id).planned.activity_id, Some(morning));
        assert_eq!(get(pm.planned.id).planned.activity_id, Some(evening));
        assert_eq!(
            get(ride.planned.id).planned.activity_id,
            None,
            "the ride was the next day"
        );
        let c = get(am.planned.id).compliance.as_ref().unwrap();
        assert!((c.score - 1.0).abs() < 0.5, "{c:?}");
        assert_eq!(c.actual_duration_s, 45.0 * 60.0);

        // A workout placed on a day already done matches straight away.
        let late = lib
            .place_workout(d(4), None, "builtin:bike-recovery")
            .unwrap();
        assert!(late.planned.activity_id.is_some());

        // Unlinking and relinking by hand.
        let v = lib
            .link_planned_activity(pm.planned.id.unwrap(), None)
            .unwrap();
        assert!(v.compliance.is_none());
        let v = lib
            .link_planned_activity(am.planned.id.unwrap(), Some(evening))
            .unwrap();
        assert_eq!(v.planned.activity_id, Some(evening));
        let views = lib.planned(d(3), d(3)).unwrap();
        assert_eq!(
            views
                .iter()
                .filter(|v| v.planned.activity_id == Some(evening))
                .count(),
            1
        );
    }

    #[test]
    fn met_targets_become_capacity_floors() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        for (kind, value) in [
            (ThresholdKind::Cp, 250.0),
            (ThresholdKind::WPrime, 18_000.0),
        ] {
            lib.upsert_threshold(&Threshold {
                id: None,
                sport: Some(Sport::Bike),
                sub_sport: None,
                kind,
                value,
                valid_from: d(1),
                source: "manual".into(),
            })
            .unwrap();
        }
        let mut w = lib.workout("builtin:bike-threshold-2x20").unwrap().workout;
        w.items =
            harrier_workout::parse_steps("- 10m Z1\n- 20m 100% CP\n- 10m Z1", Sport::Bike).unwrap();
        let planned = lib.place_own_workout(d(5), None, &w).unwrap();

        // An activity that held 255 W for the 20 minutes.
        let a = lib
            .create_manual_activity(&manual(d(5), Sport::Bike, 40.0, 9))
            .unwrap();
        let mut s = harrier_core::Streams::new(2400);
        s.insert(
            Channel::Power,
            (0..2400)
                .map(|i| {
                    if (600..1800).contains(&i) {
                        255.0
                    } else {
                        150.0
                    }
                })
                .collect(),
        );
        harrier_store::streams::save(&lib.conn(), a, &s).unwrap();
        lib.link_planned_activity(planned.planned.id.unwrap(), Some(a))
            .unwrap();

        let obs = list_observations(&lib.conn(), 1, "bike_cp_curve", None, None).unwrap();
        assert_eq!(obs.len(), 1);
        assert_eq!(obs[0].kind, ObservationKind::LowerBound);
        assert!(
            (obs[0].value - (255.0 - 18_000.0 / 1200.0)).abs() < 1.0,
            "{}",
            obs[0].value
        );

        // Matching again replaces rather than adds.
        lib.match_activity_to_plan(a).unwrap();
        assert_eq!(
            list_observations(&lib.conn(), 1, "bike_cp_curve", None, None)
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn calibration_prefers_the_workouts_own_matches() {
        let c = Calibration {
            by_workout: [("w".to_string(), 1.2)].into(),
            by_sport: [(Sport::Run, 0.9)].into(),
        };
        assert_eq!(c.factor(Sport::Run, Some("w")), 1.2);
        assert_eq!(c.factor(Sport::Run, Some("other")), 0.9);
        assert_eq!(c.factor(Sport::Bike, None), 1.0);
        assert_eq!(median(vec![3.0, 1.0, 2.0, 10.0]), 2.5);
    }
}
