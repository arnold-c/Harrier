//! Seasons, events, day notes, manual activities, search and the calendar.

use std::collections::BTreeMap;

use chrono::{
    Datelike, Duration, Local, NaiveDate, NaiveTime, Offset, TimeZone, Timelike, Weekday,
};
use harrier_core::calendar::{DayNote, Event, Season};
use harrier_core::{ActivityId, NewActivity, SourceFormat, Sport};
use harrier_metrics::pmc::LoadModel;
use harrier_store::calendar::{self as repo, SearchHit};
use harrier_store::{activities, metrics};
use harrier_workout::PlannedStatus;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::planned::PlannedView;
use crate::{Library, Result, ServiceError};

/// A session entered without a file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ManualActivity {
    pub date: NaiveDate,
    /// Local start time; noon when unset.
    pub time: Option<NaiveTime>,
    pub sport: Sport,
    pub sub_sport: Option<String>,
    pub name: Option<String>,
    pub duration_s: f64,
    pub distance_m: Option<f64>,
    pub rpe: Option<f64>,
    pub notes: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct CalendarActivity {
    pub id: ActivityId,
    pub sport: Sport,
    /// The user's own sport, by its key; see `NewActivity::custom_sport`.
    pub custom_sport: Option<String>,
    pub name: String,
    pub duration_s: f64,
    pub distance_m: Option<f64>,
    /// TSS-like load, or session-RPE load for strength.
    pub load: Option<f64>,
    pub is_test: bool,
    pub has_notes: bool,
}

/// Totals for one sport over a day or week.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct SportTotal {
    pub sport: Option<Sport>,
    pub count: u32,
    pub duration_s: f64,
    pub distance_m: f64,
    pub load: f64,
    pub sets: f64,
    pub tonnage_kg: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct CalendarDay {
    pub date: NaiveDate,
    pub activities: Vec<CalendarActivity>,
    pub load: f64,
    pub weight_kg: Option<f64>,
    pub events: Vec<Event>,
    pub note: Option<DayNote>,
    /// Planned workouts, by time.
    pub planned: Vec<PlannedView>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct CalendarWeek {
    pub start: NaiveDate,
    pub by_sport: Vec<SportTotal>,
    pub total: SportTotal,
    pub avg_weight_kg: Option<f64>,
    /// Estimated totals of the week's planned workouts still to do.
    pub planned: SportTotal,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct CalendarView {
    pub days: Vec<CalendarDay>,
    pub weeks: Vec<CalendarWeek>,
}

impl Library {
    pub fn seasons(&self) -> Result<Vec<Season>> {
        Ok(repo::seasons(&self.conn(), self.athlete())?)
    }

    pub fn upsert_season(&self, s: &Season) -> Result<Season> {
        if s.end_date < s.start_date {
            return Err(ServiceError::Invalid(
                "a season must end on or after its start".into(),
            ));
        }
        let id = repo::upsert_season(&self.conn(), self.athlete(), s)?;
        Ok(Season {
            id: Some(id),
            ..s.clone()
        })
    }

    pub fn delete_season(&self, id: i64) -> Result<()> {
        Ok(repo::delete_season(&self.conn(), id)?)
    }

    pub fn events(&self, from: Option<NaiveDate>, to: Option<NaiveDate>) -> Result<Vec<Event>> {
        Ok(repo::events(&self.conn(), self.athlete(), from, to)?)
    }

    pub fn upsert_event(&self, e: &Event) -> Result<Event> {
        let id = repo::upsert_event(&self.conn(), self.athlete(), e)?;
        self.plan_changed();
        Ok(Event {
            id: Some(id),
            ..e.clone()
        })
    }

    pub fn delete_event(&self, id: i64) -> Result<()> {
        repo::delete_event(&self.conn(), id)?;
        self.plan_changed();
        Ok(())
    }

    pub fn day_notes(
        &self,
        from: Option<NaiveDate>,
        to: Option<NaiveDate>,
    ) -> Result<Vec<DayNote>> {
        Ok(repo::day_notes(&self.conn(), self.athlete(), from, to)?)
    }

    /// Saves a day note; an empty note deletes it.
    pub fn upsert_day_note(&self, n: &DayNote) -> Result<()> {
        Ok(repo::upsert_day_note(&self.conn(), self.athlete(), n)?)
    }

    /// Activities matching as in the activity list, and day notes.
    pub fn search(&self, text: &str, limit: u32) -> Result<Vec<SearchHit>> {
        Ok(repo::search(&self.conn(), self.athlete(), text, limit)?)
    }

    /// Creates an activity with no file and computes its metrics.
    pub fn create_manual_activity(&self, m: &ManualActivity) -> Result<ActivityId> {
        if m.duration_s <= 0.0 {
            return Err(ServiceError::Invalid("duration must be positive".into()));
        }
        let local = m.date.and_time(
            m.time
                .unwrap_or(NaiveTime::from_hms_opt(12, 0, 0).expect("valid time")),
        );
        let offset = Local
            .from_local_datetime(&local)
            .earliest()
            .map_or(0, |t| t.offset().fix().local_minus_utc());
        let start_utc = (local - Duration::seconds(offset.into())).and_utc();
        let a = NewActivity {
            athlete_id: self.athlete(),
            start_utc,
            tz_offset_s: offset,
            sport: m.sport,
            sub_sport: m.sub_sport.clone(),
            custom_sport: None,
            name: m
                .name
                .clone()
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| harrier_import::normalise::default_name(m.sport, local.hour())),
            duration_s: m.duration_s,
            moving_s: m.duration_s,
            distance_m: m.distance_m,
            ascent_m: None,
            device: None,
            format: SourceFormat::Manual,
            file_hash: None,
            source_path: None,
            rpe: m.rpe,
            weight_kg: None,
            workout_zone: None,
            workout_code: None,
            keywords: Vec::new(),
            places: Vec::new(),
            notes_md: m.notes.clone(),
            manual: true,
            is_test: false,
            edited_fields: Vec::new(),
        };
        let id = activities::insert(&self.conn(), &a)?;
        let profile = self.profile()?;
        self.compute_metrics(id, &profile)?;
        Ok(id)
    }

    /// Days from `from` to `to` with activities, load, weight, events and
    /// notes, and totals per week starting on `week_start`.
    pub fn calendar(
        &self,
        from: NaiveDate,
        to: NaiveDate,
        week_start: Weekday,
    ) -> Result<CalendarView> {
        let filter = activities::ActivityFilter {
            from: Some(from),
            to: Some(to),
            ..Default::default()
        };
        let mut acts = self.list_activities(&filter)?;
        acts.reverse();
        let conn = self.conn();
        let metric = |key: &str| -> Result<BTreeMap<ActivityId, f64>> {
            Ok(
                metrics::rows(&conn, self.athlete(), key, Some(from), Some(to), &[])?
                    .into_iter()
                    .map(|r| (r.activity_id, r.value))
                    .collect(),
            )
        };
        let (load, rpe_load, sets, tonnage) = (
            metric("load")?,
            metric("session_rpe_load")?,
            metric("working_sets")?,
            metric("tonnage")?,
        );
        drop(conn);
        let weights = self.body_metrics(&["weight".into()], Some(from), Some(to))?;
        let events = self.events(Some(from), Some(to))?;
        let notes = self.day_notes(Some(from), Some(to))?;
        let mut planned = self.planned(from, to)?;

        let mut days: Vec<CalendarDay> = from
            .iter_days()
            .take_while(|d| *d <= to)
            .map(|date| CalendarDay {
                date,
                activities: vec![],
                load: 0.0,
                weight_kg: weights.iter().find(|w| w.date == date).map(|w| w.value),
                events: events.iter().filter(|e| e.date == date).cloned().collect(),
                note: notes.iter().find(|n| n.date == date).cloned(),
                planned: Vec::new(),
            })
            .collect();
        let mut planned_totals: BTreeMap<NaiveDate, SportTotal> = BTreeMap::new();
        for p in planned.drain(..) {
            let Some(day) = days.get_mut((p.planned.date - from).num_days() as usize) else {
                continue;
            };
            if p.planned.status == PlannedStatus::Planned && p.planned.activity_id.is_none() {
                let t = planned_totals
                    .entry(week_of(p.planned.date, week_start))
                    .or_default();
                t.count += 1;
                t.duration_s += p.estimate.duration_s;
                t.distance_m += p.estimate.distance_m;
                t.load += p.estimate.load(LoadModel::Coggan, p.workout.sport);
            }
            day.planned.push(p);
        }
        let mut week_totals: BTreeMap<NaiveDate, BTreeMap<Sport, SportTotal>> = BTreeMap::new();
        for a in &acts {
            let date = a.local_date();
            let Some(day) = days.get_mut((date - from).num_days() as usize) else {
                continue;
            };
            let f = &a.fields;
            let l = if f.sport == Sport::Strength {
                rpe_load.get(&a.id)
            } else {
                load.get(&a.id)
            }
            .copied();
            day.load += l.unwrap_or(0.0);
            day.activities.push(CalendarActivity {
                id: a.id,
                sport: f.sport,
                custom_sport: f.custom_sport.clone(),
                name: f.name.clone(),
                duration_s: f.duration_s,
                distance_m: f.distance_m,
                load: l,
                is_test: f.is_test,
                has_notes: !f.notes_md.trim().is_empty(),
            });
            let t = week_totals
                .entry(week_of(date, week_start))
                .or_default()
                .entry(f.sport)
                .or_default();
            t.sport = Some(f.sport);
            t.count += 1;
            t.duration_s += f.duration_s;
            t.distance_m += f.distance_m.unwrap_or(0.0);
            t.load += l.unwrap_or(0.0);
            t.sets += sets.get(&a.id).copied().unwrap_or(0.0);
            t.tonnage_kg += tonnage.get(&a.id).copied().unwrap_or(0.0);
        }

        let mut weeks = Vec::new();
        let mut start = week_of(from, week_start);
        while start <= to {
            let end = start + Duration::days(6);
            let by_sport: Vec<SportTotal> = week_totals
                .remove(&start)
                .unwrap_or_default()
                .into_values()
                .collect();
            let total = by_sport.iter().fold(SportTotal::default(), |mut acc, t| {
                acc.count += t.count;
                acc.duration_s += t.duration_s;
                acc.distance_m += t.distance_m;
                acc.load += t.load;
                acc.sets += t.sets;
                acc.tonnage_kg += t.tonnage_kg;
                acc
            });
            let wk: Vec<f64> = weights
                .iter()
                .filter(|w| w.date >= start && w.date <= end)
                .map(|w| w.value)
                .collect();
            weeks.push(CalendarWeek {
                start,
                by_sport,
                total,
                planned: planned_totals.remove(&start).unwrap_or_default(),
                avg_weight_kg: (!wk.is_empty()).then(|| wk.iter().sum::<f64>() / wk.len() as f64),
            });
            start = end + Duration::days(1);
        }
        Ok(CalendarView { days, weeks })
    }
}

/// The first day of the week holding `date`.
pub fn week_of(date: NaiveDate, week_start: Weekday) -> NaiveDate {
    let back = (7 + date.weekday().num_days_from_monday() - week_start.num_days_from_monday()) % 7;
    date - Duration::days(back.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use harrier_core::BodyMetric;
    use harrier_core::calendar::{EventKind, Priority};

    fn d(m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2025, m, day).unwrap()
    }

    #[test]
    fn weeks_start_on_the_chosen_day() {
        // 2025-03-05 is a Wednesday.
        assert_eq!(week_of(d(3, 5), Weekday::Mon), d(3, 3));
        assert_eq!(week_of(d(3, 5), Weekday::Sun), d(3, 2));
        assert_eq!(week_of(d(3, 3), Weekday::Mon), d(3, 3));
    }

    #[test]
    fn calendar_collects_days_and_weeks() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let manual = |date, sport, mins: f64, rpe| ManualActivity {
            date,
            time: None,
            sport,
            sub_sport: None,
            name: None,
            duration_s: mins * 60.0,
            distance_m: None,
            rpe: Some(rpe),
            notes: String::new(),
        };
        let lift = lib
            .create_manual_activity(&manual(d(3, 4), Sport::Strength, 50.0, 8.0))
            .unwrap();
        lib.create_manual_activity(&manual(d(3, 6), Sport::Run, 30.0, 5.0))
            .unwrap();
        assert_eq!(lib.activity(lift).unwrap().fields.name, "Afternoon lift");
        lib.upsert_event(&Event {
            id: None,
            date: d(3, 8),
            name: "10k".into(),
            kind: EventKind::Race,
            priority: Some(Priority::A),
            sport: Some(Sport::Run),
            activity_id: None,
            group_id: None,
            notes: String::new(),
        })
        .unwrap();
        lib.upsert_day_note(&DayNote {
            date: d(3, 5),
            text: "Travel day".into(),
            tags: vec!["travel".into()],
        })
        .unwrap();
        for (day, kg) in [(3, 80.0), (5, 79.0)] {
            lib.upsert_body_metric(&BodyMetric {
                id: None,
                date: d(3, day),
                time: None,
                kind: "weight".into(),
                value: kg,
                unit: "kg".into(),
                source: "manual".into(),
            })
            .unwrap();
        }

        let cal = lib.calendar(d(3, 3), d(3, 16), Weekday::Mon).unwrap();
        assert_eq!(cal.days.len(), 14);
        let tue = &cal.days[1];
        assert_eq!(tue.activities[0].id, lift);
        assert_eq!(tue.load, 400.0, "strength load is session RPE");
        assert!(cal.days[2].note.is_some());
        assert_eq!(cal.days[5].events[0].name, "10k");
        assert_eq!(cal.days[0].weight_kg, Some(80.0));
        assert_eq!(cal.weeks.len(), 2);
        let w = &cal.weeks[0];
        assert_eq!(w.total.count, 2);
        assert_eq!(w.total.duration_s, 80.0 * 60.0);
        assert_eq!(w.avg_weight_kg, Some(79.5));
        assert_eq!(cal.weeks[1].total.count, 0);
        assert!(cal.days.iter().all(|d| d.planned.is_empty()));
        lib.place_workout(d(3, 12), None, "builtin:run-easy-45")
            .unwrap();
        let cal = lib.calendar(d(3, 3), d(3, 16), Weekday::Mon).unwrap();
        assert_eq!(cal.days[9].planned.len(), 1);
        assert_eq!(cal.weeks[1].planned.count, 1);
        assert_eq!(cal.weeks[1].planned.duration_s, 45.0 * 60.0);
        assert_eq!(lib.search("travel", 5).unwrap().len(), 1);
    }
}
