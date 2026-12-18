//! Exercises, sets and strength progression.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use harrier_core::strength::{Exercise, StrengthSet, peak_rpe_from_sets};
use harrier_core::{Activity, ActivityId, RawSet};
use harrier_metrics::formulas::e1rm_set;
use harrier_store::strength as repo;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{Library, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum StrengthMeasure {
    /// Best Epley e1RM of the session.
    E1rm,
    /// e1RM divided by body weight on the day.
    E1rmRatio,
    /// Heaviest working set.
    TopLoad,
    /// Σ reps × load over working sets.
    Volume,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct StrengthPoint {
    pub date: NaiveDate,
    pub activity_id: ActivityId,
    pub value: f64,
}

impl Library {
    pub fn exercises(&self) -> Result<Vec<Exercise>> {
        Ok(repo::exercises(&self.conn())?)
    }

    pub fn upsert_exercise(&self, e: &Exercise) -> Result<Exercise> {
        let id = repo::upsert_exercise(&self.conn(), e)?;
        Ok(Exercise {
            id: Some(id),
            ..e.clone()
        })
    }

    /// Sets of an activity with exercise names, for display.
    pub fn strength_sets(&self, id: ActivityId) -> Result<Vec<StrengthSet>> {
        Ok(repo::sets(&self.conn(), id)?)
    }

    /// How hard an activity went, as RPE: its own rating, else its hardest
    /// rated working set's, RIR read as RPE. Decides whether an effort was
    /// maximal, as the rating alone did before.
    pub fn peak_effort(&self, a: &Activity) -> Result<Option<f64>> {
        if a.fields.rpe.is_some() {
            return Ok(a.fields.rpe);
        }
        let sets: Vec<RawSet> = self
            .strength_sets(a.id)?
            .iter()
            .map(StrengthSet::to_raw)
            .collect();
        Ok(peak_rpe_from_sets(&sets))
    }

    /// Sets of an exercise (all when `None`) in a date range.
    pub fn sets_in_range(
        &self,
        exercise: Option<&str>,
        from: Option<NaiveDate>,
        to: Option<NaiveDate>,
    ) -> Result<Vec<(NaiveDate, StrengthSet)>> {
        Ok(repo::sets_in_range(
            &self.conn(),
            self.athlete(),
            exercise,
            from,
            to,
        )?)
    }

    /// One value per session for an exercise.
    pub fn strength_progress(
        &self,
        exercise: &str,
        measure: StrengthMeasure,
        from: Option<NaiveDate>,
        to: Option<NaiveDate>,
    ) -> Result<Vec<StrengthPoint>> {
        let profile = self.profile()?;
        let mut sessions: BTreeMap<(NaiveDate, ActivityId), Vec<StrengthSet>> = BTreeMap::new();
        for (date, s) in self
            .sets_in_range(Some(exercise), from, to)?
            .into_iter()
            .filter(|(_, s)| !s.warmup)
        {
            sessions.entry((date, s.activity_id)).or_default().push(s);
        }
        Ok(sessions
            .into_iter()
            .filter_map(|((date, activity_id), sets)| {
                let best_e1rm = || {
                    sets.iter()
                        .filter_map(|s| Some(e1rm_set(s.load_kg?, s.reps?, s.rpe, s.rir)))
                        .reduce(f64::max)
                };
                let value = match measure {
                    StrengthMeasure::E1rm => best_e1rm()?,
                    StrengthMeasure::E1rmRatio => best_e1rm()? / profile.weight(date)?.kg,
                    StrengthMeasure::TopLoad => {
                        sets.iter().filter_map(|s| s.load_kg).reduce(f64::max)?
                    }
                    StrengthMeasure::Volume => sets
                        .iter()
                        .filter_map(|s| Some(s.reps? as f64 * s.load_kg?))
                        .sum(),
                };
                Some(StrengthPoint {
                    date,
                    activity_id,
                    value,
                })
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DuplicatePolicy, ImportOutcome};
    use harrier_model::response::ObservationKind;

    const CSV: &str = "Workout DateTime,Program,Day Name,Exercise,Is Warmup Set?,Completed Reps,Completed RPE,Completed Weight Value,Completed Weight Unit
2025-03-01T17:00:00Z,P,D1,Squat,1,5,,60,kg
2025-03-01T17:00:00Z,P,D1,Squat,0,5,8,100,kg
2025-03-08T17:00:00Z,P,D1,Squat,0,3,9,110,kg
";

    #[test]
    fn liftosaur_import_feeds_sets_metrics_and_progress() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let reports = lib
            .import_bytes(CSV.as_bytes(), Some("liftosaur.csv"), DuplicatePolicy::Ask)
            .unwrap();
        assert_eq!(reports.len(), 2);
        let ImportOutcome::Imported { id } = reports[0].outcome else {
            panic!("{reports:?}")
        };
        assert_eq!(lib.strength_sets(id).unwrap().len(), 2);
        lib.recompute_stale(&mut |_, _| {}).unwrap();
        assert_eq!(lib.activity_metrics(id).unwrap()["tonnage"], 500.0);

        let p = lib
            .strength_progress("back-squat", StrengthMeasure::E1rm, None, None)
            .unwrap();
        assert_eq!(p.len(), 2);
        // 5 reps at RPE 8 could have gone to 7.
        assert!((p[0].value - 100.0 * (1.0 + 7.0 / 30.0)).abs() < 1e-9);
        assert!(p[1].value > p[0].value);
        let top = lib
            .strength_progress("back-squat", StrengthMeasure::TopLoad, None, None)
            .unwrap();
        assert_eq!(top[0].value, 100.0, "warm-ups are ignored");
    }

    #[test]
    fn liftosaur_json_import_lands_on_the_same_exercises() {
        let json = r#"{"version": "1", "programs": [], "settings": {}, "history": [
            {"vtype": "history_record", "date": "2025-03-01T17:00:00.000Z",
             "programName": "P", "dayName": "D1", "entries": [
                {"exercise": {"id": "squat", "equipment": "barbell"}, "warmupSets": [], "sets": [
                    {"completedReps": 5, "completedWeight": {"value": 100, "unit": "kg"},
                     "isCompleted": true}]}]}]}"#;
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let reports = lib
            .import_bytes(
                json.as_bytes(),
                Some("liftosaur.json"),
                DuplicatePolicy::Ask,
            )
            .unwrap();
        let ImportOutcome::Imported { id } = reports[0].outcome else {
            panic!("{reports:?}")
        };
        assert_eq!(lib.strength_sets(id).unwrap().len(), 1);
        let p = lib
            .strength_progress("back-squat", StrengthMeasure::TopLoad, None, None)
            .unwrap();
        assert_eq!(p[0].value, 100.0);
        let hash = crate::originals::hash(json.as_bytes());
        let kept = crate::originals::stored(lib.root(), &hash).unwrap();
        assert_eq!(kept.extension().unwrap(), "json");
    }

    #[test]
    fn opengym_import_feeds_sets_and_progress() {
        let csv = "date,start_time,end_time,workout,workout_note,exercise,exercise_id,body_part,superset_id,set,set_type,side,weight,unit,reps,rpe,rir,distance_km,seconds
2025-07-21,2025-07-21 17:00,2025-07-21 18:00,Upper A,,Barbell Bench Press,0025,chest,,1,warmup,,40,kg,8,,,,
2025-07-21,2025-07-21 17:00,2025-07-21 18:00,Upper A,,Barbell Bench Press,0025,chest,,2,normal,,80,kg,5,8,2,,
";
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let reports = lib
            .import_bytes(csv.as_bytes(), Some("opengym.csv"), DuplicatePolicy::Ask)
            .unwrap();
        let ImportOutcome::Imported { id } = reports[0].outcome else {
            panic!("{reports:?}")
        };
        let sets = lib.strength_sets(id).unwrap();
        assert_eq!(sets.len(), 2);
        assert_eq!((sets[1].rpe, sets[1].rir), (Some(8.0), Some(2.0)));

        // Unrated as a session, its sets' effort loads the lifting PMC.
        lib.recompute_stale(&mut |_, _| ()).unwrap();
        let day = NaiveDate::from_ymd_opt(2025, 7, 21).unwrap();
        let lens = harrier_metrics::pmc::Lens::builtin("lift", 1.0).unwrap();
        let pmc = lib
            .pmc(
                &lens,
                day,
                day,
                harrier_metrics::pmc::PmcConstants::default(),
            )
            .unwrap();
        assert_eq!(pmc[0].load, 8.0 * 60.0, "RPE 8 for an hour");
        let a = lib.activity(id).unwrap();
        assert_eq!(lib.peak_effort(&a).unwrap(), Some(8.0));
        let top = lib
            .strength_progress("bench-press", StrengthMeasure::TopLoad, None, None)
            .unwrap();
        assert_eq!(top[0].value, 80.0, "warm-ups are ignored");
    }

    /// The real openGym exports in test-files: one full-body session logged
    /// in lb with RIR, where 4 is openGym's "4 or more".
    #[test]
    fn real_opengym_exports_carry_rir_into_strength_and_capacity() {
        let files = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test-files");
        let csv = files.join("opengym-workouts-2026-12-18.csv");
        let backup = files.join("opengym-backup-2026-12-18.json");
        if !csv.is_file() || !backup.is_file() {
            return;
        }
        let lb = 0.453_592_37;
        for path in [csv, backup] {
            let dir = tempfile::tempdir().unwrap();
            let lib = Library::open(dir.path()).unwrap();
            let bytes = std::fs::read(&path).unwrap();
            let name = path.file_name().unwrap().to_str();
            let reports = lib
                .import_bytes(&bytes, name, DuplicatePolicy::Ask)
                .unwrap();
            let ImportOutcome::Imported { id } = reports[0].outcome else {
                panic!("{reports:?}")
            };

            // Squats count as back squats, with their RIR.
            let squats: Vec<_> = lib
                .strength_sets(id)
                .unwrap()
                .into_iter()
                .filter(|s| s.exercise_key == "back-squat" && !s.warmup)
                .collect();
            let rir: Vec<_> = squats.iter().map(|s| s.rir).collect();
            assert_eq!(rir, [Some(4.0), Some(4.0), Some(3.0)], "{}", path.display());

            // 135 lb × 8 with 4 in reserve could have gone to 12 reps.
            let e1rm = lib
                .strength_progress("back-squat", StrengthMeasure::E1rm, None, None)
                .unwrap();
            assert!((e1rm[0].value - 135.0 * lb * (1.0 + 12.0 / 30.0)).abs() < 0.01);

            // The capacity model takes the RIR 3 set as an estimate. The 4+
            // sets only say e1RM is at least Epley at 12 reps (85.7 kg),
            // which the estimate (86.6 kg) already passes, so they add
            // nothing; to failure they would have counted as estimates of
            // their own.
            let day = e1rm[0].date;
            let (history, ..) = lib
                .build_capacity_history("e1rm_back_squat", day, day)
                .unwrap();
            let obs: Vec<_> = history
                .iter()
                .flat_map(|d| d.observations.clone())
                .collect();
            assert_eq!(obs.len(), 1, "{obs:?}");
            assert_eq!(
                (obs[0].kind, obs[0].rir),
                (ObservationKind::SubMaximal, Some(3.0))
            );
            assert!(obs[0].value > 135.0 * lb * 1.4);
        }
    }

    #[test]
    fn opengym_backup_import_feeds_sets_and_keeps_the_json() {
        let json = r#"{"unit": "kg", "routines": [],
            "customEx": [{"id": "cu_1", "n": "Bench Press"}],
            "workouts": [{"id": "w1", "d": "2025-07-21", "start": 1753110000000,
                "end": 1753113600000, "tz": "Europe/Zurich", "name": "Upper A",
                "entries": [{"id": "cu_1", "sets": [
                    {"w": 40, "r": 8, "done": true, "phase": "warmup"},
                    {"w": 80, "r": 5, "done": true, "rir": 1}]}]}]}"#;
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let reports = lib
            .import_bytes(
                json.as_bytes(),
                Some("opengym-backup.json"),
                DuplicatePolicy::Ask,
            )
            .unwrap();
        let ImportOutcome::Imported { id } = reports[0].outcome else {
            panic!("{reports:?}")
        };
        let sets = lib.strength_sets(id).unwrap();
        assert_eq!(sets.len(), 2);
        assert_eq!(sets[1].rir, Some(1.0));
        let top = lib
            .strength_progress("bench-press", StrengthMeasure::TopLoad, None, None)
            .unwrap();
        assert_eq!(top[0].value, 80.0);
        let hash = crate::originals::hash(json.as_bytes());
        let kept = crate::originals::stored(lib.root(), &hash).unwrap();
        assert_eq!(kept.extension().unwrap(), "json");
    }
}
