//! One planner for manual and adaptive plans: planned workouts on the
//! calendar are fixed days for the adaptive planner, which plans the rest
//! around them, and its suggestions can be accepted onto the calendar as
//! planned workouts.

use std::collections::BTreeMap;

use chrono::{Duration, NaiveDate};
use harrier_core::{Sport, ThresholdKind, ZoneRef};
use harrier_model::library::{
    IntervalBlock, LoadLevel, SessionTemplate, SystemTags, TemplateContents,
};
use harrier_model::plan::PlannedDay;
use harrier_store::planner as planner_repo;
use harrier_workout::{
    PlannedSource, PlannedStatus, PlannedWorkout, StepIntensity, StepLength, StepTarget,
    TargetKind, ValueRange, Workout, WorkoutBlock, WorkoutItem, WorkoutStep,
};

use crate::planned::PlannedView;
use crate::{Library, Result};

/// Prefix of the adaptive planner's template ids that stand for planned
/// workouts.
pub const PLANNED_PREFIX: &str = "planned:";

fn level(v: f64, medium: f64, high: f64) -> LoadLevel {
    if v >= high {
        LoadLevel::High
    } else if v >= medium {
        LoadLevel::Medium
    } else if v > 0.0 {
        LoadLevel::Low
    } else {
        LoadLevel::None
    }
}

/// One day's planned workouts (at least one) as a session template the
/// adaptive planner can fix the day to.
pub fn template_for_day(views: &[&PlannedView]) -> SessionTemplate {
    let first = views[0];
    let sport = first.workout.sport;
    let minutes: f64 = views.iter().map(|v| v.estimate.duration_s / 60.0).sum();
    let tss: f64 = views.iter().map(|v| v.estimate.tss).sum();
    let srpe: f64 = views.iter().map(|v| v.estimate.session_rpe_load).sum();
    let hours = (minutes / 60.0).max(1.0 / 60.0);
    let intensity = (tss / (hours * 100.0)).sqrt();
    let strength = views.iter().any(|v| v.workout.sport == Sport::Strength);
    let legs = matches!(
        sport,
        Sport::Bike | Sport::Run | Sport::Walk | Sport::Hike | Sport::Ski | Sport::Row
    );
    let tags = SystemTags {
        aerobic: level(tss, 40.0, 90.0),
        legs: if strength {
            LoadLevel::Medium
        } else if legs {
            level(intensity, 0.65, 0.85)
        } else {
            LoadLevel::Low
        },
        upper_body: if strength || matches!(sport, Sport::Row | Sport::Ski | Sport::Swim) {
            LoadLevel::Medium
        } else {
            LoadLevel::None
        },
        body_areas: Vec::new(),
    };
    let contents = match sport {
        Sport::Strength => TemplateContents::Strength {
            exercises: Vec::new(),
        },
        Sport::Bike | Sport::Run => TemplateContents::Endurance {
            intervals: vec![IntervalBlock {
                label: "planned".into(),
                reps: 1,
                work_min: minutes,
                rest_min: 0.0,
                pct_cp_low: intensity * 100.0,
                pct_cp_high: intensity * 100.0,
            }],
        },
        _ => TemplateContents::Endurance {
            intervals: Vec::new(),
        },
    };
    let names: Vec<&str> = views.iter().map(|v| v.workout.name.as_str()).collect();
    SessionTemplate {
        id: format!(
            "{PLANNED_PREFIX}{}",
            views
                .iter()
                .map(|v| v.planned.id.unwrap_or_default().to_string())
                .collect::<Vec<_>>()
                .join("+")
        ),
        name: names.join(" + "),
        sport: Some(sport),
        tags,
        length_min: minutes.round() as u32,
        is_key: intensity >= 0.85,
        test_of: None,
        contents,
        enabled: true,
        expected_rpe: if minutes > 0.0 { srpe / minutes } else { 0.0 },
        intensity_factor: intensity,
    }
}

fn step(
    label: Option<&str>,
    length: StepLength,
    intensity: StepIntensity,
    target: Option<StepTarget>,
) -> WorkoutItem {
    WorkoutItem::Step(WorkoutStep {
        label: label.map(str::to_string),
        length,
        intensity,
        target,
        cadence: None,
        note: None,
    })
}

fn pct_cp(low: f64, high: f64) -> Option<StepTarget> {
    Some(StepTarget {
        kind: TargetKind::Percent {
            of: ZoneRef::Threshold(ThresholdKind::Cp),
        },
        range: ValueRange { low, high },
        ramp: false,
    })
}

fn rpe(v: f64) -> Option<StepTarget> {
    Some(StepTarget {
        kind: TargetKind::Rpe,
        range: ValueRange::single((v * 2.0).round() / 2.0),
        ramp: false,
    })
}

/// An adaptive planner template as a workout to put on the calendar.
/// `None` for rest.
pub fn workout_from_template(t: &SessionTemplate) -> Option<Workout> {
    let sport = t.sport?;
    let minutes = |m: f64| StepLength::Time {
        seconds: (m * 60.0).round(),
    };
    let items = match &t.contents {
        TemplateContents::Rest => return None,
        TemplateContents::Endurance { intervals } if !intervals.is_empty() => {
            let used: f64 = intervals
                .iter()
                .map(|b| b.reps as f64 * (b.work_min + b.rest_min))
                .sum();
            let spare = (t.length_min as f64 - used).max(0.0);
            let mut items = Vec::new();
            if spare >= 2.0 {
                items.push(step(
                    Some("Warm up"),
                    minutes(spare / 2.0),
                    StepIntensity::Warmup,
                    pct_cp(50.0, 65.0),
                ));
            }
            for b in intervals {
                let mut inner = vec![step(
                    None,
                    minutes(b.work_min),
                    StepIntensity::Active,
                    pct_cp(b.pct_cp_low, b.pct_cp_high),
                )];
                if b.rest_min > 0.0 {
                    inner.push(step(
                        Some("Recover"),
                        minutes(b.rest_min),
                        StepIntensity::Recovery,
                        pct_cp(45.0, 55.0),
                    ));
                }
                items.push(WorkoutItem::Block(WorkoutBlock {
                    label: Some(b.label.clone()).filter(|l| !l.is_empty()),
                    repeat: b.reps.max(1),
                    items: inner,
                }));
            }
            if spare >= 2.0 {
                items.push(step(
                    Some("Cool down"),
                    minutes(spare / 2.0),
                    StepIntensity::Cooldown,
                    pct_cp(45.0, 55.0),
                ));
            }
            items
        }
        TemplateContents::Strength { exercises } if !exercises.is_empty() => exercises
            .iter()
            .map(|e| {
                WorkoutItem::Block(WorkoutBlock {
                    label: Some(e.exercise.clone()),
                    repeat: e.sets.max(1),
                    items: vec![
                        step(
                            Some(&e.exercise),
                            StepLength::Reps {
                                reps: e.reps.max(1),
                            },
                            StepIntensity::Active,
                            rpe(e.target_rpe),
                        ),
                        step(Some("Rest"), minutes(2.0), StepIntensity::Rest, None),
                    ],
                })
            })
            .collect(),
        _ => vec![step(
            None,
            minutes(t.length_min as f64),
            StepIntensity::Active,
            rpe(t.expected_rpe.max(1.0)),
        )],
    };
    Some(Workout {
        name: t.name.clone(),
        sport,
        sub_sport: None,
        description: "Suggested by the adaptive planner.".into(),
        pool_length_m: (sport == Sport::Swim).then_some(25.0),
        items,
    })
}

impl Library {
    /// Planned workouts still to do in the `days` from `start`, one session
    /// template per day, for the adaptive planner to keep fixed.
    pub(crate) fn planned_pins(
        &self,
        start: NaiveDate,
        days: usize,
    ) -> Result<Vec<(NaiveDate, SessionTemplate)>> {
        let end = start + Duration::days(days.saturating_sub(1) as i64);
        let views = self.planned(start, end)?;
        let mut by_day: BTreeMap<NaiveDate, Vec<&PlannedView>> = BTreeMap::new();
        for v in &views {
            if v.planned.status == PlannedStatus::Planned && v.planned.activity_id.is_none() {
                by_day.entry(v.planned.date).or_default().push(v);
            }
        }
        Ok(by_day
            .into_iter()
            .map(|(date, vs)| (date, template_for_day(&vs)))
            .collect())
    }

    /// Puts the latest adaptive plan's suggestions dated `from` to `to` on
    /// the calendar as planned workouts, skipping rest days and days that
    /// already have planned workouts.
    pub fn accept_suggestions(&self, from: NaiveDate, to: NaiveDate) -> Result<Vec<PlannedView>> {
        let Some(run) = planner_repo::latest_plan_run(&self.conn(), self.athlete())? else {
            return Ok(Vec::new());
        };
        let templates = self.templates_list()?;
        let taken: Vec<NaiveDate> = self
            .planned(from, to)?
            .iter()
            .map(|v| v.planned.date)
            .collect();
        let mut out = Vec::new();
        for day in run.days.iter().filter(|d| d.date >= from && d.date <= to) {
            if taken.contains(&day.date) || day.template_id.starts_with(PLANNED_PREFIX) {
                continue;
            }
            for p in suggestions(day, &templates) {
                out.push(self.save_planned(&p)?);
            }
        }
        Ok(out)
    }

    /// What the latest adaptive plan has on `date` as workouts: the planned
    /// workouts a fixed day stands for, or its suggested sessions as
    /// unsaved planned workouts. A planned workout the planner also
    /// suggests on another day comes as an unsaved copy on that day. Empty
    /// on a rest day or one it does not plan.
    pub fn plan_day_workouts(&self, date: NaiveDate) -> Result<Vec<PlannedView>> {
        let Some(run) = planner_repo::latest_plan_run(&self.conn(), self.athlete())? else {
            return Ok(Vec::new());
        };
        let Some(day) = run.days.iter().find(|d| d.date == date) else {
            return Ok(Vec::new());
        };
        if let Some(ids) = day.template_id.strip_prefix(PLANNED_PREFIX) {
            let ids: Vec<i64> = ids.split('+').filter_map(|s| s.parse().ok()).collect();
            let (first, last) = (run.days[0].date, run.days[run.days.len() - 1].date);
            return Ok(self
                .planned(first, last)?
                .into_iter()
                .filter(|v| v.planned.id.is_some_and(|id| ids.contains(&id)))
                .map(|v| {
                    if v.planned.date == date {
                        v
                    } else {
                        suggested_copy(v, date)
                    }
                })
                .collect());
        }
        self.planned_views(suggestions(day, &self.templates_list()?))
    }
}

/// Planned workout `v` as the planner suggests it again on `date`.
fn suggested_copy(v: PlannedView, date: NaiveDate) -> PlannedView {
    PlannedView {
        planned: PlannedWorkout {
            id: None,
            date,
            status: PlannedStatus::Planned,
            activity_id: None,
            source: PlannedSource::Solver,
            plan_id: None,
            ..v.planned
        },
        compliance: None,
        ..v
    }
}

/// A plan day's suggested sessions (its template, then any second one) as
/// planned workouts of their own, not yet saved. Rest suggests none.
fn suggestions(day: &PlannedDay, templates: &[SessionTemplate]) -> Vec<PlannedWorkout> {
    std::iter::once(&day.template_id)
        .chain(day.secondary_template_id.as_ref())
        .filter_map(|id| templates.iter().find(|t| &t.id == id))
        .filter_map(workout_from_template)
        .map(|w| {
            let mut p = PlannedWorkout::own(day.date, w);
            p.source = PlannedSource::Solver;
            p
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use harrier_model::library::default_templates;
    use harrier_workout::parse_steps;

    #[test]
    fn templates_become_workouts_of_the_same_length() {
        let lib_dir = tempfile::tempdir().unwrap();
        let lib = Library::open(lib_dir.path()).unwrap();
        let profile = lib.profile().unwrap();
        for t in default_templates() {
            let Some(w) = workout_from_template(&t) else {
                assert!(t.is_rest());
                continue;
            };
            let e = harrier_workout::Context::new(
                &profile,
                w.sport,
                NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            )
            .estimate(&w);
            if t.sport != Some(Sport::Strength) {
                assert!(
                    (e.duration_s / 60.0 - t.length_min as f64).abs() <= 2.0,
                    "{}: {} min vs {}",
                    t.id,
                    e.duration_s / 60.0,
                    t.length_min
                );
            }
        }
    }

    #[test]
    fn planned_days_pin_the_adaptive_planner() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        lib.upsert_threshold(&harrier_core::Threshold {
            id: None,
            sport: Some(Sport::Bike),
            sub_sport: None,
            kind: ThresholdKind::Ftp,
            value: 250.0,
            valid_from: NaiveDate::from_ymd_opt(2020, 1, 1).unwrap(),
            source: "manual".into(),
        })
        .unwrap();
        let start = chrono::Local::now().date_naive() + Duration::days(1);
        let w = Workout {
            name: "Long hard ride".into(),
            sport: Sport::Bike,
            sub_sport: None,
            description: String::new(),
            pool_length_m: None,
            items: parse_steps("- 2h 90%", Sport::Bike).unwrap(),
        };
        let placed = lib
            .place_own_workout(start + Duration::days(2), None, &w)
            .unwrap();
        let pins = lib.planned_pins(start, 14).unwrap();
        assert_eq!(pins.len(), 1);
        let (date, t) = &pins[0];
        assert_eq!(*date, start + Duration::days(2));
        assert_eq!(t.id, format!("planned:{}", placed.planned.id.unwrap()));
        assert_eq!(t.length_min, 120);
        assert!(t.is_key);

        let run = lib.plan_solve(start, Some(7), vec![]).unwrap();
        let day = run.days.iter().find(|d| d.date == *date).unwrap();
        assert_eq!(day.template_id, t.id, "the solver kept the planned day");
        assert!(day.pinned);

        // A day's workouts: the planned one for the fixed day, else what
        // the planner suggests, unsaved.
        let fixed = lib.plan_day_workouts(*date).unwrap();
        assert_eq!(fixed.len(), 1);
        assert_eq!(fixed[0].planned.id, placed.planned.id);
        for d in run.days.iter().filter(|d| d.date != *date) {
            let views = lib.plan_day_workouts(d.date).unwrap();
            assert_eq!(
                views.is_empty(),
                d.template_id == "rest",
                "{}",
                d.template_id
            );
            assert!(views.iter().all(|v| v.planned.id.is_none()
                && v.planned.date == d.date
                && v.planned.source == PlannedSource::Solver
                && !v.workout.items.is_empty()));
        }
        assert!(
            lib.plan_day_workouts(start + Duration::days(60))
                .unwrap()
                .is_empty()
        );

        let accepted = lib
            .accept_suggestions(start, start + Duration::days(6))
            .unwrap();
        assert!(
            accepted
                .iter()
                .all(|v| v.planned.source == PlannedSource::Solver)
        );
        assert!(
            accepted.iter().all(|v| v.planned.date != *date),
            "the planned day stays as it was"
        );
        let again = lib
            .accept_suggestions(start, start + Duration::days(6))
            .unwrap();
        assert!(again.is_empty(), "accepted days are taken");
    }
}
