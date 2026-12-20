//! App state: the open library, the job queue, the folder watchers and
//! the Garmin Connect sync schedule.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use harrier_service::auto_import::AutoImport;
use harrier_service::chart_scripts::{ChartScriptChange, ScriptWatcher};
use harrier_service::food_tracker::FoodTracker;
use harrier_service::garmin::{GarminAccount, GarminSync};
use harrier_service::ics::{CalendarFeed, CalendarFeedStatus, FEED_FILE, FeedServer};
use harrier_service::jobs::{Job, JobProgress, Jobs, ProgressSink};
use harrier_service::schedule::Every;
use harrier_service::watch::{FileWatcher, FolderWatcher};
use harrier_service::{Library, adopt_file, app_dir, default_library_dir, library_override};
use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::{AppHandle, Manager, Runtime};
use tauri_specta::Event;

/// Job progress, emitted for every step and once when a job finishes.
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
pub struct JobsProgress(pub JobProgress);

/// A chart script was saved or deleted in the scripts folder.
#[derive(Debug, Clone, Serialize, Deserialize, Type, Event)]
pub struct ChartScriptChanged(pub ChartScriptChange);

struct EventSink<R: Runtime>(AppHandle<R>);

impl<R: Runtime> ProgressSink for EventSink<R> {
    fn progress(&self, p: JobProgress) {
        let _ = JobsProgress(p).emit(&self.0);
    }
}

pub struct AppState {
    pub lib: Arc<Library>,
    pub jobs: Arc<Jobs>,
    pub watcher: Mutex<Option<FolderWatcher>>,
    pub scripts: Mutex<Option<ScriptWatcher>>,
    pub food: Mutex<Option<FileWatcher>>,
    pub feed: Mutex<Option<FeedServer>>,
    pub garmin: Mutex<Option<Every>>,
}

/// Where the user chose to keep the library, stored outside it.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Location {
    library: Option<PathBuf>,
}

/// The file the chosen library location is kept in.
const LOCATION_FILE: &str = "location.json";

/// `location.json` in `~/Library/Application Support/Harrier`, moved
/// there from Tauri's config folder (named for the bundle id), where
/// earlier versions kept it.
fn location_file<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    let file = app_dir()?.join(LOCATION_FILE);
    Some(match app.path().app_config_dir() {
        Ok(old) => adopt_file(&old.join(LOCATION_FILE), &file),
        Err(_) => file,
    })
}

/// The library folder: `--library <path>` or `HARRIER_LIBRARY` for this
/// launch, else the saved location, else the default.
pub fn library_dir<R: Runtime>(app: &AppHandle<R>) -> PathBuf {
    if let Some(dir) = library_override(std::env::args(), std::env::var_os("HARRIER_LIBRARY")) {
        return dir;
    }
    location_file(app)
        .and_then(|f| std::fs::read_to_string(f).ok())
        .and_then(|s| serde_json::from_str::<Location>(&s).ok())
        .and_then(|l| l.library)
        .or_else(default_library_dir)
        .unwrap_or_else(|| PathBuf::from("harrier-library"))
}

/// Saves a new library location; takes effect after a restart.
pub fn set_library_dir<R: Runtime>(app: &AppHandle<R>, dir: &Path) -> std::io::Result<()> {
    let file = location_file(app).ok_or_else(|| std::io::Error::other("no config dir"))?;
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string(&Location {
        library: Some(dir.to_path_buf()),
    })
    .map_err(std::io::Error::other)?;
    std::fs::write(file, json)
}

impl AppState {
    pub fn open<R: Runtime>(app: &AppHandle<R>) -> Result<Self, String> {
        let dir = library_dir(app);
        let lib =
            Arc::new(Library::open(&dir).map_err(|e| format!("opening {}: {e}", dir.display()))?);
        let jobs = Arc::new(Jobs::start(lib.clone(), Arc::new(EventSink(app.clone()))));
        let state = Self {
            lib,
            jobs,
            watcher: Mutex::new(None),
            scripts: Mutex::new(None),
            food: Mutex::new(None),
            feed: Mutex::new(None),
            garmin: Mutex::new(None),
        };
        // A port in use only leaves the calendar feed unserved.
        if let Ok(feed) = state.lib.calendar_feed() {
            let _ = state.serve_feed(&feed);
        }
        // A merge left mid-preview by the last session is dropped.
        let _ = state.lib.discard_merge_previews();
        // A missing or unwritable scripts folder only disables scripts.
        let _ = state.watch_scripts(app);
        // A missing watched folder only disables the auto-import.
        if let Ok(options) = state.lib.auto_import() {
            let _ = state.watch(&options);
            state.scan(&options);
        }
        // A missing food tracker database only stops its weights coming in.
        if let Ok(options) = state.lib.food_tracker() {
            let _ = state.watch_food(&options);
            state.sync_food(&options);
        }
        // Without a sign-in or the network, Garmin Connect just isn't
        // synced.
        if let Ok(options) = state.lib.garmin_options() {
            state.schedule_garmin(&options);
            state.sync_garmin_if_enabled();
        }
        // Catch up on metrics left stale by a previous session.
        state.jobs.submit(Job::Recompute);
        Ok(state)
    }

    /// (Re)starts watching the chart scripts folder, creating it and its
    /// type files first. Returns the folder.
    pub fn watch_scripts<R: Runtime>(
        &self,
        app: &AppHandle<R>,
    ) -> harrier_service::Result<PathBuf> {
        let folder = self.lib.prepare_charts_folder()?;
        let app = app.clone();
        let watcher = ScriptWatcher::start(&folder, move |change| {
            let _ = ChartScriptChanged(change).emit(&app);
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

    /// Fetches new activities from Garmin Connect now, if signed in.
    /// Returns the job id.
    pub fn sync_garmin_if_signed_in(&self) -> Option<u64> {
        submit_garmin_sync(&self.jobs)
    }

    /// Fetches new activities from Garmin Connect now, if signed in and
    /// automatic sync is on. Returns the job id.
    pub fn sync_garmin_if_enabled(&self) -> Option<u64> {
        let enabled = self.lib.garmin_options().is_ok_and(|o| o.enabled);
        enabled.then(|| self.sync_garmin_if_signed_in()).flatten()
    }

    /// Reads files added to the watched folders while they were not
    /// watched, if the options ask for it. Returns the job id.
    pub fn scan(&self, options: &AutoImport) -> Option<u64> {
        self.lib.scan_job(options).map(|job| self.jobs.submit(job))
    }
}

/// Queues a Garmin Connect sync if there is a sign-in to sync with.
/// Returns the job id.
fn submit_garmin_sync(jobs: &Jobs) -> Option<u64> {
    let signed_in = GarminAccount::default_account().is_ok_and(|a| a.signed_in());
    signed_in.then(|| jobs.submit(Job::SyncGarmin { since: None }))
}
