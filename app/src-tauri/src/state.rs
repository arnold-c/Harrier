//! App state: the open library, the job queue and the folder watchers.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use harrier_service::auto_import::AutoImport;
use harrier_service::chart_scripts::{ChartScriptChange, ScriptWatcher};
use harrier_service::jobs::{Job, JobProgress, Jobs, ProgressSink};
use harrier_service::watch::FolderWatcher;
use harrier_service::{Library, default_library_dir, library_override};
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
}

/// Where the user chose to keep the library, stored outside it.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Location {
    library: Option<PathBuf>,
}

fn location_file<R: Runtime>(app: &AppHandle<R>) -> Option<PathBuf> {
    app.path()
        .app_config_dir()
        .ok()
        .map(|d| d.join("location.json"))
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
        .or_else(|| app.path().app_data_dir().ok())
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
        };
        // A merge left mid-preview by the last session is dropped.
        let _ = state.lib.discard_merge_previews();
        // A missing or unwritable scripts folder only disables scripts.
        let _ = state.watch_scripts(app);
        // A missing watched folder only disables the auto-import.
        if let Ok(options) = state.lib.auto_import() {
            let _ = state.watch(&options);
            if options.scan_on_start {
                state.scan(&options);
            }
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
                options.review,
            )?);
        }
        Ok(())
    }

    /// Reads files added to the watched folders while they were not
    /// watched. Returns the job id, if there are folders.
    pub fn scan(&self, options: &AutoImport) -> Option<u64> {
        let folders = self.lib.watched_folders(options);
        (!folders.is_empty()).then(|| {
            self.jobs.submit(Job::AutoImport {
                paths: folders,
                review: options.review,
            })
        })
    }
}
