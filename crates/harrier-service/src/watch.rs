//! Watched import folders: new or changed files are read by the
//! auto-import after the folders have been quiet for a moment, so files
//! still being synced are not read half-written. And watched files, such
//! as another app's SQLite database, reported the same way.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;

use notify::{EventKind, RecursiveMode, Watcher};

use crate::auto_import::ReadMode;
use crate::jobs::{AthleteJobs, Job};
use crate::{Result, ServiceError};

/// Quiet time before a batch of changes is imported.
pub const SETTLE: Duration = Duration::from_secs(2);

/// Keeps watching until dropped.
pub struct FolderWatcher {
    _watcher: notify::RecommendedWatcher,
}

fn importable(p: &Path) -> bool {
    p.is_file()
        && !p
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with('.'))
}

impl FolderWatcher {
    /// Watches `folders` and their subfolders. New files are staged for
    /// review or imported, as `mode` says, for the athlete `jobs` queues
    /// for.
    pub fn start(folders: &[PathBuf], jobs: AthleteJobs, mode: ReadMode) -> Result<Self> {
        let (tx, rx) = channel::<PathBuf>();
        let mut watcher =
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                if let Ok(e) = event
                    && matches!(e.kind, EventKind::Create(_) | EventKind::Modify(_))
                {
                    for p in e.paths {
                        let _ = tx.send(p);
                    }
                }
            })
            .map_err(|e| ServiceError::Invalid(format!("watcher: {e}")))?;
        for folder in folders {
            watcher
                .watch(folder, RecursiveMode::Recursive)
                .map_err(|e| {
                    ServiceError::Invalid(format!("watching {}: {e}", folder.display()))
                })?;
        }

        std::thread::Builder::new()
            .name("harrier-watch".into())
            .spawn(move || {
                let mut pending: BTreeSet<PathBuf> = BTreeSet::new();
                loop {
                    match rx.recv_timeout(SETTLE) {
                        Ok(p) => {
                            pending.insert(p);
                        }
                        Err(RecvTimeoutError::Timeout) => {
                            let ready: Vec<PathBuf> = std::mem::take(&mut pending)
                                .into_iter()
                                .filter(|p| importable(p))
                                .collect();
                            if !ready.is_empty() {
                                // New to the folder, however old the file.
                                jobs.submit(Job::AutoImport {
                                    paths: ready,
                                    mode,
                                    modified_since: None,
                                    scan: false,
                                });
                            }
                        }
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
            })
            .map_err(|e| ServiceError::Io("watch thread".into(), e))?;
        Ok(Self { _watcher: watcher })
    }
}

/// Keeps watching one file until dropped.
pub struct FileWatcher {
    _watcher: notify::RecommendedWatcher,
}

/// The files whose changes change a SQLite database's contents: the
/// database, its write-ahead log and its rollback journal. Its shared
/// memory file changes whenever it is read, so it is left out.
fn database_files(path: &Path) -> Vec<PathBuf> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    ["", "-wal", "-journal"]
        .iter()
        .map(|suffix| path.with_file_name(format!("{name}{suffix}")))
        .collect()
}

/// Sizes and modification times of the files, to tell a real change from
/// one that leaves them as they were.
fn fingerprint(files: &[PathBuf]) -> Vec<Option<(u64, std::time::SystemTime)>> {
    files
        .iter()
        .map(|f| {
            let m = std::fs::metadata(f).ok()?;
            Some((m.len(), m.modified().ok()?))
        })
        .collect()
}

impl FileWatcher {
    /// Watches a SQLite database written by another app. `on_change` runs
    /// once the database (or its log or journal) has changed and been
    /// quiet for [`SETTLE`]. The folder holding it is watched, so a
    /// database replaced by a new file is followed.
    pub fn start(path: &Path, on_change: impl Fn() + Send + 'static) -> Result<Self> {
        let files = database_files(path);
        let names: Vec<std::ffi::OsString> = files
            .iter()
            .filter_map(|f| f.file_name().map(ToOwned::to_owned))
            .collect();
        let folder = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let (tx, rx) = channel::<()>();
        let mut watcher =
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                if let Ok(e) = event
                    && !matches!(e.kind, EventKind::Access(_))
                    && e.paths
                        .iter()
                        .any(|p| p.file_name().is_some_and(|n| names.iter().any(|w| w == n)))
                {
                    let _ = tx.send(());
                }
            })
            .map_err(|e| ServiceError::Invalid(format!("watcher: {e}")))?;
        watcher
            .watch(folder, RecursiveMode::NonRecursive)
            .map_err(|e| ServiceError::Invalid(format!("watching {}: {e}", path.display())))?;

        std::thread::Builder::new()
            .name("harrier-watch-file".into())
            .spawn(move || {
                let mut last = fingerprint(&files);
                let mut pending = false;
                loop {
                    match rx.recv_timeout(SETTLE) {
                        Ok(()) => pending = true,
                        Err(RecvTimeoutError::Timeout) if pending => {
                            pending = false;
                            let now = fingerprint(&files);
                            if now != last {
                                last = now;
                                on_change();
                            }
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
            })
            .map_err(|e| ServiceError::Io("file watch thread".into(), e))?;
        Ok(Self { _watcher: watcher })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Library;
    use crate::jobs::Jobs;
    use crate::jobs::tests::Collect;
    use std::sync::Arc;

    /// Drops a file into a watched folder and waits for the job to finish.
    fn drop_file(review: bool) -> (tempfile::TempDir, Arc<Library>) {
        let dir = tempfile::tempdir().unwrap();
        let lib = Arc::new(Library::open(&dir.path().join("lib")).unwrap());
        let inbox = dir.path().join("inbox");
        let other = dir.path().join("other");
        std::fs::create_dir_all(&inbox).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        let sink = Arc::new(Collect::default());
        let jobs = AthleteJobs::new(
            Arc::new(Jobs::start(lib.clone(), sink.clone())),
            lib.athlete(),
        );
        let mode = ReadMode {
            review,
            leave_originals: false,
        };
        let _w = FolderWatcher::start(&[other, inbox.clone()], jobs.clone(), mode).unwrap();

        let src = harrier_fixtures::path("activities/20240920-091232-activity_17083981009.fit");
        std::fs::copy(src, inbox.join("yoga.fit")).unwrap();
        for _ in 0..100 {
            if sink.0.lock().unwrap().iter().any(|p| p.finished) {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        (dir, lib)
    }

    #[test]
    fn imports_files_dropped_into_the_folder() {
        harrier_fixtures::require!("activities");
        let (_dir, lib) = drop_file(false);
        assert_eq!(lib.list_activities(&Default::default()).unwrap().len(), 1);
    }

    #[test]
    fn reports_a_database_written_to_once_it_is_quiet() {
        let dir = tempfile::tempdir().unwrap();
        let path = crate::food_tracker::tests::tracker(dir.path(), &[]);
        let (tx, rx) = channel();
        let _w = FileWatcher::start(&path, move || {
            let _ = tx.send(());
        })
        .unwrap();
        std::fs::write(dir.path().join("other.txt"), "not the database").unwrap();
        assert!(rx.recv_timeout(SETTLE * 2).is_err());

        let conn = harrier_store::rusqlite::Connection::open(&path).unwrap();
        conn.execute("INSERT INTO users (id) VALUES ('me')", [])
            .unwrap();
        drop(conn);
        assert!(rx.recv_timeout(SETTLE * 5).is_ok());
        assert!(rx.recv_timeout(SETTLE * 2).is_err(), "reported once");
    }

    #[test]
    fn stages_files_dropped_into_the_folder_for_review() {
        harrier_fixtures::require!("activities");
        let (_dir, lib) = drop_file(true);
        assert!(lib.list_activities(&Default::default()).unwrap().is_empty());
        assert_eq!(lib.staged().unwrap().len(), 1);
    }
}
