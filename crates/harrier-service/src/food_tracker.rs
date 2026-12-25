//! Body measurements from a food tracker's SQLite database: its weigh-ins
//! become weight entries, and optionally a trend weight worked out from
//! them (see [`trend`]). The database is watched while Harrier runs (see
//! [`crate::watch::FileWatcher`]), and each sync makes the entries from it
//! match the database, so edits and deletions there carry over. Days with
//! a weight entered by other means keep it.
//!
//! The trend can stand in for scale weight in activities' weight
//! ([`harrier_core::Profile::weight`]); weight charts choose for
//! themselves whether to draw it.

mod read;
pub mod trend;

use std::path::{Path, PathBuf};

use chrono::{NaiveDate, NaiveTime};
use harrier_core::BodyMetric;
use harrier_store::profile::{self as repo, SyncChanges};
use serde::{Deserialize, Serialize};
use specta::Type;

pub use read::FoodTrackerUser;

use crate::auto_import::real;
use crate::{Library, Result, ServiceError};

/// The setting the options are kept under.
pub const SETTING: &str = "food_tracker";
/// The `source` of the body metrics read from the tracker.
pub const SOURCE: &str = "food tracker";
/// The body-metric kind of the trend weight, in kg.
pub const TREND_KIND: &str = "trend_weight";

/// Food tracker options.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct FoodTracker {
    pub enabled: bool,
    /// The tracker's SQLite database.
    pub path: Option<PathBuf>,
    /// Whose weigh-ins to read, by the tracker's user id; the only user
    /// with weigh-ins when unset.
    pub user: Option<String>,
    /// Also bring in the trend weight.
    pub trend: bool,
    /// How far the trend moves towards each day's weight, 0 to 1.
    pub trend_smoothing: f64,
    /// Activities use the trend weight instead of scale weight.
    pub trend_for_activities: bool,
}

impl Default for FoodTracker {
    fn default() -> Self {
        Self {
            enabled: false,
            path: None,
            user: None,
            trend: false,
            trend_smoothing: trend::DEFAULT_SMOOTHING,
            trend_for_activities: false,
        }
    }
}

impl FoodTracker {
    /// The database to watch and read, none when off.
    pub fn watched(&self) -> Option<&Path> {
        self.path.as_deref().filter(|_| self.enabled)
    }

    pub fn uses_trend_for_activities(&self) -> bool {
        self.trend && self.trend_for_activities
    }
}

/// What a sync changed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FoodSync {
    pub weights: SyncChanges,
    pub trend: SyncChanges,
}

fn metric(date: NaiveDate, time: Option<NaiveTime>, kind: &str, kg: f64) -> BodyMetric {
    BodyMetric {
        id: None,
        date,
        time,
        kind: kind.into(),
        value: kg,
        unit: "kg".into(),
        source: SOURCE.into(),
    }
}

impl Library {
    pub fn food_tracker(&self) -> Result<FoodTracker> {
        self.athlete_setting(SETTING)?
            .map_or(Ok(FoodTracker::default()), |v| {
                serde_json::from_value(v).map_err(|e| ServiceError::Invalid(e.to_string()))
            })
    }

    /// Saves the options. Activities' weights are recomputed when whether
    /// they use the trend changes; the entries themselves change at the
    /// next sync.
    pub fn set_food_tracker(&self, options: &FoodTracker) -> Result<()> {
        if !(options.trend_smoothing > 0.0 && options.trend_smoothing <= 1.0) {
            return Err(ServiceError::Invalid(
                "the trend smoothing must be above 0 and at most 1".into(),
            ));
        }
        if let Some(p) = &options.path
            && real(p).starts_with(real(self.root()))
        {
            return Err(ServiceError::Invalid(format!(
                "{} is inside the library folder; choose the food tracker's own database",
                p.display()
            )));
        }
        let before = self.food_tracker()?;
        let value =
            serde_json::to_value(options).map_err(|e| ServiceError::Invalid(e.to_string()))?;
        self.set_athlete_setting(SETTING, &value)?;
        if before.uses_trend_for_activities() != options.uses_trend_for_activities() {
            self.profile_changed(None)?;
        }
        Ok(())
    }

    /// The users with weigh-ins in a tracker database, for choosing one.
    pub fn food_tracker_users(&self, path: &Path) -> Result<Vec<FoodTrackerUser>> {
        read::users(path)
    }

    /// Makes the weight (and trend weight) entries from the tracker match
    /// its database, and marks metrics from the first changed day stale.
    /// Does nothing while the tracker is off.
    pub fn sync_food_tracker(&self) -> Result<FoodSync> {
        let options = self.food_tracker()?;
        let Some(path) = options.watched() else {
            return Ok(FoodSync::default());
        };
        let days = read::daily_weights(path, options.user.as_deref())?;
        let weights: Vec<BodyMetric> = days
            .iter()
            .map(|d| metric(d.date, d.time, "weight", d.kg))
            .collect();
        let trend: Vec<BodyMetric> = if options.trend {
            let daily: Vec<(NaiveDate, f64)> = days.iter().map(|d| (d.date, d.kg)).collect();
            trend::trend(&daily, options.trend_smoothing)
                .into_iter()
                .map(|(date, kg)| metric(date, None, TREND_KIND, kg))
                .collect()
        } else {
            Vec::new()
        };
        let sync = {
            let conn = self.conn();
            FoodSync {
                weights: repo::sync_body_metrics(
                    &conn,
                    self.athlete(),
                    "weight",
                    SOURCE,
                    &weights,
                )?,
                trend: repo::sync_body_metrics(&conn, self.athlete(), TREND_KIND, SOURCE, &trend)?,
            }
        };
        let earliest = [sync.weights.earliest, sync.trend.earliest]
            .into_iter()
            .flatten()
            .min();
        if earliest.is_some() {
            self.profile_changed(earliest)?;
        }
        Ok(sync)
    }

    /// The trend weights activities use: none unless the options say so.
    pub(crate) fn trend_weights_in_use(&self) -> Result<Vec<BodyMetric>> {
        if !self.food_tracker()?.uses_trend_for_activities() {
            return Ok(Vec::new());
        }
        self.body_metrics(&[TREND_KIND.into()], None, None)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use harrier_store::rusqlite::{Connection, params};

    /// A copy of the example tracker database with weigh-ins:
    /// (user, measured at in UTC, local date, kg, deleted).
    pub fn tracker(dir: &Path, rows: &[(&str, &str, &str, f64, bool)]) -> PathBuf {
        let path = dir.join("food.sqlite");
        let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/food.sqlite");
        std::fs::copy(example, &path).unwrap();
        let conn = Connection::open(&path).unwrap();
        for (i, (user, at, date, kg, deleted)) in rows.iter().enumerate() {
            conn.execute("INSERT OR IGNORE INTO users (id) VALUES (?1)", [user])
                .unwrap();
            conn.execute(
                "INSERT INTO weigh_ins (id, user_id, measured_at, local_date, time_zone, kg, deleted_at)
                 VALUES (?1, ?2, ?3, ?4, 'Europe/London', ?5, ?6)",
                params![format!("w{i}"), user, at, date, kg, deleted.then_some("2025-01-09T00:00:00Z")],
            )
            .unwrap();
        }
        path
    }

    fn d(day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2025, 1, day).unwrap()
    }

    fn values(lib: &Library, kind: &str) -> Vec<(NaiveDate, f64)> {
        lib.body_metrics(&[kind.into()], None, None)
            .unwrap()
            .into_iter()
            .map(|m| (m.date, (m.value * 1000.0).round() / 1000.0))
            .collect()
    }

    #[test]
    fn reads_daily_weights_and_the_trend() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(&dir.path().join("lib")).unwrap();
        let path = tracker(
            dir.path(),
            &[
                ("me", "2025-01-01T07:30:00.000Z", "2025-01-01", 80.0, false),
                ("me", "2025-01-02T07:00:00.000Z", "2025-01-02", 81.0, false),
                ("me", "2025-01-02T19:00:00.000Z", "2025-01-02", 82.0, false),
                ("me", "2025-01-03T07:00:00.000Z", "2025-01-03", 99.0, true),
            ],
        );
        // Off: nothing is read.
        assert_eq!(lib.sync_food_tracker().unwrap(), FoodSync::default());
        lib.set_food_tracker(&FoodTracker {
            enabled: true,
            path: Some(path.clone()),
            trend: true,
            ..Default::default()
        })
        .unwrap();

        let first = lib.sync_food_tracker().unwrap();
        assert_eq!((first.weights.added, first.trend.added), (2, 2));
        assert_eq!(values(&lib, "weight"), vec![(d(1), 80.0), (d(2), 81.5)]);
        assert_eq!(values(&lib, TREND_KIND), vec![(d(1), 80.0), (d(2), 80.15)]);
        let w = lib.body_metrics(&["weight".into()], None, None).unwrap();
        assert_eq!(w[1].time, NaiveTime::from_hms_opt(7, 0, 0));
        assert_eq!(w[1].source, SOURCE);
        assert!(!lib.sync_food_tracker().unwrap().weights.changed());

        // A weigh-in deleted in the tracker goes, and turning the trend off
        // removes it.
        Connection::open(&path)
            .unwrap()
            .execute(
                "UPDATE weigh_ins SET deleted_at = 'x' WHERE local_date = '2025-01-02'",
                [],
            )
            .unwrap();
        lib.set_food_tracker(&FoodTracker {
            trend: false,
            ..lib.food_tracker().unwrap()
        })
        .unwrap();
        let second = lib.sync_food_tracker().unwrap();
        assert_eq!((second.weights.removed, second.trend.removed), (1, 2));
        assert_eq!(values(&lib, "weight"), vec![(d(1), 80.0)]);
    }

    #[test]
    fn the_trend_holds_across_days_without_a_weigh_in() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(&dir.path().join("lib")).unwrap();
        let path = tracker(
            dir.path(),
            &[
                ("me", "2025-01-01T07:00:00Z", "2025-01-01", 80.0, false),
                ("me", "2025-01-04T07:00:00Z", "2025-01-04", 82.0, false),
            ],
        );
        lib.set_food_tracker(&FoodTracker {
            enabled: true,
            path: Some(path),
            trend: true,
            ..Default::default()
        })
        .unwrap();
        lib.sync_food_tracker().unwrap();
        assert_eq!(values(&lib, "weight"), vec![(d(1), 80.0), (d(4), 82.0)]);
        assert_eq!(
            values(&lib, TREND_KIND),
            vec![(d(1), 80.0), (d(2), 80.0), (d(3), 80.0), (d(4), 80.2)]
        );
    }

    #[test]
    fn activities_use_the_trend_when_asked() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(&dir.path().join("lib")).unwrap();
        let path = tracker(
            dir.path(),
            &[
                ("me", "2025-01-01T07:00:00Z", "2025-01-01", 80.0, false),
                ("me", "2025-01-02T07:00:00Z", "2025-01-02", 82.0, false),
            ],
        );
        let options = FoodTracker {
            enabled: true,
            path: Some(path),
            trend: true,
            ..Default::default()
        };
        lib.set_food_tracker(&options).unwrap();
        lib.sync_food_tracker().unwrap();
        assert_eq!(lib.profile().unwrap().weight(d(2)).unwrap().kg, 82.0);
        lib.set_food_tracker(&FoodTracker {
            trend_for_activities: true,
            ..options
        })
        .unwrap();
        let kg = lib.profile().unwrap().weight(d(2)).unwrap().kg;
        assert!((kg - 80.2).abs() < 1e-9);
    }

    #[test]
    fn several_users_need_a_choice() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(&dir.path().join("lib")).unwrap();
        let path = tracker(
            dir.path(),
            &[
                ("a", "2025-01-01T07:00:00Z", "2025-01-01", 80.0, false),
                ("b", "2025-01-01T07:00:00Z", "2025-01-01", 60.0, false),
                ("b", "2025-01-02T07:00:00Z", "2025-01-02", 61.0, false),
            ],
        );
        let users = lib.food_tracker_users(&path).unwrap();
        assert_eq!(
            users
                .iter()
                .map(|u| (u.id.as_str(), u.weigh_ins))
                .collect::<Vec<_>>(),
            vec![("b", 2), ("a", 1)]
        );
        let options = FoodTracker {
            enabled: true,
            path: Some(path),
            ..Default::default()
        };
        lib.set_food_tracker(&options).unwrap();
        assert!(lib.sync_food_tracker().is_err());
        lib.set_food_tracker(&FoodTracker {
            user: Some("a".into()),
            ..options
        })
        .unwrap();
        lib.sync_food_tracker().unwrap();
        assert_eq!(values(&lib, "weight"), vec![(d(1), 80.0)]);
    }

    #[test]
    fn refuses_bad_options() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let bad_smoothing = FoodTracker {
            trend_smoothing: 0.0,
            ..Default::default()
        };
        assert!(lib.set_food_tracker(&bad_smoothing).is_err());
        let own_db = FoodTracker {
            path: Some(dir.path().join(crate::DATABASE_FILE)),
            ..Default::default()
        };
        assert!(lib.set_food_tracker(&own_db).is_err());
    }
}
