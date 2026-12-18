//! Exporting plans: FIT workout files for devices, and a plan's strength
//! sessions as a programme for openGym or Liftosaur.

use std::path::{Path, PathBuf};

use chrono::{Datelike, Duration, Local, NaiveDate, Utc};
use harrier_core::Sport;
use harrier_core::routine::{Programme, ProgrammeWeek, Session};
use harrier_import::opengym::catalogue::Catalogue;
use harrier_import::{ExportFile, liftosaur, opengym};
use harrier_workout::{Context, PlannedStatus, Workout, fit, lifts};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{Library, Result, ServiceError};

/// A gym app a plan's strength sessions can be exported to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum LiftingApp {
    /// A plan file for Plan → share → "Import a plan file".
    Opengym,
    /// A program file for Settings → "Import program from JSON file".
    Liftosaur,
}

/// What a lifting export wrote.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct LiftingExport {
    pub path: String,
    pub weeks: u32,
    pub sessions: u32,
    /// What the app could not take as Harrier planned it.
    pub notes: Vec<String>,
}

fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    std::fs::write(path, bytes).map_err(|e| ServiceError::Io(path.display().to_string(), e))
}

impl Library {
    /// Writes `w` as a FIT workout file at `path`, its targets resolved
    /// with the thresholds in effect on `date`.
    pub fn export_workout_fit(&self, w: &Workout, date: NaiveDate, path: &Path) -> Result<()> {
        let profile = self.profile()?;
        let bytes = fit::encode(w, &Context::new(&profile, w.sport, date), Utc::now());
        write(path, &bytes)
    }

    /// Writes every planned workout still to do from `from` to `to` as a
    /// FIT file in `folder`, named by date and workout. Returns the paths.
    pub fn export_planned_fit(
        &self,
        from: NaiveDate,
        to: NaiveDate,
        folder: &Path,
    ) -> Result<Vec<PathBuf>> {
        let profile = self.profile()?;
        let mut paths = Vec::new();
        for v in self.planned(from, to)? {
            if v.planned.activity_id.is_some() || v.planned.status == PlannedStatus::Skipped {
                continue;
            }
            let mut path = folder.join(fit::file_name(v.planned.date, &v.workout.name));
            let mut n = 2;
            while paths.contains(&path) {
                path = folder.join(fit::file_name(
                    v.planned.date,
                    &format!("{} {n}", v.workout.name),
                ));
                n += 1;
            }
            let ctx = Context::new(&profile, v.workout.sport, v.planned.date);
            write(&path, &fit::encode(&v.workout, &ctx, Utc::now()))?;
            paths.push(path);
        }
        Ok(paths)
    }

    /// The strength sessions plan `id` lays out from its week holding
    /// `from` on, week by week of the plan, as planned on the calendar
    /// (edits and moves included, skipped ones left out). Weeks before the
    /// first session and after the last are dropped.
    pub fn plan_programme(&self, id: i64, from: NaiveDate) -> Result<Programme> {
        let plan = self.plan_one(id)?;
        let first = plan.start;
        let start = first + Duration::weeks((from - first).num_days().div_euclid(7).max(0));
        let end = plan.spec.end_for_start(plan.start);
        let mut weeks: Vec<ProgrammeWeek> = Vec::new();
        let mut week_start = start;
        while week_start <= end {
            let index = ((week_start - first).num_days() / 7) as u32;
            weeks.push(ProgrammeWeek {
                deload: plan.spec.is_recovery_week(index),
                sessions: Vec::new(),
            });
            week_start += Duration::days(7);
        }
        for v in self.planned(start, end)? {
            if v.planned.plan_id != Some(id)
                || v.planned.status == PlannedStatus::Skipped
                || v.workout.sport != Sport::Strength
            {
                continue;
            }
            let lifts = lifts(&v.workout);
            if lifts.is_empty() {
                continue;
            }
            let week = ((v.planned.date - start).num_days() / 7) as usize;
            weeks[week].sessions.push(Session {
                weekday: v.planned.date.weekday().num_days_from_monday() as u8,
                name: v.workout.name.clone(),
                note: v.planned.notes.clone(),
                lifts,
            });
        }
        let used = |w: &ProgrammeWeek| !w.sessions.is_empty();
        let lo = weeks.iter().position(used).unwrap_or(0);
        let hi = weeks.iter().rposition(used).map_or(0, |i| i + 1);
        Ok(Programme {
            name: plan.name,
            weeks: weeks.drain(lo..hi.max(lo)).collect(),
        })
    }

    /// Writes plan `id`'s strength sessions from the week of `from` on as
    /// a file `app` imports, at `path`.
    pub fn export_plan_lifting(
        &self,
        id: i64,
        app: LiftingApp,
        from: NaiveDate,
        path: &Path,
    ) -> Result<LiftingExport> {
        let p = self.plan_programme(id, from)?;
        let sessions: usize = p.weeks.iter().map(|w| w.sessions.len()).sum();
        if sessions == 0 {
            return Err(ServiceError::Invalid(
                "the plan has no strength sessions with exercises from that week on".into(),
            ));
        }
        let ExportFile { json, notes } = match app {
            LiftingApp::Opengym => {
                opengym::plan::plan(&p, Local::now().date_naive(), Catalogue::bundled())
            }
            LiftingApp::Liftosaur => liftosaur::program::program(&p),
        };
        let bytes = serde_json::to_vec_pretty(&json)
            .map_err(|e| ServiceError::Invalid(format!("writing the file: {e}")))?;
        write(path, &bytes)?;
        Ok(LiftingExport {
            path: path.display().to_string(),
            weeks: p.weeks.len() as u32,
            sessions: sessions as u32,
            notes,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, Local};
    use harrier_workout::plan::monday_of;

    #[test]
    fn exports_planned_workouts_to_a_folder() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(&dir.path().join("lib")).unwrap();
        let out = dir.path().join("fit");
        std::fs::create_dir_all(&out).unwrap();
        let d = Local::now().date_naive() + Duration::days(3);
        lib.place_workout(d, None, "builtin:run-easy-45").unwrap();
        lib.place_workout(d, None, "builtin:run-easy-45").unwrap();
        let paths = lib.export_planned_fit(d, d, &out).unwrap();
        assert_eq!(paths.len(), 2);
        assert_ne!(paths[0], paths[1]);
        let bytes = std::fs::read(&paths[0]).unwrap();
        assert_eq!(&bytes[8..12], b".FIT");

        let w = lib.workout("builtin:bike-vo2-5x4").unwrap().workout;
        let one = out.join("one.fit");
        lib.export_workout_fit(&w, d, &one).unwrap();
        assert!(one.exists());
    }

    #[test]
    fn exports_a_plans_strength_sessions_for_gym_apps() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(&dir.path().join("lib")).unwrap();
        let start = monday_of(Local::now().date_naive() + Duration::days(7));
        let v = lib
            .apply_plan_template(
                "builtin:strength-maintenance-4",
                Some("Gym".into()),
                Some(start),
                None,
            )
            .unwrap();
        let id = v.plan.id.unwrap();
        let p = lib.plan_programme(id, start).unwrap();
        assert_eq!(p.name, "Gym");
        assert_eq!(p.weeks.len(), 4);
        assert!(p.weeks.iter().all(|w| w.sessions.len() == 2));
        assert!(!p.weeks[0].sessions[0].lifts.is_empty());

        // A skipped session is left out; a later start drops earlier weeks.
        let mut first = lib.planned(start, start + Duration::days(6)).unwrap()[0]
            .planned
            .clone();
        first.status = PlannedStatus::Skipped;
        lib.update_planned(&first).unwrap();
        assert_eq!(
            lib.plan_programme(id, start).unwrap().weeks[0]
                .sessions
                .len(),
            1
        );
        let later = lib.plan_programme(id, start + Duration::days(14)).unwrap();
        assert_eq!(later.weeks.len(), 2);

        let og = dir.path().join("gym.opengym.json");
        let r = lib
            .export_plan_lifting(id, LiftingApp::Opengym, start, &og)
            .unwrap();
        assert_eq!((r.weeks, r.sessions), (4, 7));
        let j: serde_json::Value = serde_json::from_slice(&std::fs::read(&og).unwrap()).unwrap();
        assert_eq!(j["opengym_plan"], 1);
        assert_eq!(j["programmes"][0]["weeks"].as_array().unwrap().len(), 4);

        let ls = dir.path().join("gym.liftosaur.json");
        lib.export_plan_lifting(id, LiftingApp::Liftosaur, start, &ls)
            .unwrap();
        let j: serde_json::Value = serde_json::from_slice(&std::fs::read(&ls).unwrap()).unwrap();
        assert_eq!(j["type"], "v2");
        assert_eq!(j["program"]["weeks"].as_array().unwrap().len(), 4);
        assert_eq!(
            j["program"]["weeks"][0]["days"].as_array().unwrap().len(),
            1
        );

        let none =
            lib.export_plan_lifting(id, LiftingApp::Liftosaur, v.end + Duration::days(1), &ls);
        assert!(none.is_err());
    }
}
