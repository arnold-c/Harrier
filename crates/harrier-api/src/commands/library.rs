//! Imports, jobs, the auto-import options, settings and backups.

use std::path::PathBuf;

use harrier_service::DuplicatePolicy;
use harrier_service::auto_import::AutoImport;
use harrier_service::food_tracker::{FoodTracker, FoodTrackerUser};
use harrier_service::jobs::Job;
use harrier_service::matching::MatchOptions;
use serde_json::Value;

use crate::{AppResult, Host};

commands! {
    /// Queues an import of files and folders; progress arrives as
    /// `jobsProgress` events. Returns the job id.
    fn import_files(
        state: &Host,
        paths: Vec<PathBuf>,
        policy: DuplicatePolicy,
    ) -> AppResult<u32> {
        Ok(state.jobs.submit(Job::Import { paths, policy }) as u32)
    }

    /// Queues a full GoldenCheetah athlete-folder import (profile, measurements,
    /// dated thresholds/zones, seasons, activities and unconfirmed segments).
    fn import_gc_athlete(
        state: &Host,
        folder: PathBuf,
        policy: DuplicatePolicy,
    ) -> AppResult<u32> {
        Ok(state.jobs.submit(Job::ImportGcAthlete { folder, policy }) as u32)
    }

    fn recompute_metrics(state: &Host) -> AppResult<u32> {
        Ok(state.jobs.submit(Job::Recompute) as u32)
    }

    fn stale_count(state: &Host) -> AppResult<u32> {
        Ok(state.lib.stale_count()? as u32)
    }

    fn settings_get(state: &Host, key: String) -> AppResult<Option<Value>> {
        Ok(state.lib.setting(&key)?)
    }

    fn settings_set(state: &Host, key: String, value: Value) -> AppResult<()> {
        Ok(state.lib.set_setting(&key, &value)?)
    }

    fn auto_import_get(state: &Host) -> AppResult<AutoImport> {
        Ok(state.lib.auto_import()?)
    }

    /// Saves the auto-import options and watches their folders. With
    /// `scan_on_start`, the folders are also read for files added while they
    /// were not watched (with `scan_days`, those modified lately).
    fn auto_import_set(state: &Host, auto_import: AutoImport) -> AppResult<()> {
        state.lib.set_auto_import(&auto_import)?;
        state.watch(&auto_import)?;
        state.scan(&auto_import);
        Ok(())
    }

    fn food_tracker_get(state: &Host) -> AppResult<FoodTracker> {
        Ok(state.lib.food_tracker()?)
    }

    /// Saves the food tracker options, watches its database and reads it
    /// now. Returns the sync job's id, or `null` when the tracker is off.
    fn food_tracker_set(
        state: &Host,
        food_tracker: FoodTracker,
    ) -> AppResult<Option<u32>> {
        state.lib.set_food_tracker(&food_tracker)?;
        state.watch_food(&food_tracker)?;
        let job = state.sync_food(&food_tracker);
        // Turning the trend on or off for activities needs no read, only a
        // recompute.
        if job.is_none() {
            state.jobs.submit(Job::Recompute);
        }
        Ok(job.map(|id| id as u32))
    }

    /// The users with weigh-ins in a food tracker database.
    fn food_tracker_users(
        state: &Host,
        path: PathBuf,
    ) -> AppResult<Vec<FoodTrackerUser>> {
        Ok(state.lib.food_tracker_users(&path)?)
    }

    /// Reads the food tracker's database now. Returns the job id.
    fn food_tracker_sync(state: &Host) -> AppResult<u32> {
        Ok(state.jobs.submit(Job::SyncFoodTracker) as u32)
    }

    /// How imported activities are matched to library activities.
    fn match_options_get(state: &Host) -> AppResult<MatchOptions> {
        Ok(state.lib.match_options()?)
    }

    fn match_options_set(state: &Host, match_options: MatchOptions) -> AppResult<()> {
        Ok(state.lib.set_match_options(&match_options)?)
    }

    /// Reads the watched folders now for files not yet seen, only those
    /// modified within `days` (all when `null`). Returns the job id, or
    /// `null` when the auto-import is off or has no folders.
    fn auto_import_scan(state: &Host, days: Option<u32>) -> AppResult<Option<u32>> {
        let options = state.lib.auto_import()?;
        Ok(state
            .lib
            .scan_folders_job(&options, days)
            .map(|job| state.jobs.submit(job) as u32))
    }

    /// The open library's folder.
    fn library_location(state: &Host) -> AppResult<String> {
        Ok(state.lib.root().display().to_string())
    }

    /// Writes a backup folder: the database, original files, plugins and chart
    /// scripts.
    fn export_library(state: &Host, folder: PathBuf) -> AppResult<()> {
        Ok(state.lib.export_library(&folder)?)
    }
}
