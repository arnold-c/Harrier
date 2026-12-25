//! The host the commands run in: the open library, the job queue, the
//! folder watchers, the calendar feed server and the Garmin Connect sync
//! schedule. The desktop app and `harrier-server` each open one.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use harrier_service::Library;
use harrier_service::auto_import::AutoImport;
use harrier_service::backup::{BackupConfig, BackupOptions, MadeBackup};
use harrier_service::bike_link::{HttpLink, Syncer};
use harrier_service::chart_scripts::{ChartScriptChange, ScriptWatcher};
use harrier_service::folder_roots::FolderRoots;
use harrier_service::food_tracker::FoodTracker;
use harrier_service::garmin::{GarminAccount, GarminSync};
use harrier_service::ics::{CalendarFeed, CalendarFeedStatus, FEED_FILE, FeedServer};
use harrier_service::jobs::{AthleteJobs, Job, JobProgress, Jobs, ProgressSink};
use harrier_service::schedule::{Cron, Every};
use harrier_service::watch::{FileWatcher, FolderWatcher};
use specta::Types;
use specta::datatype::DataType;
use specta::function::FunctionArg;

use crate::lock::LibraryLock;

/// How long to wait for another process to let go of the library, such as
/// the app's previous process while it restarts.
const LOCK_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

/// Where the host's events go: the app's window, or the server's open
/// pages.
pub trait Events: Send + Sync {
    /// Job progress, for every step and once when a job finishes.
    fn job_progress(&self, progress: JobProgress);
    /// A chart script was saved or deleted in the scripts folder.
    fn chart_script_changed(&self, change: ChartScriptChange);
}

struct ProgressEvents(Arc<dyn Events>);

impl ProgressSink for ProgressEvents {
    fn progress(&self, p: JobProgress) {
        self.0.job_progress(p);
    }
}

pub struct Host {
    pub lib: Arc<Library>,
    /// The job queue, queueing for `lib`'s athlete.
    pub jobs: AthleteJobs,
    events: Arc<dyn Events>,
    watcher: Mutex<Option<FolderWatcher>>,
    scripts: Mutex<Option<ScriptWatcher>>,
    food: Mutex<Option<FileWatcher>>,
    feed: Mutex<Option<FeedServer>>,
    garmin: Mutex<Option<Every>>,
    /// Syncs the bike maintenance link while it is on.
    bike_link: Mutex<Option<Syncer>>,
    /// What the host fixes about backups: nothing in the app;
    /// harrier-server's backup roots, schedule and on-close choice.
    backup: BackupConfig,
    /// Backs up on the backup schedule while there is one.
    backup_timer: Mutex<Option<Cron>>,
    /// Held while the host is open; dropped last.
    _lock: LibraryLock,
}

/// Commands take the host first; it is not one of their arguments in the
/// typed bindings.
impl FunctionArg for &Host {
    fn to_datatype(_: &mut Types) -> Option<DataType> {
        None
    }
}

impl Host {
    /// Locks and opens the library in `dir`, starts the job queue, and
    /// starts the watchers, the feed and the schedule its options ask for.
    /// Fails when another app or server has the library open.
    pub fn open(dir: &Path, events: Arc<dyn Events>) -> Result<Self, String> {
        let lock = LibraryLock::acquire(dir, LOCK_WAIT)?;
        let lib =
            Arc::new(Library::open(dir).map_err(|e| format!("opening {}: {e}", dir.display()))?);
        let queue = Jobs::start(lib.clone(), Arc::new(ProgressEvents(events.clone())));
        let jobs = AthleteJobs::new(Arc::new(queue), lib.athlete());
        let host = Self {
            lib,
            jobs,
            events,
            watcher: Mutex::new(None),
            scripts: Mutex::new(None),
            food: Mutex::new(None),
            feed: Mutex::new(None),
            garmin: Mutex::new(None),
            bike_link: Mutex::new(None),
            backup: BackupConfig::default(),
            backup_timer: Mutex::new(None),
            _lock: lock,
        };
        host.start();
        Ok(host)
    }

    /// Fixes what `config` says about backups, in place of the library's
    /// settings, and backs up on the schedule that results.
    pub fn with_backup_config(mut self, config: BackupConfig) -> Self {
        self.backup = config;
        let _ = self.schedule_backups();
        self
    }

    /// What the host fixes about backups.
    pub fn backup_config(&self) -> &BackupConfig {
        &self.backup
    }

    /// The folders the backup folder may be in.
    pub fn backup_roots(&self) -> &FolderRoots {
        &self.backup.roots
    }

    /// The backup options in effect: the library's, with the host's in
    /// their place.
    pub fn backup_options(&self) -> harrier_service::Result<BackupOptions> {
        Ok(self.backup.apply(self.lib.backup_options()?))
    }

    /// Backs up on the schedule in effect, or stops when there is none.
    pub fn schedule_backups(&self) -> harrier_service::Result<()> {
        let mut timer = self.backup_timer.lock().unwrap_or_else(|p| p.into_inner());
        *timer = None;
        if let Some(schedule) = self.backup_options()?.cron()? {
            let (lib, jobs, config) = (self.lib.clone(), self.jobs.clone(), self.backup.clone());
            *timer = Some(Cron::start(schedule, move || {
                let _ = back_up_unattended(&lib, &jobs, &config);
            }));
        }
        Ok(())
    }

    /// Queues a backup into the backup folder. Returns the job id.
    pub fn back_up(&self) -> harrier_service::Result<u64> {
        submit_backup(&self.lib, &self.jobs, &self.backup)
    }

    /// Queues a backup into the backup folder if backups are made when a
    /// client closes. Returns the job id. One that can't start (no folder,
    /// one outside the allowed folders) fails here, and is reported to
    /// every client as a failed backup and recorded as the last.
    pub fn back_up_on_close(&self) -> harrier_service::Result<Option<u64>> {
        if !self.backup_options()?.on_close {
            return Ok(None);
        }
        back_up_unattended(&self.lib, &self.jobs, &self.backup).map(Some)
    }

    /// Backs up into the backup folder at once, before the app quits, if
    /// backups are made when a client closes, keeping as many as the
    /// options say. Returns the backup.
    pub fn back_up_now_on_close(&self) -> harrier_service::Result<Option<MadeBackup>> {
        let options = self.backup_options()?;
        if !options.on_close {
            return Ok(None);
        }
        let made = self
            .lib
            .checked_backup_folder(&self.backup.roots)
            .and_then(|folder| self.lib.back_up_into(&folder, options.keep, &mut |_, _| {}));
        let why = made.as_ref().map_err(ToString::to_string);
        self.lib
            .record_backup(why.as_ref().copied().map_err(String::as_str))?;
        made.map(Some)
    }

    fn start(&self) {
        // A port in use only leaves the calendar feed unserved.
        if let Ok(feed) = self.lib.calendar_feed() {
            let _ = self.serve_feed(&feed);
        }
        // A merge left mid-preview by the last session is dropped.
        let _ = self.lib.discard_merge_previews();
        // A missing or unwritable scripts folder only disables scripts.
        let _ = self.watch_scripts();
        // A missing watched folder only disables the auto-import.
        if let Ok(options) = self.lib.auto_import() {
            let _ = self.watch(&options);
            self.scan(&options);
        }
        // A missing food tracker database only stops its weights coming in.
        if let Ok(options) = self.lib.food_tracker() {
            let _ = self.watch_food(&options);
            self.sync_food(&options);
        }
        // A schedule that doesn't read only stops scheduled backups.
        let _ = self.schedule_backups();
        // Without a key or the network, Garmin Connect just isn't
        // synced.
        if let Ok(options) = self.lib.garmin_options() {
            self.schedule_garmin(&options);
            self.sync_garmin_if_enabled();
        }
        // The link checks its own options before every sync.
        *self.bike_link.lock().unwrap_or_else(|p| p.into_inner()) = Some(Syncer::start(
            self.lib.clone(),
            Box::new(HttpLink::default()),
        ));
        // Catch up on metrics left stale by a previous session.
        self.jobs.submit(Job::Recompute);
    }

    /// Syncs the bike maintenance link soon, if it sends changes at once,
    /// such as after the rider changed a bike.
    pub fn equipment_changed(&self) {
        if self.lib.bike_link_sends_at_once() {
            self.sync_bike_link_now();
        }
    }

    /// Syncs the bike maintenance link soon, whatever its batching.
    pub fn sync_bike_link_now(&self) {
        if let Some(syncer) = &*self.bike_link.lock().unwrap_or_else(|p| p.into_inner()) {
            syncer.nudge();
        }
    }

    /// (Re)starts watching the chart scripts folder, creating it and its
    /// type files first. Returns the folder.
    pub fn watch_scripts(&self) -> harrier_service::Result<PathBuf> {
        let folder = self.lib.prepare_charts_folder()?;
        let events = self.events.clone();
        let watcher = ScriptWatcher::start(&folder, move |change| {
            events.chart_script_changed(change);
        })?;
        *self.scripts.lock().unwrap_or_else(|p| p.into_inner()) = Some(watcher);
        Ok(folder)
    }

    /// Watches the auto-import's folders, or stops watching when it is
    /// off or has none. Folders overlapping the library are left out.
    pub fn watch(&self, options: &AutoImport) -> harrier_service::Result<()> {
        let mut w = self.watcher.lock().unwrap_or_else(|p| p.into_inner());
        *w = None;
        let folders = self.lib.watched_folders(options);
        if !folders.is_empty() {
            *w = Some(FolderWatcher::start(
                &folders,
                self.jobs.clone(),
                options.mode(),
            )?);
        }
        Ok(())
    }

    /// Watches the food tracker's database, syncing its weights whenever
    /// it changes, or stops watching when the tracker is off.
    pub fn watch_food(&self, options: &FoodTracker) -> harrier_service::Result<()> {
        let mut w = self.food.lock().unwrap_or_else(|p| p.into_inner());
        *w = None;
        if let Some(path) = options.watched() {
            let jobs = self.jobs.clone();
            *w = Some(FileWatcher::start(path, move || {
                jobs.submit(Job::SyncFoodTracker);
            })?);
        }
        Ok(())
    }

    /// Reads the food tracker's database now, if it is on. Returns the
    /// job id.
    pub fn sync_food(&self, options: &FoodTracker) -> Option<u64> {
        options
            .watched()
            .map(|_| self.jobs.submit(Job::SyncFoodTracker))
    }

    /// Serves the calendar feed as `feed` asks, or stops serving it.
    pub fn serve_feed(&self, feed: &CalendarFeed) -> harrier_service::Result<Option<u16>> {
        let mut server = self.feed.lock().unwrap_or_else(|p| p.into_inner());
        *server = None;
        if !(feed.enabled && feed.serve) {
            return Ok(None);
        }
        let s = FeedServer::start(self.lib.clone(), feed.port, feed.lan)?;
        let port = s.port();
        *server = Some(s);
        Ok(Some(port))
    }

    /// The feed options with its file, and its URL while served.
    pub fn feed_status(&self, feed: CalendarFeed, error: Option<String>) -> CalendarFeedStatus {
        let port = self
            .feed
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
            .map(|s| s.port());
        CalendarFeedStatus {
            path: self.lib.calendar_feed_path(&feed).display().to_string(),
            url: port.map(|p| format!("http://localhost:{p}/{FEED_FILE}")),
            error,
            feed,
        }
    }

    /// Syncs Garmin Connect every so often as the options say, or stops
    /// when automatic sync is off.
    pub fn schedule_garmin(&self, options: &GarminSync) {
        let mut every = self.garmin.lock().unwrap_or_else(|p| p.into_inner());
        *every = None;
        if let Some(interval) = options.every() {
            let jobs = self.jobs.clone();
            *every = Some(Every::start(interval, move || {
                submit_garmin_sync(&jobs);
            }));
        }
    }

    /// Fetches new activities from Garmin Connect now, if there is a key.
    /// Returns the job id.
    pub fn sync_garmin_if_connected(&self) -> Option<u64> {
        submit_garmin_sync(&self.jobs)
    }

    /// Fetches new activities from Garmin Connect now, if there is a key and
    /// automatic sync is on. Returns the job id.
    pub fn sync_garmin_if_enabled(&self) -> Option<u64> {
        let enabled = self.lib.garmin_options().is_ok_and(|o| o.enabled);
        enabled.then(|| self.sync_garmin_if_connected()).flatten()
    }

    /// Reads files added to the watched folders while they were not
    /// watched, if the options ask for it. Returns the job id.
    pub fn scan(&self, options: &AutoImport) -> Option<u64> {
        self.lib.scan_job(options).map(|job| self.jobs.submit(job))
    }
}

/// Queues a backup into the backup folder, which must be set and in the
/// allowed folders, keeping as many as the options in effect say.
/// Returns the job id.
fn submit_backup(
    lib: &Library,
    jobs: &AthleteJobs,
    config: &BackupConfig,
) -> harrier_service::Result<u64> {
    let folder = lib.checked_backup_folder(&config.roots)?;
    let keep = config.apply(lib.backup_options()?).keep;
    Ok(jobs.submit(Job::Backup {
        folder,
        dated: true,
        keep,
    }))
}

/// Queues a backup that runs on its own (on a schedule, when a client
/// closes). One that can't start is queued as refused, so it is recorded
/// and every client hears it failed, as for one that fails part way;
/// the error is returned too.
fn back_up_unattended(
    lib: &Library,
    jobs: &AthleteJobs,
    config: &BackupConfig,
) -> harrier_service::Result<u64> {
    submit_backup(lib, jobs, config).inspect_err(|e| {
        jobs.submit(Job::BackupRefused { why: e.to_string() });
    })
}

/// Queues a Garmin Connect sync if there is a key to sync with.
/// Returns the job id.
fn submit_garmin_sync(jobs: &AthleteJobs) -> Option<u64> {
    let connected = GarminAccount::default_account().is_ok_and(|a| a.connected());
    connected.then(|| jobs.submit(Job::SyncGarmin { since: None }))
}
