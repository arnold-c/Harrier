//! Exporting plans: FIT workout files for devices.

use std::path::{Path, PathBuf};

use chrono::{NaiveDate, Utc};
use harrier_workout::{Context, PlannedStatus, Workout, fit};

use crate::{Library, Result, ServiceError};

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
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, Local};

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
}
