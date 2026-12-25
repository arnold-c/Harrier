//! The host the commands run in: the open library, the job queue, the
//! chart scripts watcher, backups, and each athlete's integrations (their
//! watched folders, food tracker, calendar feed, Garmin Connect schedule
//! and bike maintenance link). The desktop app and `harrier-server` each
//! open one; clients see it through a [`Session`] for their athlete.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use harrier_core::AthleteId;
use harrier_service::Library;
use harrier_service::backup::{BackupConfig, BackupOptions, MadeBackup};
use harrier_service::bike_link::Syncer;
use harrier_service::chart_scripts::{ChartScriptChange, ScriptWatcher};
use harrier_service::folder_roots::FolderRoots;
use harrier_service::ics::FeedServer;
use harrier_service::jobs::{AthleteJobs, Job, JobProgress, Jobs, ProgressSink};
use harrier_service::schedule::{Cron, Every};
use harrier_service::watch::{FileWatcher, FolderWatcher};

use crate::lock::LibraryLock;
use crate::{AppError, AppResult, Session};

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

/// What runs for one athlete while the host is open, as their options
/// ask: each is there while on.
#[derive(Default)]
pub(crate) struct Integrations {
    pub(crate) watcher: Option<FolderWatcher>,
    pub(crate) food: Option<FileWatcher>,
    pub(crate) feed: Option<FeedServer>,
    pub(crate) garmin: Option<Every>,
    /// Syncs the bike maintenance link while it is on.
    pub(crate) bike_link: Option<Syncer>,
}

pub struct Host {
    /// The library as opened, seen as the athlete used most recently
    /// then; library-wide work (backups, chart scripts) uses it.
    pub lib: Arc<Library>,
    /// The job queue, queueing for `lib`'s athlete.
    pub jobs: AthleteJobs,
    pub(crate) events: Arc<dyn Events>,
    scripts: Mutex<Option<ScriptWatcher>>,
    /// Each athlete's integrations.
    integrations: Mutex<HashMap<AthleteId, Integrations>>,
    /// The athletes whose start-up work has been done: re-reading,
    /// metrics, and catching up their integrations.
    started: Mutex<HashSet<AthleteId>>,
    /// What the host fixes about backups: nothing in the app;
    /// harrier-server's backup roots, schedule and on-close choice.
    backup: BackupConfig,
    /// Backs up on the backup schedule while there is one.
    backup_timer: Mutex<Option<Cron>>,
    /// Held while the host is open; dropped last.
    _lock: LibraryLock,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl Host {
    /// Locks and opens the library in `dir`, starts the job queue, starts
    /// every athlete's integrations their options ask for, and does the
    /// start-up work of the athlete used most recently. Fails when another
    /// app or server has the library open.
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
            scripts: Mutex::new(None),
            integrations: Mutex::new(HashMap::new()),
            started: Mutex::new(HashSet::new()),
            backup: BackupConfig::default(),
            backup_timer: Mutex::new(None),
            _lock: lock,
        };
        host.start();
        Ok(host)
    }

    /// The host as a client sees it with `athlete` open, or by default the
    /// athlete used most recently.
    pub fn session(&self, athlete: Option<AthleteId>) -> AppResult<Session<'_>> {
        let athlete = match athlete {
            Some(id) if self.lib.has_athlete(id)? => id,
            Some(id) => {
                return Err(AppError {
                    message: format!("the library has no athlete {id}; choose another"),
                });
            }
            None => self.lib.most_recent_athlete()?,
        };
        Ok(Session::new(self, athlete))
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
        let mut timer = lock(&self.backup_timer);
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
        // A merge left mid-preview by the last session is dropped.
        let _ = self.lib.discard_merge_previews();
        // A missing or unwritable scripts folder only disables scripts.
        let _ = self.watch_scripts();
        // A schedule that doesn't read only stops scheduled backups.
        let _ = self.schedule_backups();
        for athlete in self.lib.athletes().unwrap_or_default() {
            Session::new(self, athlete.id).start_integrations();
        }
        Session::new(self, self.lib.athlete()).start_up();
    }

    /// Records that `athlete`'s start-up work is done; false when it was
    /// already.
    pub(crate) fn mark_started(&self, athlete: AthleteId) -> bool {
        lock(&self.started).insert(athlete)
    }

    /// Runs `f` on `athlete`'s integrations.
    pub(crate) fn with_integrations<T>(
        &self,
        athlete: AthleteId,
        f: impl FnOnce(&mut Integrations) -> T,
    ) -> T {
        f(lock(&self.integrations).entry(athlete).or_default())
    }

    /// Stops a removed athlete's integrations.
    pub(crate) fn forget_athlete(&self, athlete: AthleteId) {
        let gone = lock(&self.integrations).remove(&athlete);
        lock(&self.started).remove(&athlete);
        drop(gone);
    }

    /// Queues the work done for an athlete at start-up (re-reading files
    /// older readers read, metrics, places) for every athlete. Returns the
    /// job ids.
    pub fn recompute_every_athlete(&self) -> harrier_service::Result<Vec<u64>> {
        Ok(self
            .lib
            .athletes()?
            .into_iter()
            .map(|a| self.jobs.for_athlete(a.id).submit(Job::Recompute))
            .collect())
    }

    /// (Re)starts watching the chart scripts folder, creating it and its
    /// type files first. Returns the folder.
    pub fn watch_scripts(&self) -> harrier_service::Result<PathBuf> {
        let folder = self.lib.prepare_charts_folder()?;
        let events = self.events.clone();
        let watcher = ScriptWatcher::start(&folder, move |change| {
            events.chart_script_changed(change);
        })?;
        *lock(&self.scripts) = Some(watcher);
        Ok(folder)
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
