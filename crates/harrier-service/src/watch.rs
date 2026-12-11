//! Watched import folders: new or changed files are read by the
//! auto-import after the folders have been quiet for a moment, so files
//! still being synced are not read half-written.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;

use notify::{EventKind, RecursiveMode, Watcher};

use crate::auto_import::ReadMode;
use crate::jobs::{Job, Jobs};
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
    /// review or imported, as `mode` says.
    pub fn start(folders: &[PathBuf], jobs: Arc<Jobs>, mode: ReadMode) -> Result<Self> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Library;
    use crate::jobs::tests::Collect;

    /// Drops a file into a watched folder and waits for the job to finish.
    fn drop_file(review: bool) -> (tempfile::TempDir, Arc<Library>) {
        let dir = tempfile::tempdir().unwrap();
        let lib = Arc::new(Library::open(&dir.path().join("lib")).unwrap());
        let inbox = dir.path().join("inbox");
        let other = dir.path().join("other");
        std::fs::create_dir_all(&inbox).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        let sink = Arc::new(Collect::default());
        let jobs = Arc::new(Jobs::start(lib.clone(), sink.clone()));
        let mode = ReadMode {
            review,
            leave_originals: false,
        };
        let _w = FolderWatcher::start(&[other, inbox.clone()], jobs.clone(), mode).unwrap();

        let src = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../test-files/activities/20240920-091232-activity_17083981009.fit");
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
        let (_dir, lib) = drop_file(false);
        assert_eq!(lib.list_activities(&Default::default()).unwrap().len(), 1);
    }

    #[test]
    fn stages_files_dropped_into_the_folder_for_review() {
        let (_dir, lib) = drop_file(true);
        assert!(lib.list_activities(&Default::default()).unwrap().is_empty());
        assert_eq!(lib.staged().unwrap().len(), 1);
    }
}
