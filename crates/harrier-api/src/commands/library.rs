//! Imports, jobs, the auto-import options, settings and backups.

use std::path::PathBuf;

use harrier_import::NormaliseOptions;
use harrier_metrics::processing::ProcessingOptions;
use harrier_service::DuplicatePolicy;
use harrier_service::auto_import::AutoImport;
use harrier_service::backup::{BACKUP_FOLDER_SETTING, BackupOptions, BackupStatus};
use harrier_service::folder_roots::{Files, FolderRoots, PathChoices};
use harrier_service::food_tracker::{FoodTracker, FoodTrackerUser};
use harrier_service::jobs::Job;
use harrier_service::matching::MatchOptions;
use harrier_service::metrics::{MetricsStatus, RecomputeScope};
use harrier_service::processing::RulesRecompute;
use serde_json::Value;

use crate::{AppResult, Session};

commands! {
    /// Queues an import of files and folders; progress arrives as
    /// `jobsProgress` events. Returns the job id.
    fn import_files(
        state: &Session,
        paths: Vec<PathBuf>,
        policy: DuplicatePolicy,
    ) -> AppResult<u32> {
        Ok(state.jobs.submit(Job::Import { paths, policy }) as u32)
    }

    /// Queues a full GoldenCheetah athlete-folder import (profile, measurements,
    /// dated thresholds/zones, seasons, activities and unconfirmed segments).
    fn import_gc_athlete(
        state: &Session,
        folder: PathBuf,
        policy: DuplicatePolicy,
    ) -> AppResult<u32> {
        Ok(state.jobs.submit(Job::ImportGcAthlete { folder, policy }) as u32)
    }

    /// Queues a recompute of the activities `scope` covers. Returns the
    /// job id.
    fn recompute_metrics(state: &Session, scope: RecomputeScope) -> AppResult<u32> {
        Ok(state.jobs.submit(Job::RecomputeMetrics { scope }) as u32)
    }

    fn stale_count(state: &Session) -> AppResult<u32> {
        Ok(state.lib.stale_count()? as u32)
    }

    /// How many activities' metrics are out of date, and why.
    fn metrics_status(state: &Session) -> AppResult<MetricsStatus> {
        Ok(state.lib.metrics_status()?)
    }

    fn settings_get(state: &Session, key: String) -> AppResult<Option<Value>> {
        Ok(state.lib.setting(&key)?)
    }

    /// Sets a setting. The backup folder is checked as by
    /// `set_backup_folder`.
    fn settings_set(state: &Session, key: String, value: Value) -> AppResult<()> {
        if key == BACKUP_FOLDER_SETTING {
            let folder = value.as_str().map(PathBuf::from);
            return Ok(state
                .lib
                .set_backup_folder(folder.as_deref(), state.backup_roots())?);
        }
        Ok(state.lib.set_setting(&key, &value)?)
    }

    fn auto_import_get(state: &Session) -> AppResult<AutoImport> {
        Ok(state.lib.auto_import()?)
    }

    /// Saves the auto-import options and watches their folders. With
    /// `scan_on_start`, the folders are also read for files added while they
    /// were not watched (with `scan_days`, those modified lately).
    fn auto_import_set(state: &Session, auto_import: AutoImport) -> AppResult<()> {
        state.lib.set_auto_import(&auto_import)?;
        state.watch(&auto_import)?;
        state.scan(&auto_import);
        Ok(())
    }

    fn food_tracker_get(state: &Session) -> AppResult<FoodTracker> {
        Ok(state.lib.food_tracker()?)
    }

    /// Saves the food tracker options, watches its database and reads it
    /// now. Returns the sync job's id, or `null` when the tracker is off.
    fn food_tracker_set(
        state: &Session,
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
        state: &Session,
        path: PathBuf,
    ) -> AppResult<Vec<FoodTrackerUser>> {
        Ok(state.lib.food_tracker_users(&path)?)
    }

    /// Reads the food tracker's database now. Returns the job id.
    fn food_tracker_sync(state: &Session) -> AppResult<u32> {
        Ok(state.jobs.submit(Job::SyncFoodTracker) as u32)
    }

    /// How imported activities are matched to library activities.
    fn match_options_get(state: &Session) -> AppResult<MatchOptions> {
        Ok(state.lib.match_options()?)
    }

    fn match_options_set(state: &Session, match_options: MatchOptions) -> AppResult<()> {
        Ok(state.lib.set_match_options(&match_options)?)
    }

    /// How files' samples become 1 Hz streams: the longest gap filled.
    fn normalise_options_get(state: &Session) -> AppResult<NormaliseOptions> {
        Ok(state.lib.normalise_options()?)
    }

    /// The processing rules: what is flagged, filled and smoothed in which
    /// streams of which sports.
    fn processing_options_get(state: &Session) -> AppResult<ProcessingOptions> {
        Ok(state.lib.processing_options()?)
    }

    /// Saves the processing rules. The metrics of activities whose streams
    /// they change are computed again at once, or wait to be asked for, as
    /// `processing_recompute_get` says.
    fn processing_options_set(
        state: &Session,
        processing_options: ProcessingOptions,
    ) -> AppResult<()> {
        state.lib.set_processing_options(&processing_options)?;
        if state.lib.rules_recompute()? == RulesRecompute::Immediately {
            state.jobs.submit(Job::Recompute);
        }
        Ok(())
    }

    /// When metrics follow a change of the processing rules.
    fn processing_recompute_get(state: &Session) -> AppResult<RulesRecompute> {
        Ok(state.lib.rules_recompute()?)
    }

    /// Sets when metrics follow a change of the processing rules. Set to
    /// recompute at once, metrics waiting on a change are computed now.
    fn processing_recompute_set(
        state: &Session,
        processing_recompute: RulesRecompute,
    ) -> AppResult<()> {
        state.lib.set_rules_recompute(processing_recompute)?;
        if processing_recompute == RulesRecompute::Immediately {
            state.jobs.submit(Job::Recompute);
        }
        Ok(())
    }

    /// Sets how files read from now on become 1 Hz streams.
    fn normalise_options_set(
        state: &Session,
        normalise_options: NormaliseOptions,
    ) -> AppResult<()> {
        Ok(state.lib.set_normalise_options(&normalise_options)?)
    }

    /// Reads the watched folders now for files not yet seen, only those
    /// modified within `days` (all when `null`). Returns the job id, or
    /// `null` when the auto-import is off or has no folders.
    fn auto_import_scan(state: &Session, days: Option<u32>) -> AppResult<Option<u32>> {
        let options = state.lib.auto_import()?;
        Ok(state
            .lib
            .scan_folders_job(&options, days)
            .map(|job| state.jobs.submit(job) as u32))
    }

    /// The open library's folder.
    fn library_location(state: &Session) -> AppResult<String> {
        Ok(state.lib.root().display().to_string())
    }

    /// Queues a backup into `folder`, which must be empty: the database,
    /// original files, plugins and chart scripts. Returns the job id; the
    /// finished job's `detail` is the folder. Only the app answers: a
    /// server's pages back up into the backup folder.
    fn export_library(state: &Session, folder: PathBuf) -> AppResult<u32> {
        Ok(state.jobs.submit(Job::Backup {
            folder,
            dated: false,
            keep: None,
        }) as u32)
    }

    /// The folder backups go into, a path on the library's computer, or
    /// `null` when Harrier asks each time.
    fn backup_folder(state: &Session) -> AppResult<Option<String>> {
        Ok(state
            .lib
            .backup_folder()?
            .map(|f| f.display().to_string()))
    }

    /// Sets the backup folder, or with `null`, asks each time. On a
    /// server given `--backup-root`s, it must be in one of them.
    fn set_backup_folder(state: &Session, folder: Option<PathBuf>) -> AppResult<()> {
        Ok(state
            .lib
            .set_backup_folder(folder.as_deref(), state.backup_roots())?)
    }

    /// Queues a backup into a new dated folder in the backup folder.
    /// Returns the job id; the finished job's `detail` is where it went.
    fn back_up_library(state: &Session) -> AppResult<u32> {
        Ok(state.back_up()? as u32)
    }

    /// The backup options, with any the host fixes in their place, and
    /// how backups have gone.
    fn backup_status(state: &Session) -> AppResult<BackupStatus> {
        Ok(state.lib.backup_status(state.backup_config())?)
    }

    /// Saves when backups are made on their own (on a schedule, when a
    /// client closes) and schedules them. Returns the status.
    fn set_backup_options(
        state: &Session,
        backup_options: BackupOptions,
    ) -> AppResult<BackupStatus> {
        state.lib.set_backup_options(&backup_options)?;
        state.schedule_backups()?;
        Ok(state.lib.backup_status(state.backup_config())?)
    }

    /// A client is closing: queues a backup into the backup folder if
    /// backups are made then. Returns the job id.
    fn back_up_on_close(state: &Session) -> AppResult<Option<u32>> {
        Ok(state.back_up_on_close()?.map(|id| id as u32))
    }

    /// The folders in `folder` the backup folder may be, or with `null`,
    /// where to start: the allowed folders, or the home folder.
    fn backup_folder_choices(
        state: &Session,
        folder: Option<PathBuf>,
    ) -> AppResult<PathChoices> {
        Ok(state
            .backup_roots()
            .choices(folder.as_deref(), &home(), Files::None)?)
    }

    /// The folders in `folder`, or with `null`, in the home folder, for
    /// choosing a path a setting keeps (a watched folder, the food
    /// tracker's database) on the library's computer. With `extensions`,
    /// its files too: those with one of them, or all when it is empty.
    fn path_choices(
        _state: &Session,
        folder: Option<PathBuf>,
        extensions: Option<Vec<String>>,
    ) -> AppResult<PathChoices> {
        let files = extensions.as_deref().map_or(Files::None, Files::Ending);
        Ok(FolderRoots::anywhere().choices(folder.as_deref(), &home(), files)?)
    }
}

/// The home folder of the user the host runs as.
fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from)
}
