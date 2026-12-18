//! Plan templates: phases of weeks with a repeating load pattern, weekly
//! slots of library workouts, and a progression of volume and intensity
//! from one load week to the next. Generating a plan lays its slots out on
//! dates with the scales each week calls for. A plan's weeks run from its
//! start, whatever day that is, so nothing is laid out before it.

use chrono::{Datelike, Duration, NaiveDate, NaiveTime, Weekday};
use serde::{Deserialize, Serialize};
use specta::Type;

/// What a phase is for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PhaseKind {
    #[default]
    Base,
    Build,
    Peak,
    Taper,
    Race,
    Recovery,
    Transition,
}

impl PhaseKind {
    pub const ALL: [PhaseKind; 7] = [
        PhaseKind::Base,
        PhaseKind::Build,
        PhaseKind::Peak,
        PhaseKind::Taper,
        PhaseKind::Race,
        PhaseKind::Recovery,
        PhaseKind::Transition,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            PhaseKind::Base => "base",
            PhaseKind::Build => "build",
            PhaseKind::Peak => "peak",
            PhaseKind::Taper => "taper",
            PhaseKind::Race => "race",
            PhaseKind::Recovery => "recovery",
            PhaseKind::Transition => "transition",
        }
    }
}

/// One workout on one day of every week of a phase.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PlanSlot {
    /// Weekday, 0 (Monday) to 6 (Sunday).
    pub day: u8,
    #[serde(default)]
    pub time: Option<NaiveTime>,
    /// A library workout id.
    pub workout_id: String,
    /// Whether the phase's progression scales it. The week pattern scales
    /// every slot's volume.
    #[serde(default = "yes")]
    pub progress: bool,
    /// The week of its phase's rotation it falls in, from 1; every week
    /// when unset.
    #[serde(default)]
    pub week: Option<u32>,
}

fn yes() -> bool {
    true
}

fn one() -> u32 {
    1
}

/// A run of weeks with one purpose.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PlanPhase {
    pub name: String,
    #[serde(default)]
    pub kind: PhaseKind,
    pub weeks: u32,
    /// Volume factors of the repeating week pattern, such as `[1, 1, 1,
    /// 0.6]` for three load weeks and a recovery week. A week below 1 is a
    /// recovery week and does not progress.
    pub pattern: Vec<f64>,
    /// Volume change per load week, %.
    #[serde(default)]
    pub volume_pct: f64,
    /// Intensity change per load week, %.
    #[serde(default)]
    pub intensity_pct: f64,
    /// Weeks in the rotation of slots, restarting with each phase: with 2,
    /// slots for week 1 and week 2 alternate. 1 repeats every week.
    #[serde(default = "one")]
    pub cycle: u32,
    pub slots: Vec<PlanSlot>,
}

/// A whole plan: phases in order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PlanSpec {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub phases: Vec<PlanPhase>,
}

/// A plan in use: its own copy of a template, laid out from a start.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct TrainingPlan {
    pub id: Option<i64>,
    pub name: String,
    /// The template it was made from.
    #[serde(default)]
    pub template_id: Option<String>,
    pub spec: PlanSpec,
    /// The plan's first day; its weeks run from this day's weekday.
    pub start: NaiveDate,
    /// The event it builds to.
    #[serde(default)]
    pub event_id: Option<i64>,
}

/// A slot laid out on a date.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PlannedSlot {
    pub date: NaiveDate,
    pub time: Option<NaiveTime>,
    pub workout_id: String,
    pub volume_scale: f64,
    pub intensity_scale: f64,
    pub phase: usize,
    /// Week within the phase, from 0.
    pub week: u32,
}

impl PlanPhase {
    /// Whether `slot` falls in week `week` of the phase (from 0).
    pub fn runs_in(&self, slot: &PlanSlot, week: u32) -> bool {
        match slot.week {
            Some(w) if self.cycle > 1 => week % self.cycle + 1 == w,
            _ => true,
        }
    }

    /// Why the phase's rotation cannot be laid out, if it cannot. Without a
    /// rotation, slots' weeks are ignored.
    pub fn rotation_error(&self) -> Option<String> {
        if self.cycle == 0 {
            return Some(format!("{}: a rotation is at least 1 week", self.name));
        }
        self.slots
            .iter()
            .filter(|_| self.cycle > 1)
            .filter_map(|s| s.week)
            .find(|w| *w == 0 || *w > self.cycle)
            .map(|w| {
                format!(
                    "{}: a slot is for week {w} of a {}-week rotation",
                    self.name, self.cycle
                )
            })
    }

    fn factor(&self, week: u32) -> f64 {
        if self.pattern.is_empty() {
            1.0
        } else {
            self.pattern[week as usize % self.pattern.len()]
        }
    }

    /// Load weeks before `week`: how many times the phase has progressed.
    fn progressions(&self, week: u32) -> i32 {
        (0..week).filter(|w| self.factor(*w) >= 1.0).count() as i32
    }

    /// Volume and intensity scales of `slot` in week `week`.
    pub fn scales(&self, slot: &PlanSlot, week: u32) -> (f64, f64) {
        let f = self.factor(week);
        if !slot.progress {
            return (f, 1.0);
        }
        let n = self.progressions(week);
        (
            f * (1.0 + self.volume_pct / 100.0).powi(n),
            (1.0 + self.intensity_pct / 100.0).powi(n),
        )
    }
}

impl PlanSpec {
    pub fn total_weeks(&self) -> u32 {
        self.phases.iter().map(|p| p.weeks).sum()
    }

    /// Every slot on its date. The plan's weeks run from `start`, and each
    /// slot falls on its weekday within each week, so the first workout is
    /// the first slot on or after `start`.
    pub fn generate(&self, start: NaiveDate) -> Vec<PlannedSlot> {
        let mut week_start = start;
        let mut out = Vec::new();
        for (i, phase) in self.phases.iter().enumerate() {
            for week in 0..phase.weeks {
                for slot in phase.slots.iter().filter(|s| phase.runs_in(s, week)) {
                    let (volume_scale, intensity_scale) = phase.scales(slot, week);
                    out.push(PlannedSlot {
                        date: week_start + Duration::days(days_to(week_start, slot.day)),
                        time: slot.time,
                        workout_id: slot.workout_id.clone(),
                        volume_scale,
                        intensity_scale,
                        phase: i,
                        week,
                    });
                }
                week_start += Duration::days(7);
            }
        }
        out.sort_by(|a, b| (a.date, a.time).cmp(&(b.date, b.time)));
        out
    }

    /// Whether week `week` of the plan (from 0) is a recovery week: one of
    /// a recovery phase, or one its phase's pattern lightens.
    pub fn is_recovery_week(&self, week: u32) -> bool {
        let mut first = 0;
        for p in &self.phases {
            if week < first + p.weeks {
                return p.kind == PhaseKind::Recovery || p.factor(week - first) < 1.0;
            }
            first += p.weeks;
        }
        false
    }

    /// The start that makes `end` (an event) the plan's last day.
    pub fn start_for_end(&self, end: NaiveDate) -> NaiveDate {
        end - Duration::days((7 * self.total_weeks() as i64 - 1).max(0))
    }

    /// The plan's last day for a start.
    pub fn end_for_start(&self, start: NaiveDate) -> NaiveDate {
        start + Duration::weeks(self.total_weeks() as i64) - Duration::days(1)
    }

    /// Every library workout the plan uses.
    pub fn workout_ids(&self) -> Vec<&str> {
        let mut ids: Vec<&str> = self
            .phases
            .iter()
            .flat_map(|p| p.slots.iter().map(|s| s.workout_id.as_str()))
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    }
}

/// Days from `from` to the next weekday `day` (0 for Monday), 0 when
/// `from` is one.
fn days_to(from: NaiveDate, day: u8) -> i64 {
    (day.min(6) as i64 - from.weekday().num_days_from_monday() as i64).rem_euclid(7)
}

/// The Monday of `d`'s week.
pub fn monday_of(d: NaiveDate) -> NaiveDate {
    d - Duration::days(d.weekday().num_days_from_monday() as i64)
}

/// Weekday names as slot days use them.
pub const DAYS: [(Weekday, &str); 7] = [
    (Weekday::Mon, "Mon"),
    (Weekday::Tue, "Tue"),
    (Weekday::Wed, "Wed"),
    (Weekday::Thu, "Thu"),
    (Weekday::Fri, "Fri"),
    (Weekday::Sat, "Sat"),
    (Weekday::Sun, "Sun"),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(day: u8, id: &str, progress: bool) -> PlanSlot {
        PlanSlot {
            day,
            time: None,
            workout_id: id.into(),
            progress,
            week: None,
        }
    }

    fn spec() -> PlanSpec {
        PlanSpec {
            name: "t".into(),
            description: String::new(),
            phases: vec![
                PlanPhase {
                    name: "Base".into(),
                    kind: PhaseKind::Base,
                    weeks: 5,
                    pattern: vec![1.0, 1.0, 1.0, 0.6],
                    volume_pct: 10.0,
                    intensity_pct: 2.0,
                    cycle: 1,
                    slots: vec![slot(1, "a", true), slot(5, "b", false)],
                },
                PlanPhase {
                    name: "Taper".into(),
                    kind: PhaseKind::Taper,
                    weeks: 1,
                    pattern: vec![0.5],
                    volume_pct: 0.0,
                    intensity_pct: 0.0,
                    cycle: 1,
                    slots: vec![slot(2, "c", true)],
                },
            ],
        }
    }

    fn d(m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, m, day).unwrap()
    }

    #[test]
    fn load_weeks_progress_and_recovery_weeks_drop() {
        let s = spec();
        let days = s.generate(d(3, 2)); // a Monday
        assert_eq!(days.len(), 5 * 2 + 1);
        assert_eq!(days[0].date, d(3, 3));
        let a: Vec<(f64, f64)> = days
            .iter()
            .filter(|x| x.workout_id == "a")
            .map(|x| (x.volume_scale, x.intensity_scale))
            .collect();
        let close = |x: f64, y: f64| (x - y).abs() < 1e-12;
        assert!(close(a[0].0, 1.0) && close(a[1].0, 1.1) && close(a[2].0, 1.21));
        assert!(
            close(a[3].0, 0.6 * 1.331),
            "recovery week at the reached level"
        );
        assert!(
            close(a[4].0, 1.331) && close(a[4].1, 1.02f64.powi(3)),
            "no progress for the recovery week"
        );
        let b = days
            .iter()
            .find(|x| x.workout_id == "b" && x.week == 3)
            .unwrap();
        assert_eq!((b.volume_scale, b.intensity_scale), (0.6, 1.0));
        let c = days.last().unwrap();
        assert_eq!((c.date, c.phase, c.volume_scale), (d(4, 8), 1, 0.5));
    }

    #[test]
    fn weeks_run_from_any_start_day() {
        let s = spec();
        // A Wednesday: weeks run Wednesday to Tuesday, nothing before it.
        let days = s.generate(d(3, 4));
        assert_eq!(days.len(), 5 * 2 + 1);
        assert!(days.iter().all(|x| x.date >= d(3, 4)));
        assert_eq!((days[0].date, days[0].workout_id.as_str()), (d(3, 7), "b"));
        let first_a = days.iter().find(|x| x.workout_id == "a").unwrap();
        assert_eq!(
            (first_a.date, first_a.week),
            (d(3, 10), 0),
            "Tuesday ends the first week"
        );
        let c = days.last().unwrap();
        assert_eq!((c.date, c.phase, c.week), (d(4, 8), 1, 0));
        assert!(c.date <= s.end_for_start(d(3, 4)));
    }

    #[test]
    fn plans_end_on_their_event() {
        let s = spec();
        // A Thursday: the plan's weeks run Friday to Thursday.
        let start = s.start_for_end(d(4, 9));
        assert_eq!(start, d(2, 27));
        assert_eq!(s.end_for_start(start), d(4, 9));
        assert!(s.generate(start).iter().all(|x| x.date <= d(4, 9)));
        assert_eq!(s.workout_ids(), vec!["a", "b", "c"]);
    }

    #[test]
    fn slots_rotate_within_each_phase() {
        let mut s = spec();
        // Base alternates "a" (week 1) and "x" (week 2); "b" every week.
        s.phases[0].cycle = 2;
        s.phases[0].slots[0].week = Some(1);
        s.phases[0].slots.push(PlanSlot {
            week: Some(2),
            ..slot(3, "x", true)
        });
        // The taper's rotation starts again at its week 1.
        s.phases[1].cycle = 2;
        s.phases[1].slots[0].week = Some(1);
        let days = s.generate(d(3, 2));
        let weeks_of = |id: &str| -> Vec<u32> {
            days.iter()
                .filter(|x| x.workout_id == id)
                .map(|x| x.week)
                .collect()
        };
        assert_eq!(weeks_of("a"), [0, 2, 4]);
        assert_eq!(weeks_of("x"), [1, 3]);
        assert_eq!(weeks_of("b"), [0, 1, 2, 3, 4]);
        assert_eq!(weeks_of("c"), [0]);
        let a = days
            .iter()
            .filter(|x| x.workout_id == "a")
            .collect::<Vec<_>>();
        assert!(
            a[1].volume_scale > 1.1,
            "progression runs through the phase's weeks"
        );

        // A week setting means nothing without a rotation.
        s.phases[0].cycle = 1;
        assert_eq!(
            s.generate(d(3, 2))
                .iter()
                .filter(|x| x.workout_id == "x")
                .count(),
            5
        );
        assert_eq!(s.phases[0].rotation_error(), None);
        s.phases[0].cycle = 2;
        s.phases[0].slots[0].week = Some(3);
        assert!(s.phases[0].rotation_error().unwrap().contains("week 3"));
        s.phases[0].cycle = 0;
        assert!(s.phases[0].rotation_error().is_some());
    }

    #[test]
    fn recovery_weeks_are_the_lightened_ones() {
        let s = spec();
        let light: Vec<u32> = (0..7).filter(|w| s.is_recovery_week(*w)).collect();
        assert_eq!(light, [3, 5], "the pattern's 0.6 week and the taper");
    }
}
