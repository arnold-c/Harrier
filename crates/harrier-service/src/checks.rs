//! Checks on the plan ahead, and what to do about missed sessions.
//!
//! Checks look at planned workouts and the PMC carried through them:
//! fitness rising faster than a safe ramp, weekly load jumping, hard days
//! back to back, monotonous weeks (Foster), weeks short of their easy
//! share, days beyond availability, and form on event days.

use std::collections::BTreeMap;

use chrono::{Datelike, Duration, Local, NaiveDate};
use harrier_core::calendar::Priority;
use harrier_metrics::pmc::{Lens, PmcConstants};
use harrier_workout::{Context, PlannedStatus, PlannedWorkout};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::planned::PlannedView;
use crate::{Library, Result, ServiceError};

/// Fitness gain per week above which a ramp is flagged.
pub const CTL_RAMP_PER_WEEK: f64 = 8.0;
/// A planned workout at or above this intensity factor is a hard day.
pub const HARD_IF: f64 = 0.85;
/// Foster's monotony (mean ÷ SD of daily load) above which a week is flagged.
pub const MONOTONY: f64 = 2.0;
/// The share of a week's planned time below which it is short of easy work.
pub const EASY_SHARE: f64 = 0.7;
/// Steps up to this intensity factor count as easy.
pub const EASY_IF: f64 = 0.75;
/// Form on an A or B event day outside this range is flagged.
pub const RACE_FORM: (f64, f64) = (-10.0, 25.0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum CheckKind {
    Ramp,
    LoadJump,
    HardDays,
    Monotony,
    EasyShare,
    Availability,
    RaceForm,
    RaceRecovery,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Info,
    Warning,
}

/// One finding about the plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PlanCheck {
    /// The day, or the first day of the week, it is about.
    pub date: NaiveDate,
    pub kind: CheckKind,
    pub severity: Severity,
    pub message: String,
}

/// What to do with a missed planned workout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum Reschedule {
    /// Mark it skipped.
    Skip,
    /// Move it to the first day from today with nothing planned that
    /// availability allows.
    NextFreeDay,
    /// Move it and every later workout of its plan (or every later planned
    /// workout, without a plan) still to do by `days`, from today on.
    Shift { days: i64 },
}

fn today() -> NaiveDate {
    Local::now().date_naive()
}

fn check(date: NaiveDate, kind: CheckKind, severity: Severity, message: String) -> PlanCheck {
    PlanCheck {
        date,
        kind,
        severity,
        message,
    }
}

fn is_missed(p: &PlannedWorkout, today: NaiveDate) -> bool {
    p.date < today && p.activity_id.is_none() && p.status == PlannedStatus::Planned
}

fn monday(d: NaiveDate) -> NaiveDate {
    d - Duration::days(d.weekday().num_days_from_monday() as i64)
}

impl Library {
    /// Findings about the plan from today to `to`, in date order.
    pub fn plan_checks(&self, to: NaiveDate) -> Result<Vec<PlanCheck>> {
        let today = today();
        let lens = Lens::builtin("combined", 1.0).expect("built-in lens");
        let pmc = self.pmc_with_plan(
            &lens,
            today - Duration::days(14),
            to,
            PmcConstants::default(),
            today,
        )?;
        let planned: Vec<PlannedView> = self
            .planned(today, to)?
            .into_iter()
            .filter(|v| {
                v.planned.activity_id.is_none() && v.planned.status == PlannedStatus::Planned
            })
            .collect();
        let mut out = Vec::new();
        self.check_ramp(&pmc, today, &mut out);
        self.check_load_jumps(&pmc, today, &mut out)?;
        check_hard_days(&planned, &mut out);
        check_monotony(&pmc, today, &mut out);
        self.check_easy_share(&planned, &mut out)?;
        self.check_availability(&planned, &mut out)?;
        self.check_race_form(&pmc, today, to, &mut out)?;
        self.check_race_recovery(&planned, today, to, &mut out)?;
        out.sort_by_key(|c| c.date);
        Ok(out)
    }

    fn check_ramp(
        &self,
        pmc: &[harrier_metrics::pmc::PmcPoint],
        today: NaiveDate,
        out: &mut Vec<PlanCheck>,
    ) {
        let by_date: BTreeMap<NaiveDate, f64> = pmc.iter().map(|p| (p.date, p.ctl)).collect();
        let mut week = monday(today);
        while let Some(end) = by_date.get(&(week + Duration::days(6))) {
            if let Some(start) = by_date.get(&(week - Duration::days(1))) {
                let gain = end - start;
                if gain > CTL_RAMP_PER_WEEK {
                    out.push(check(
                        week,
                        CheckKind::Ramp,
                        Severity::Warning,
                        format!("Fitness rises {gain:.1} this week (more than {CTL_RAMP_PER_WEEK} a week risks overreaching)."),
                    ));
                }
            }
            week += Duration::days(7);
        }
    }

    fn check_load_jumps(
        &self,
        pmc: &[harrier_metrics::pmc::PmcPoint],
        today: NaiveDate,
        out: &mut Vec<PlanCheck>,
    ) -> Result<()> {
        let limit = self.planner_settings()?.max_ramp_pct;
        let mut weekly: BTreeMap<NaiveDate, (f64, u32)> = BTreeMap::new();
        for p in pmc {
            let e = weekly.entry(monday(p.date)).or_default();
            e.0 += p.load;
            e.1 += 1;
        }
        let weeks: Vec<(NaiveDate, f64)> = weekly
            .into_iter()
            .filter(|(_, (_, days))| *days == 7)
            .map(|(w, (load, _))| (w, load))
            .collect();
        for pair in weeks.windows(2) {
            let ((_, before), (week, load)) = (pair[0], pair[1]);
            if week + Duration::days(6) >= today && before > 50.0 && load > before * limit {
                out.push(check(
                    week,
                    CheckKind::LoadJump,
                    Severity::Warning,
                    format!(
                        "Weekly load rises {:.0} % on the week before (limit {:.0} % in planner settings).",
                        (load / before - 1.0) * 100.0,
                        (limit - 1.0) * 100.0
                    ),
                ));
            }
        }
        Ok(())
    }

    fn check_easy_share(&self, planned: &[PlannedView], out: &mut Vec<PlanCheck>) -> Result<()> {
        let profile = self.profile()?;
        let mut weeks: BTreeMap<NaiveDate, (f64, f64)> = BTreeMap::new();
        for v in planned
            .iter()
            .filter(|v| v.workout.sport != harrier_core::Sport::Strength)
        {
            let (_, steps) =
                Context::new(&profile, v.workout.sport, v.planned.date).preview(&v.workout);
            let w = weeks.entry(monday(v.planned.date)).or_default();
            for s in steps {
                w.1 += s.duration_s;
                if 0.5 * (s.if_start + s.if_end) <= EASY_IF {
                    w.0 += s.duration_s;
                }
            }
        }
        for (week, (easy, total)) in weeks {
            if total >= 3.0 * 3600.0 && easy / total < EASY_SHARE {
                out.push(check(
                    week,
                    CheckKind::EasyShare,
                    Severity::Info,
                    format!(
                        "Only {:.0} % of the week's planned time is easy (aim for about 80 %).",
                        easy / total * 100.0
                    ),
                ));
            }
        }
        Ok(())
    }

    fn check_availability(&self, planned: &[PlannedView], out: &mut Vec<PlanCheck>) -> Result<()> {
        let avail = self.availability_get()?;
        let mut days: BTreeMap<NaiveDate, f64> = BTreeMap::new();
        for v in planned {
            *days.entry(v.planned.date).or_default() += v.estimate.duration_s;
        }
        for (date, seconds) in days {
            let (available, max_minutes) = match avail.overrides.iter().find(|o| o.date == date) {
                Some(o) => (o.available, o.max_minutes),
                None => avail
                    .days
                    .iter()
                    .find(|d| d.weekday == date.weekday())
                    .map_or((true, u32::MAX), |d| (d.available, d.max_minutes)),
            };
            let minutes = seconds / 60.0;
            if !available {
                out.push(check(
                    date,
                    CheckKind::Availability,
                    Severity::Warning,
                    "A workout is planned on a day marked unavailable.".into(),
                ));
            } else if minutes > max_minutes as f64 + 5.0 {
                out.push(check(
                    date,
                    CheckKind::Availability,
                    Severity::Warning,
                    format!("{minutes:.0} min planned; {max_minutes} min available."),
                ));
            }
        }
        Ok(())
    }

    fn check_race_form(
        &self,
        pmc: &[harrier_metrics::pmc::PmcPoint],
        today: NaiveDate,
        to: NaiveDate,
        out: &mut Vec<PlanCheck>,
    ) -> Result<()> {
        for e in self.events(Some(today), Some(to))? {
            if !matches!(e.priority, Some(Priority::A | Priority::B)) {
                continue;
            }
            let Some(p) = pmc.iter().find(|p| p.date == e.date) else {
                continue;
            };
            let (low, high) = RACE_FORM;
            if p.tsb < low {
                out.push(check(
                    e.date,
                    CheckKind::RaceForm,
                    Severity::Warning,
                    format!(
                        "Form on {} is projected at {:.0}; a taper would freshen you up.",
                        e.name, p.tsb
                    ),
                ));
            } else if p.tsb > high {
                out.push(check(
                    e.date,
                    CheckKind::RaceForm,
                    Severity::Info,
                    format!(
                        "Form on {} is projected at {:.0}; you may lose some fitness by then.",
                        e.name, p.tsb
                    ),
                ));
            }
        }
        Ok(())
    }

    fn check_race_recovery(
        &self,
        planned: &[PlannedView],
        today: NaiveDate,
        to: NaiveDate,
        out: &mut Vec<PlanCheck>,
    ) -> Result<()> {
        for e in self.events(Some(today - Duration::days(2)), Some(to))? {
            if !matches!(e.priority, Some(Priority::A | Priority::B)) {
                continue;
            }
            for v in planned {
                let after = (v.planned.date - e.date).num_days();
                if (1..=2).contains(&after)
                    && v.estimate.intensity_factor >= HARD_IF
                    && v.estimate.duration_s >= 1800.0
                {
                    out.push(check(
                        v.planned.date,
                        CheckKind::RaceRecovery,
                        Severity::Warning,
                        format!(
                            "{} is hard so soon after {}; recover first.",
                            v.workout.name, e.name
                        ),
                    ));
                }
            }
        }
        Ok(())
    }

    /// Planned workouts before today that nothing did and that were not
    /// skipped, from `from` on.
    pub fn missed_planned(&self, from: NaiveDate) -> Result<Vec<PlannedView>> {
        let today = today();
        if from >= today {
            return Ok(Vec::new());
        }
        Ok(self
            .planned(from, today - Duration::days(1))?
            .into_iter()
            .filter(|v| is_missed(&v.planned, today))
            .collect())
    }

    /// Skips, moves or shifts planned workout `id` and returns what moved.
    pub fn reschedule_planned(&self, id: i64, how: Reschedule) -> Result<Vec<PlannedView>> {
        let today = today();
        let p = harrier_store::planned::get(&self.conn(), self.athlete(), id)?
            .ok_or_else(|| ServiceError::Invalid(format!("no planned workout {id}")))?;
        match how {
            Reschedule::Skip => {
                let mut p = p;
                p.status = PlannedStatus::Skipped;
                Ok(vec![self.update_planned(&p)?])
            }
            Reschedule::NextFreeDay => {
                let date = self.next_free_day(today)?;
                Ok(vec![self.update_planned(&PlannedWorkout { date, ..p })?])
            }
            Reschedule::Shift { days } => {
                let from = p.date.min(today);
                let mut moved = Vec::new();
                let rows =
                    harrier_store::planned::list(&self.conn(), self.athlete(), Some(from), None)?;
                for q in rows {
                    let same_plan = q.plan_id == p.plan_id;
                    let to_do = q.activity_id.is_none() && q.status == PlannedStatus::Planned;
                    let in_scope = q.id == p.id || (q.date >= today && same_plan);
                    if to_do && in_scope {
                        let base = if q.id == p.id {
                            today.max(q.date)
                        } else {
                            q.date
                        };
                        moved.push(self.update_planned(&PlannedWorkout {
                            date: base + Duration::days(days),
                            ..q
                        })?);
                    }
                }
                Ok(moved)
            }
        }
    }

    /// The first day from `from` with nothing planned that availability
    /// allows, within eight weeks (else `from`).
    fn next_free_day(&self, from: NaiveDate) -> Result<NaiveDate> {
        let avail = self.availability_get()?;
        let taken: Vec<NaiveDate> = self
            .planned(from, from + Duration::weeks(8))?
            .into_iter()
            .map(|v| v.planned.date)
            .collect();
        Ok(from
            .iter_days()
            .take(56)
            .find(|d| {
                let open = match avail.overrides.iter().find(|o| o.date == *d) {
                    Some(o) => o.available,
                    None => avail
                        .days
                        .iter()
                        .find(|a| a.weekday == d.weekday())
                        .is_none_or(|a| a.available),
                };
                open && !taken.contains(d)
            })
            .unwrap_or(from))
    }
}

fn check_hard_days(planned: &[PlannedView], out: &mut Vec<PlanCheck>) {
    let hard: Vec<NaiveDate> = {
        let mut d: Vec<NaiveDate> = planned
            .iter()
            .filter(|v| v.estimate.intensity_factor >= HARD_IF && v.estimate.duration_s >= 1800.0)
            .map(|v| v.planned.date)
            .collect();
        d.sort();
        d.dedup();
        d
    };
    for pair in hard.windows(2) {
        if pair[1] - pair[0] == Duration::days(1) {
            out.push(check(
                pair[1],
                CheckKind::HardDays,
                Severity::Warning,
                format!(
                    "Hard sessions on {} and {} back to back.",
                    pair[0].format("%a %-d %b"),
                    pair[1].format("%a %-d %b")
                ),
            ));
        }
    }
}

fn check_monotony(
    pmc: &[harrier_metrics::pmc::PmcPoint],
    today: NaiveDate,
    out: &mut Vec<PlanCheck>,
) {
    let mut weeks: BTreeMap<NaiveDate, Vec<f64>> = BTreeMap::new();
    for p in pmc.iter().filter(|p| p.date >= monday(today)) {
        weeks.entry(monday(p.date)).or_default().push(p.load);
    }
    for (week, loads) in weeks.into_iter().filter(|(_, l)| l.len() == 7) {
        let mean = loads.iter().sum::<f64>() / 7.0;
        let sd = (loads.iter().map(|l| (l - mean).powi(2)).sum::<f64>() / 7.0).sqrt();
        // Identical days have no spread: as monotonous as a week can be.
        let monotony = if sd > 1e-9 { mean / sd } else { f64::INFINITY };
        if mean > 20.0 && monotony > MONOTONY {
            let shown = monotony.min(10.0);
            out.push(check(
                week,
                CheckKind::Monotony,
                Severity::Info,
                format!(
                    "A monotonous week (monotony {shown:.1}{}, strain {:.0}): vary hard and easy days.",
                    if monotony > 10.0 { "+" } else { "" },
                    mean * 7.0 * shown
                ),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use harrier_core::calendar::{Event, EventKind};
    use harrier_core::{Sport, Threshold, ThresholdKind};
    use harrier_workout::{Workout, parse_steps};

    fn lib() -> (tempfile::TempDir, Library) {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        lib.upsert_threshold(&Threshold {
            id: None,
            sport: Some(Sport::Bike),
            sub_sport: None,
            kind: ThresholdKind::Ftp,
            value: 250.0,
            valid_from: NaiveDate::from_ymd_opt(2020, 1, 1).unwrap(),
            source: "manual".into(),
        })
        .unwrap();
        (dir, lib)
    }

    fn ride(text: &str) -> Workout {
        Workout {
            name: "ride".into(),
            sport: Sport::Bike,
            sub_sport: None,
            description: String::new(),
            pool_length_m: None,
            items: parse_steps(text, Sport::Bike).unwrap(),
        }
    }

    #[test]
    fn flags_hard_days_ramps_and_race_form() {
        let (_dir, lib) = lib();
        let t = today() + Duration::days(1);
        let hard = ride("- 1h 95%");
        for i in 0..14 {
            lib.place_own_workout(t + Duration::days(i), None, &hard)
                .unwrap();
        }
        lib.upsert_event(&Event {
            id: None,
            date: t + Duration::days(13),
            name: "Crit".into(),
            kind: EventKind::Race,
            priority: Some(Priority::A),
            sport: Some(Sport::Bike),
            activity_id: None,
            group_id: None,
            notes: String::new(),
        })
        .unwrap();
        let checks = lib.plan_checks(t + Duration::days(20)).unwrap();
        let has = |k: CheckKind| checks.iter().any(|c| c.kind == k);
        assert!(has(CheckKind::HardDays));
        assert!(has(CheckKind::Ramp));
        assert!(has(CheckKind::RaceForm));
        assert!(has(CheckKind::Monotony));
        assert!(has(CheckKind::EasyShare));
        assert!(
            !has(CheckKind::Availability),
            "an hour fits every default day"
        );
    }

    #[test]
    fn flags_days_beyond_availability() {
        let (_dir, lib) = lib();
        let t = today() + Duration::days(1);
        let friday = t + Duration::days((4 + 7 - t.weekday().num_days_from_monday() as i64) % 7);
        lib.place_own_workout(friday, None, &ride("- 2h Z2"))
            .unwrap();
        let checks = lib.plan_checks(friday).unwrap();
        let c = checks
            .iter()
            .find(|c| c.kind == CheckKind::Availability)
            .unwrap();
        assert_eq!(c.date, friday);
        assert!(c.message.contains("60 min available"), "{}", c.message);
    }

    #[test]
    fn missed_sessions_skip_move_or_shift() {
        let (_dir, lib) = lib();
        let t = today();
        let easy = ride("- 1h Z2");
        let missed = lib
            .place_own_workout(t - Duration::days(2), None, &easy)
            .unwrap();
        let next = lib.place_own_workout(t, None, &easy).unwrap();
        assert_eq!(lib.missed_planned(t - Duration::days(7)).unwrap().len(), 1);

        let moved = lib
            .reschedule_planned(missed.planned.id.unwrap(), Reschedule::NextFreeDay)
            .unwrap();
        assert!(moved[0].planned.date > t, "today is taken");
        assert!(
            lib.missed_planned(t - Duration::days(7))
                .unwrap()
                .is_empty()
        );

        let shifted = lib
            .reschedule_planned(next.planned.id.unwrap(), Reschedule::Shift { days: 2 })
            .unwrap();
        assert!(shifted.iter().any(|v| v.planned.id == next.planned.id && v.planned.date == t + Duration::days(2)));

        let skipped = lib
            .reschedule_planned(next.planned.id.unwrap(), Reschedule::Skip)
            .unwrap();
        assert_eq!(skipped[0].planned.status, PlannedStatus::Skipped);
    }
}
