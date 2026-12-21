//! App state: the host `harrier-api` runs the commands in, with its events
//! sent to the window, and where the library is kept.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use harrier_api::{Events, Host};
use harrier_service::chart_scripts::ChartScriptChange;
use harrier_service::jobs::JobProgress;
use harrier_service::{adopt_file, app_dir, default_library_dir, library_override};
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

/// Sends the host's events to the window.
struct WindowEvents<R: Runtime>(AppHandle<R>);

impl<R: Runtime> Events for WindowEvents<R> {
    fn job_progress(&self, progress: JobProgress) {
        let _ = JobsProgress(progress).emit(&self.0);
    }

    fn chart_script_changed(&self, change: ChartScriptChange) {
        let _ = ChartScriptChanged(change).emit(&self.0);
    }
}

pub struct AppState {
    pub host: Arc<Host>,
}

impl AppState {
    pub fn open<R: Runtime>(app: &AppHandle<R>) -> Result<Self, String> {
        let host = Host::open(&library_dir(app), Arc::new(WindowEvents(app.clone())))?;
        Ok(Self {
            host: Arc::new(host),
        })
    }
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
