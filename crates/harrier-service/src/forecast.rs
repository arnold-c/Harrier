//! The PMC carried forward through the plan: planned workouts still to do
//! add their estimated load, in the lens's load model and calibrated to
//! what similar workouts came to, so form can be read off ahead of an
//! event.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use harrier_core::Sport;
use harrier_metrics::pmc::{self, Lens, LoadModel, LoadSource, PmcConstants, PmcPoint};
use harrier_workout::{Estimate, PlannedStatus};

use crate::{Library, Result};

/// What a lens source adds for a planned workout: its estimate in the
/// model the source's metric belongs to, or `None` for a metric plans do
/// not estimate (custom metrics).
pub fn planned_load(src: &LoadSource, e: &Estimate, sport: Sport) -> Option<f64> {
    if !src.sports.is_empty() && !src.sports.contains(&sport) {
        return None;
    }
    let raw = if src.metric == "session_rpe_load" {
        Some(e.session_rpe_load)
    } else {
        LoadModel::ALL
            .into_iter()
            .find(|m| m.metric() == src.metric)
            .map(|m| e.load(m, sport))
    }?;
    Some(raw * src.scale)
}

impl Library {
    /// Planned load per day from `today` to `to` for a lens: workouts not
    /// yet done or skipped, calibrated.
    pub fn planned_daily_load(
        &self,
        lens: &Lens,
        today: NaiveDate,
        to: NaiveDate,
    ) -> Result<BTreeMap<NaiveDate, f64>> {
        let mut daily = BTreeMap::new();
        if to < today {
            return Ok(daily);
        }
        let calibration = self.load_calibration(today)?;
        for v in self.planned(today, to)? {
            if v.planned.activity_id.is_some() || v.planned.status == PlannedStatus::Skipped {
                continue;
            }
            let sport = v.workout.sport;
            let k = calibration.factor(sport, v.planned.workout_id.as_deref());
            let load: f64 = lens
                .sources
                .iter()
                .filter_map(|src| planned_load(src, &v.estimate, sport))
                .sum();
            *daily.entry(v.planned.date).or_default() += load * k;
        }
        Ok(daily)
    }

    /// The PMC from `from` to `to` with planned workouts from `today` on
    /// added; those days are marked projected.
    pub fn pmc_with_plan(
        &self,
        lens: &Lens,
        from: NaiveDate,
        to: NaiveDate,
        k: PmcConstants,
        today: NaiveDate,
    ) -> Result<Vec<PmcPoint>> {
        let mut daily = self.daily_load(lens, to)?;
        for (date, load) in self.planned_daily_load(lens, today, to)? {
            *daily.entry(date).or_default() += load;
        }
        let mut points = pmc::pmc(&daily, from, to, k);
        for p in &mut points {
            p.projected = p.date >= today;
        }
        Ok(points)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calendar::ManualActivity;
    use chrono::Duration;
    use harrier_core::{Threshold, ThresholdKind};

    fn d(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 3, day).unwrap()
    }

    #[test]
    fn sources_estimate_in_their_own_model() {
        let e = Estimate {
            duration_s: 3600.0,
            distance_m: 0.0,
            tss: 80.0,
            hrtss: Some(70.0),
            trimp: Some(120.0),
            session_rpe_load: 300.0,
            intensity_factor: 0.9,
        };
        let src = |metric: &str, sports: Vec<Sport>| LoadSource {
            metric: metric.into(),
            sports,
            scale: 1.0,
        };
        assert_eq!(
            planned_load(&src("load", vec![]), &e, Sport::Run),
            Some(80.0)
        );
        assert_eq!(
            planned_load(&src("trimp", vec![]), &e, Sport::Run),
            Some(120.0)
        );
        assert_eq!(
            planned_load(&src("load", vec![Sport::Bike]), &e, Sport::Run),
            None
        );
        assert_eq!(
            planned_load(
                &src("session_rpe_load", vec![Sport::Strength]),
                &e,
                Sport::Strength
            ),
            Some(300.0)
        );
        assert_eq!(
            planned_load(&src("my_metric", vec![]), &e, Sport::Run),
            None
        );
    }

    #[test]
    fn planned_workouts_carry_fitness_forward_with_calibration() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        lib.upsert_threshold(&Threshold {
            id: None,
            sport: Some(Sport::Bike),
            sub_sport: None,
            kind: ThresholdKind::Ftp,
            value: 250.0,
            valid_from: d(1),
            source: "manual".into(),
        })
        .unwrap();
        let lens = Lens::builtin("bike", 1.0).unwrap();
        let today = d(10);
        // An hour at FTP every day for the next week.
        let mut w = lib.workout("builtin:bike-threshold-2x20").unwrap().workout;
        w.items = harrier_workout::parse_steps("- 1h 100%", Sport::Bike).unwrap();
        for i in 0..7 {
            lib.place_own_workout(today + Duration::days(i), None, &w)
                .unwrap();
        }
        let points = lib
            .pmc_with_plan(&lens, d(1), d(20), PmcConstants::default(), today)
            .unwrap();
        let at = |day: NaiveDate| points.iter().find(|p| p.date == day).unwrap();
        assert!(!at(d(9)).projected && at(d(10)).projected);
        assert!((at(d(12)).load - 100.0).abs() < 1e-6);
        assert!(at(d(16)).ctl > at(d(10)).ctl);
        assert!(
            at(d(20)).tsb > at(d(17)).tsb,
            "freshness returns after the block"
        );
        assert_eq!(
            lib.pmc(&lens, d(1), d(20), PmcConstants::default())
                .unwrap()
                .iter()
                .map(|p| p.load)
                .sum::<f64>(),
            0.0,
            "the plain PMC has no plan"
        );
    }

    #[test]
    fn done_and_skipped_workouts_add_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let today = d(10);
        let skipped = lib
            .place_workout(today, None, "builtin:run-easy-45")
            .unwrap();
        let mut p = skipped.planned.clone();
        p.status = PlannedStatus::Skipped;
        lib.update_planned(&p).unwrap();
        lib.place_workout(today + Duration::days(1), None, "builtin:run-easy-45")
            .unwrap();
        lib.create_manual_activity(&ManualActivity {
            date: today + Duration::days(1),
            time: None,
            sport: Sport::Run,
            sub_sport: None,
            name: None,
            duration_s: 2700.0,
            distance_m: None,
            rpe: Some(5.0),
            notes: String::new(),
        })
        .unwrap();
        let lens = Lens::builtin("run", 1.0).unwrap();
        let planned = lib
            .planned_daily_load(&lens, today, today + Duration::days(5))
            .unwrap();
        assert!(planned.is_empty(), "{planned:?}");
    }
}
