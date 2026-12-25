use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, RwLock};

use harrier_core::{
    Activity, ActivityId, AthleteId, Channel, FieldInfo, Lap, RawSet, StreamKey, Streams,
};
use harrier_metrics::Registry;
use harrier_store::activities::{self, ActivityFilter, ActivityPatch};
use harrier_store::{Connection, DEFAULT_ATHLETE};

use crate::edits::{EditsView, pinned};
use crate::processing::{StreamProcessing, StreamView};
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

/// The macOS bundle identifier (`identifier` in `tauri.conf.json`). Tauri
/// names its own folders after it; Harrier's files used to live in
/// `~/Library/Application Support/<bundle id>` and are moved to
/// [`app_dir`] when found there.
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

/// The default library folder's name in `~/Library/Application Support`.
/// It used to be the bundle id, `BUNDLE_ID`.
pub(crate) const DEFAULT_FOLDER: &str = "Harrier";

/// `~/Library/Application Support`.
pub(crate) fn application_support() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").filter(|h| !h.is_empty())?;
    Some(PathBuf::from(home).join("Library/Application Support"))
}

/// `~/Library/Application Support/Harrier`: the default library, and the
/// app's own files beside it (where the library is, the Garmin Connect
/// key), which are none of a library's entries, so backups and
/// resets leave them alone.
pub fn app_dir() -> Option<PathBuf> {
    Some(application_support()?.join(DEFAULT_FOLDER))
}

/// `new`, moving the file at `old` there first when there is none at
/// `new`; `old` should the move fail. For files earlier versions kept
/// elsewhere.
pub fn adopt_file(old: &Path, new: &Path) -> PathBuf {
    if new.exists() || !old.is_file() {
        return new.to_path_buf();
    }
    let moved = new
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|_| std::fs::rename(old, new));
    if moved.is_ok() {
        new.to_path_buf()
    } else {
        old.to_path_buf()
    }
}

/// `~/Library/Application Support/Harrier`, the default library folder,
/// moving a library there from the old default folder first.
pub fn default_library_dir() -> Option<PathBuf> {
    Some(adopt_default_dir(&application_support()?))
}

/// The default library folder in `support`. A library in the old default
/// folder (named for the bundle id) moves there when the new one holds
/// none; only the library's entries move, as Tauri keeps its own files in
/// that folder too. Should the move fail before the database moved, the
/// library is used where it is.
fn adopt_default_dir(support: &Path) -> PathBuf {
    let dir = support.join(DEFAULT_FOLDER);
    let old = support.join(BUNDLE_ID);
    if dir.join(DATABASE_FILE).exists() || !old.join(DATABASE_FILE).is_file() {
        return dir;
    }
    let _ = move_entries(&old, &dir);
    if dir.join(DATABASE_FILE).is_file() {
        dir
    } else {
        old
    }
}

/// Moves a library's entries from `from` to `to`, the database last.
fn move_entries(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for name in library_entries() {
        let src = from.join(&name);
        if src.exists() {
            std::fs::rename(src, to.join(name))?;
        }
    }
    Ok(())
}

/// One data folder: the database and the original files, seen as one of
/// its athletes. Handles for other athletes ([`Library::for_athlete`])
/// share the folder, the connection and the metrics registry.
pub struct Library {
    shared: Arc<Shared>,
    athlete: AthleteId,
}

/// What every athlete's handle on a library shares.
struct Shared {
    root: PathBuf,
    conn: Mutex<Connection>,
    registry: RwLock<Arc<Registry>>,
    /// The address the library is served at, when harrier-server serves it.
    served_at: OnceLock<String>,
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

    #[test]
    fn the_default_folder_takes_a_library_from_the_old_one() {
        let support = tempfile::tempdir().unwrap();
        let old = support.path().join(BUNDLE_ID);
        drop(Library::open(&old).unwrap());
        std::fs::create_dir_all(old.join("originals/ab")).unwrap();
        std::fs::write(old.join("originals/ab/abc.fit"), "ride").unwrap();
        std::fs::write(old.join("location.json"), "{}").unwrap();

        let dir = adopt_default_dir(support.path());

        assert_eq!(dir, support.path().join(DEFAULT_FOLDER));
        assert!(dir.join(DATABASE_FILE).is_file());
        assert!(dir.join("originals/ab/abc.fit").is_file());
        assert!(!old.join(DATABASE_FILE).exists());
        assert!(
            old.join("location.json").is_file(),
            "the app's config stays"
        );
        assert_eq!(adopt_default_dir(support.path()), dir, "only once");
    }

    #[test]
    fn files_move_from_where_earlier_versions_kept_them_once() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("old/location.json");
        let new = dir.path().join("Harrier/location.json");
        assert_eq!(adopt_file(&old, &new), new);
        assert!(!new.exists(), "nothing to move, nothing made");

        std::fs::create_dir_all(old.parent().unwrap()).unwrap();
        std::fs::write(&old, "a").unwrap();
        assert_eq!(adopt_file(&old, &new), new);
        assert_eq!(std::fs::read_to_string(&new).unwrap(), "a");
        assert!(!old.exists());

        std::fs::write(&old, "stale").unwrap();
        assert_eq!(adopt_file(&old, &new), new);
        assert_eq!(
            std::fs::read_to_string(&new).unwrap(),
            "a",
            "the new one wins"
        );
    }

    #[test]
    fn the_default_folder_keeps_its_own_library() {
        let support = tempfile::tempdir().unwrap();
        let old = support.path().join(BUNDLE_ID);
        assert_eq!(
            adopt_default_dir(support.path()),
            support.path().join(DEFAULT_FOLDER)
        );
        assert!(!old.exists(), "nothing to move, nothing made");

        let new = support.path().join(DEFAULT_FOLDER);
        drop(Library::open(&new).unwrap());
        drop(Library::open(&old).unwrap());
        assert_eq!(adopt_default_dir(support.path()), new);
        assert!(old.join(DATABASE_FILE).is_file(), "the old library is left");
    }
}

impl Library {
    /// Opens or creates the library in `root`, as the athlete used most
    /// recently.
    pub fn open(root: &Path) -> Result<Self> {
        std::fs::create_dir_all(root)
            .map_err(|e| ServiceError::Io(root.display().to_string(), e))?;
        let conn = harrier_store::open(&root.join(DATABASE_FILE))?;
        let athlete = harrier_store::athletes::most_recent(&conn)?.unwrap_or(DEFAULT_ATHLETE);
        let lib = Self {
            shared: Arc::new(Shared {
                root: root.to_path_buf(),
                conn: Mutex::new(conn),
                registry: RwLock::new(Arc::new(Registry::builtin())),
                served_at: OnceLock::new(),
            }),
            athlete,
        };
        lib.reload_registry()?;
        lib.seed_builtin_pages()?;
        Ok(lib)
    }

    /// The same library seen as athlete `athlete`.
    pub fn for_athlete(&self, athlete: AthleteId) -> Library {
        Library {
            shared: self.shared.clone(),
            athlete,
        }
    }

    pub fn root(&self) -> &Path {
        &self.shared.root
    }

    /// Records the address harrier-server serves the library at (its
    /// first `--origin`), for links back to it such as bike maintenance's.
    /// Set once; later calls change nothing.
    pub fn set_served_at(&self, origin: &str) {
        let _ = self
            .shared
            .served_at
            .set(origin.trim_end_matches('/').to_string());
    }

    /// The address the library is served at, when a server serves it.
    pub fn served_at(&self) -> Option<&str> {
        self.shared.served_at.get().map(String::as_str)
    }

    /// The metrics registry, shared by every athlete's handle.
    pub(crate) fn registry_cell(&self) -> &RwLock<Arc<Registry>> {
        &self.shared.registry
    }

    pub fn athlete(&self) -> AthleteId {
        self.athlete
    }

    /// Locks the connection. Keep the guard short-lived.
    pub fn conn(&self) -> MutexGuard<'_, Connection> {
        self.shared
            .conn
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

    /// Every stream of an activity as read with its saved edits, before
    /// the processing rules: for building other activities from it, which
    /// store what they get.
    pub fn stored_streams(&self, id: ActivityId) -> Result<Streams> {
        self.edited_streams(id, EditsView::Saved)
    }

    /// Every stream of an activity as read with `edits`, before the
    /// processing rules.
    pub fn edited_streams(&self, id: ActivityId, edits: EditsView) -> Result<Streams> {
        let mut s = harrier_store::streams::load(&self.conn(), id, &[])?;
        harrier_store::edits::apply(&mut s, &self.overlays(id, edits)?);
        Ok(s)
    }

    /// Loads the requested channels (all stored ones when empty), working
    /// out derived ones from their sources, with the saved edits and as
    /// the processing rules make them.
    pub fn streams(&self, id: ActivityId, channels: &[Channel]) -> Result<Streams> {
        if channels.is_empty() {
            let overlays = self.overlays(id, EditsView::Saved)?;
            let mut all = harrier_store::streams::load(&self.conn(), id, channels)?;
            harrier_store::edits::apply(&mut all, &overlays);
            return Ok(self
                .processing_of(id, &StreamProcessing::Processed)?
                .apply(all, &pinned(&overlays)));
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
    /// channels from their sources, with the saved edits and as the
    /// processing rules make them.
    pub fn streams_by_key(&self, id: ActivityId, keys: &[StreamKey]) -> Result<Streams> {
        self.streams_by_key_as(id, keys, &StreamView::processed())
    }

    /// Loads the requested channels and fields, working out derived
    /// channels from their sources, with the edits and rules `view` names.
    pub fn streams_by_key_as(
        &self,
        id: ActivityId,
        keys: &[StreamKey],
        view: &StreamView,
    ) -> Result<Streams> {
        let derived: Vec<Channel> = keys
            .iter()
            .filter_map(|k| match k {
                StreamKey::Channel(c) if c.sources().is_some() => Some(*c),
                _ => None,
            })
            .collect();
        let mut sources: Vec<StreamKey> = derived
            .iter()
            .flat_map(|c| c.sources().unwrap_or_default())
            .map(|c| StreamKey::from(*c))
            .filter(|k| !keys.contains(k))
            .collect();
        let processing = self.processing_of(id, &view.processing)?;
        for k in processing.sources(keys) {
            if !sources.contains(&k) {
                sources.push(k);
            }
        }
        let loading = [keys, &sources].concat();
        let mut overlays = self.overlays(id, view.edits)?;
        overlays.retain(|k, _| loading.contains(k));
        let mut loaded = harrier_store::streams::load_keys(&self.conn(), id, &loading)?;
        if loaded.is_empty()
            && let Some(o) = overlays.values().find(|o| !o.is_empty())
        {
            // Only streams added by hand were asked for.
            loaded = Streams::new(o.values.len());
        }
        harrier_store::edits::apply(&mut loaded, &overlays);
        let mut s = processing.apply(loaded, &pinned(&overlays));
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
    /// combined activity goes with its group, not here. A merged activity
    /// takes the activities hidden for it along, or puts them back (see
    /// `merge::MERGE_DELETE_PARTS_SETTING`); a hidden one stays until its
    /// merge is undone.
    pub fn delete_activity(&self, id: ActivityId) -> Result<()> {
        let stage = activities::stage(&self.conn(), id)?;
        match stage {
            activities::Stage::Library => {
                self.release_merged_parts(id)?;
                self.ignore_file_of(id, harrier_store::imports::IgnoreReason::Deleted)?;
            }
            activities::Stage::Group => {
                return Err(ServiceError::Invalid(
                    "delete the group to delete its combined activity".into(),
                ));
            }
            activities::Stage::Merged => {
                return Err(ServiceError::Invalid(format!(
                    "activity {id} is merged into another; undo that merge to get it back"
                )));
            }
            activities::Stage::Review | activities::Stage::MergePreview => {}
        }
        self.regrouping(&[id], || Ok(activities::delete(&self.conn(), id)?))
    }
}
