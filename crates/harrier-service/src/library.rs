use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};

use harrier_core::{
    Activity, ActivityId, AthleteId, Channel, FieldInfo, Lap, RawSet, StreamKey, Streams,
};
use harrier_metrics::Registry;
use harrier_store::activities::{self, ActivityFilter, ActivityPatch};
use harrier_store::{Connection, DEFAULT_ATHLETE};

use crate::{Result, ServiceError};

/// File name of the database inside a library folder.
pub const DATABASE_FILE: &str = "harrier.db";

/// The macOS bundle identifier, which also names the data folder.
pub const BUNDLE_ID: &str = "io.github.arnold-c.harrier";

/// A library folder given on launch: `--library <path>` (or
/// `--library=<path>`) in `args`, else the `HARRIER_LIBRARY` variable.
/// Shared by the CLI and the app so both are pointed the same way.
pub fn library_override(
    args: impl IntoIterator<Item = String>,
    env: Option<std::ffi::OsString>,
) -> Option<PathBuf> {
    let mut args = args.into_iter();
    while let Some(a) = args.next() {
        if a == "--library" {
            return args.next().map(PathBuf::from);
        }
        if let Some(p) = a.strip_prefix("--library=") {
            return Some(PathBuf::from(p));
        }
    }
    env.filter(|v| !v.is_empty()).map(PathBuf::from)
}

/// `~/Library/Application Support/<bundle id>`, the app's data folder.
pub fn default_library_dir() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(
        PathBuf::from(home)
            .join("Library/Application Support")
            .join(BUNDLE_ID),
    )
}

/// One data folder: the database and the original files.
pub struct Library {
    root: PathBuf,
    conn: Mutex<Connection>,
    athlete: AthleteId,
    pub(crate) registry: RwLock<Arc<Registry>>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn library_override_prefers_the_argument() {
        assert_eq!(
            library_override(args(&["app", "--library", "/a"]), Some("/b".into())),
            Some("/a".into())
        );
        assert_eq!(
            library_override(args(&["app", "--library=/a"]), None),
            Some("/a".into())
        );
        assert_eq!(
            library_override(args(&["app"]), Some("/b".into())),
            Some("/b".into())
        );
        assert_eq!(library_override(args(&["app"]), Some("".into())), None);
        assert_eq!(library_override(args(&["app", "--library"]), None), None);
    }
}

impl Library {
    /// Opens or creates the library in `root`.
    pub fn open(root: &Path) -> Result<Self> {
        std::fs::create_dir_all(root)
            .map_err(|e| ServiceError::Io(root.display().to_string(), e))?;
        let conn = harrier_store::open(&root.join(DATABASE_FILE))?;
        let lib = Self {
            root: root.to_path_buf(),
            conn: Mutex::new(conn),
            athlete: DEFAULT_ATHLETE,
            registry: RwLock::new(Arc::new(Registry::builtin())),
        };
        lib.reload_registry()?;
        lib.seed_builtin_pages()?;
        Ok(lib)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn athlete(&self) -> AthleteId {
        self.athlete
    }

    /// Locks the connection. Keep the guard short-lived.
    pub fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn list_activities(&self, filter: &ActivityFilter) -> Result<Vec<Activity>> {
        Ok(activities::list(&self.conn(), self.athlete, filter)?)
    }

    pub fn activity(&self, id: ActivityId) -> Result<Activity> {
        Ok(activities::get(&self.conn(), id)?)
    }

    pub fn laps(&self, id: ActivityId) -> Result<Vec<Lap>> {
        Ok(activities::laps(&self.conn(), id)?)
    }

    /// Loads the requested channels (all when empty).
    pub fn streams(&self, id: ActivityId, channels: &[Channel]) -> Result<Streams> {
        Ok(harrier_store::streams::load(&self.conn(), id, channels)?)
    }

    /// Strength sets of an activity.
    pub fn sets(&self, id: ActivityId) -> Result<Vec<RawSet>> {
        Ok(harrier_store::strength::sets(&self.conn(), id)?
            .iter()
            .map(|s| s.to_raw())
            .collect())
    }

    /// Loads the requested channels and fields.
    pub fn streams_by_key(&self, id: ActivityId, keys: &[StreamKey]) -> Result<Streams> {
        Ok(harrier_store::streams::load_keys(&self.conn(), id, keys)?)
    }

    pub fn available_channels(&self, id: ActivityId) -> Result<Vec<Channel>> {
        Ok(harrier_store::streams::available(&self.conn(), id)?)
    }

    /// The fields kept from the activity's file, by key.
    pub fn available_fields(&self, id: ActivityId) -> Result<Vec<FieldInfo>> {
        Ok(harrier_store::streams::available_fields(&self.conn(), id)?)
    }

    pub fn update_activity(&self, id: ActivityId, patch: &ActivityPatch) -> Result<Activity> {
        Ok(activities::update(&self.conn(), id, patch)?)
    }

    /// Deletes the activity and its streams, laps and sets. The original file
    /// stays in the store so it can be re-imported by hand; the auto-import
    /// does not offer a deleted library activity's file again.
    pub fn delete_activity(&self, id: ActivityId) -> Result<()> {
        if activities::stage(&self.conn(), id)? == activities::Stage::Library {
            self.ignore_file_of(id, harrier_store::imports::IgnoreReason::Deleted)?;
        }
        Ok(activities::delete(&self.conn(), id)?)
    }
}
