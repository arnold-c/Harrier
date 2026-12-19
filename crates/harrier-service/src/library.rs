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

/// The folders a library keeps beside its database: original files,
/// plugins and (unless kept elsewhere) chart scripts.
pub(crate) const LIBRARY_FOLDERS: [&str; 3] = ["originals", "plugins", "charts"];

/// The database's files, its write-ahead log and shared memory first.
pub(crate) fn database_files() -> [String; 3] {
    ["-wal", "-shm", ""].map(|suffix| format!("{DATABASE_FILE}{suffix}"))
}

/// Everything Harrier keeps in a library folder, the database last.
pub(crate) fn library_entries() -> Vec<String> {
    LIBRARY_FOLDERS
        .iter()
        .map(|f| f.to_string())
        .chain([crate::ics::FEED_FILE.to_string()])
        .chain(database_files())
        .collect()
}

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

    /// Loads the requested channels (all stored ones when empty), working
    /// out derived ones from their sources.
    pub fn streams(&self, id: ActivityId, channels: &[Channel]) -> Result<Streams> {
        if channels.is_empty() {
            return Ok(harrier_store::streams::load(&self.conn(), id, channels)?);
        }
        let keys: Vec<StreamKey> = channels.iter().map(|c| (*c).into()).collect();
        self.streams_by_key(id, &keys)
    }

    /// Strength sets of an activity.
    pub fn sets(&self, id: ActivityId) -> Result<Vec<RawSet>> {
        Ok(harrier_store::strength::sets(&self.conn(), id)?
            .iter()
            .map(|s| s.to_raw())
            .collect())
    }

    /// Loads the requested channels and fields, working out derived
    /// channels from their sources.
    pub fn streams_by_key(&self, id: ActivityId, keys: &[StreamKey]) -> Result<Streams> {
        let derived: Vec<Channel> = keys
            .iter()
            .filter_map(|k| match k {
                StreamKey::Channel(c) if c.sources().is_some() => Some(*c),
                _ => None,
            })
            .collect();
        let sources: Vec<StreamKey> = derived
            .iter()
            .flat_map(|c| c.sources().unwrap_or_default())
            .map(|c| StreamKey::from(*c))
            .filter(|k| !keys.contains(k))
            .collect();
        let mut s =
            harrier_store::streams::load_keys(&self.conn(), id, &[keys, &sources].concat())?;
        harrier_metrics::derived::add_derived(&mut s, &derived);
        for k in &sources {
            if let StreamKey::Channel(c) = k {
                s.remove(*c);
            }
        }
        Ok(s)
    }

    /// Stored channels, and the derived ones their sources allow.
    pub fn available_channels(&self, id: ActivityId) -> Result<Vec<Channel>> {
        let mut stored = harrier_store::streams::available(&self.conn(), id)?;
        let derived = Channel::ALL.iter().filter(|c| {
            c.sources()
                .is_some_and(|src| src.iter().all(|s| stored.contains(s)))
        });
        stored.extend(derived.copied().collect::<Vec<_>>());
        Ok(stored)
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
    /// A group it was part of is built again without it. A group's
    /// combined activity goes with its group, not here.
    pub fn delete_activity(&self, id: ActivityId) -> Result<()> {
        let stage = activities::stage(&self.conn(), id)?;
        match stage {
            activities::Stage::Library => {
                self.ignore_file_of(id, harrier_store::imports::IgnoreReason::Deleted)?;
            }
            activities::Stage::Group => {
                return Err(ServiceError::Invalid(
                    "delete the group to delete its combined activity".into(),
                ));
            }
            activities::Stage::Review | activities::Stage::MergePreview => {}
        }
        self.regrouping(&[id], || Ok(activities::delete(&self.conn(), id)?))
    }
}
