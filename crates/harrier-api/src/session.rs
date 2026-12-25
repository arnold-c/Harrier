//! The host as one client sees it: the athlete it has open. Commands run
//! in a session, so `state.lib` and `state.jobs` are that athlete's, as
//! are the integrations its methods start and stop, while library-wide
//! things (backups, the chart scripts watcher) are the host's, through
//! `Deref`.

use std::ops::Deref;
use std::sync::Arc;

use harrier_core::AthleteId;
use harrier_service::Library;
use harrier_service::auto_import::AutoImport;
use harrier_service::bike_link::{HttpLink, Syncer};
use harrier_service::food_tracker::FoodTracker;
use harrier_service::garmin::GarminSync;
use harrier_service::ics::{CalendarFeed, CalendarFeedStatus, FEED_FILE, FeedServer};
use harrier_service::jobs::{AthleteJobs, Job};
use harrier_service::schedule::Every;
use harrier_service::watch::{FileWatcher, FolderWatcher};
use specta::Types;
use specta::datatype::DataType;
use specta::function::FunctionArg;

use crate::Host;

pub struct Session<'a> {
    host: &'a Host,
    /// The athlete's view of the library.
    pub lib: Arc<Library>,
    /// The job queue, queueing for the athlete.
    pub jobs: AthleteJobs,
}

impl<'a> Session<'a> {
    pub(crate) fn new(host: &'a Host, athlete: AthleteId) -> Self {
        Self {
            host,
            lib: Arc::new(host.lib.for_athlete(athlete)),
            jobs: host.jobs.for_athlete(athlete),
        }
    }

    /// The host the session is of.
    pub fn host(&self) -> &'a Host {
        self.host
    }

    fn athlete(&self) -> AthleteId {
        self.lib.athlete()
    }

    /// Starts the athlete's integrations their options ask for: watching
    /// their folders and food tracker, serving their calendar feed,
    /// syncing Garmin Connect on a schedule, and the bike maintenance
    /// link (which checks its own options before every sync).
    pub(crate) fn start_integrations(&self) {
        // A port in use only leaves the calendar feed unserved.
        if let Ok(feed) = self.lib.calendar_feed() {
            let _ = self.serve_feed(&feed);
        }
        // A missing watched folder only disables the auto-import.
        if let Ok(options) = self.lib.auto_import() {
            let _ = self.watch(&options);
        }
        // A missing food tracker database only stops its weights coming in.
        if let Ok(options) = self.lib.food_tracker() {
            let _ = self.watch_food(&options);
        }
        if let Ok(options) = self.lib.garmin_options() {
            self.schedule_garmin(&options);
        }
        let syncer = Syncer::start(self.lib.clone(), Box::new(HttpLink::default()));
        self.host
            .with_integrations(self.athlete(), |i| i.bike_link = Some(syncer));
    }

    /// Does the athlete's start-up work, once while the host is open: reads
    /// what came in while it was closed (new files in their folders, the
    /// food tracker, Garmin Connect) and catches up re-reading files older
    /// readers read and metrics left stale. Done for the athlete a client
    /// opens, so other athletes' data waits until they are opened, or a
    /// recompute of every athlete is asked for.
    pub fn start_up(&self) {
        if !self.host.mark_started(self.athlete()) {
            return;
        }
        if let Ok(options) = self.lib.auto_import() {
            self.scan(&options);
        }
        if let Ok(options) = self.lib.food_tracker() {
            self.sync_food(&options);
        }
        self.sync_garmin_if_enabled();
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
        self.host.with_integrations(self.athlete(), |i| {
            if let Some(syncer) = &i.bike_link {
                syncer.nudge();
            }
        });
    }

    /// Watches the athlete's auto-import folders, or stops watching when
    /// it is off or has none. Folders overlapping the library are left
    /// out.
    pub fn watch(&self, options: &AutoImport) -> harrier_service::Result<()> {
        self.host
            .with_integrations(self.athlete(), |i| i.watcher = None);
        let folders = self.lib.watched_folders(options);
        if !folders.is_empty() {
            let watcher = FolderWatcher::start(&folders, self.jobs.clone(), options.mode())?;
            self.host
                .with_integrations(self.athlete(), |i| i.watcher = Some(watcher));
        }
        Ok(())
    }

    /// Watches the athlete's food tracker database, syncing its weights
    /// whenever it changes, or stops watching when the tracker is off.
    pub fn watch_food(&self, options: &FoodTracker) -> harrier_service::Result<()> {
        self.host
            .with_integrations(self.athlete(), |i| i.food = None);
        if let Some(path) = options.watched() {
            let jobs = self.jobs.clone();
            let watcher = FileWatcher::start(path, move || {
                jobs.submit(Job::SyncFoodTracker);
            })?;
            self.host
                .with_integrations(self.athlete(), |i| i.food = Some(watcher));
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

    /// Serves the athlete's calendar feed as `feed` asks, or stops serving
    /// it.
    pub fn serve_feed(&self, feed: &CalendarFeed) -> harrier_service::Result<Option<u16>> {
        self.host
            .with_integrations(self.athlete(), |i| i.feed = None);
        if !(feed.enabled && feed.serve) {
            return Ok(None);
        }
        let server = FeedServer::start(self.lib.clone(), feed.port, feed.lan)?;
        let port = server.port();
        self.host
            .with_integrations(self.athlete(), |i| i.feed = Some(server));
        Ok(Some(port))
    }

    /// The feed options with its file, and its URL while served.
    pub fn feed_status(&self, feed: CalendarFeed, error: Option<String>) -> CalendarFeedStatus {
        let port = self
            .host
            .with_integrations(self.athlete(), |i| i.feed.as_ref().map(|s| s.port()));
        CalendarFeedStatus {
            path: self.lib.calendar_feed_path(&feed).display().to_string(),
            url: port.map(|p| format!("http://localhost:{p}/{FEED_FILE}")),
            error,
            feed,
        }
    }

    /// Syncs Garmin Connect for the athlete every so often as the options
    /// say, or stops when automatic sync is off.
    pub fn schedule_garmin(&self, options: &GarminSync) {
        let every = options.every().map(|interval| {
            let (lib, jobs) = (self.lib.clone(), self.jobs.clone());
            Every::start(interval, move || {
                submit_garmin_sync(&lib, &jobs);
            })
        });
        self.host
            .with_integrations(self.athlete(), |i| i.garmin = every);
    }

    /// Fetches new activities from Garmin Connect now, if the athlete has a
    /// key. Returns the job id.
    pub fn sync_garmin_if_connected(&self) -> Option<u64> {
        submit_garmin_sync(&self.lib, &self.jobs)
    }

    /// Fetches new activities from Garmin Connect now, if there is a key and
    /// the athlete's automatic sync is on. Returns the job id.
    pub fn sync_garmin_if_enabled(&self) -> Option<u64> {
        let enabled = self.lib.garmin_options().is_ok_and(|o| o.enabled);
        enabled.then(|| self.sync_garmin_if_connected()).flatten()
    }

    /// Reads files added to the athlete's watched folders while they were
    /// not watched, if the options ask for it. Returns the job id.
    pub fn scan(&self, options: &AutoImport) -> Option<u64> {
        self.lib.scan_job(options).map(|job| self.jobs.submit(job))
    }
}

impl Deref for Session<'_> {
    type Target = Host;

    fn deref(&self) -> &Host {
        self.host
    }
}

/// Commands take the session first; it is not one of their arguments in
/// the typed bindings.
impl FunctionArg for &Session<'_> {
    fn to_datatype(_: &mut Types) -> Option<DataType> {
        None
    }
}

/// Queues a Garmin Connect sync if the athlete has a key to sync with.
/// Returns the job id.
fn submit_garmin_sync(lib: &Library, jobs: &AthleteJobs) -> Option<u64> {
    let connected = lib.garmin_account().is_ok_and(|a| a.connected());
    connected.then(|| jobs.submit(Job::SyncGarmin { since: None }))
}
