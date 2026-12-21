//! One host per library: the app or the server that opens a library holds
//! an exclusive lock on a file in it until it closes, so a library served
//! by `harrier-server` is not also opened by an app on the same computer.
//! The CLI does not take the lock.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::Path;
use std::time::{Duration, Instant};

/// The lock file in a library folder.
pub const LOCK_FILE: &str = "harrier.lock";

/// The held lock; dropping it releases it.
#[derive(Debug)]
pub struct LibraryLock(#[allow(dead_code)] File);

impl LibraryLock {
    /// Locks the library in `dir`, creating the folder if needed. Fails when
    /// another app or server still holds it after `wait` (an app that
    /// restarts lets go as its old process exits).
    pub fn acquire(dir: &Path, wait: Duration) -> Result<Self, String> {
        let io = |e: std::io::Error| format!("locking {}: {e}", dir.display());
        std::fs::create_dir_all(dir).map_err(io)?;
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(dir.join(LOCK_FILE))
            .map_err(io)?;
        let deadline = Instant::now() + wait;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Self(file)),
                Err(TryLockError::WouldBlock) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(100));
                }
                Err(TryLockError::WouldBlock) => {
                    return Err(format!(
                        "{} is open in another Harrier app or harrier-server. If a \
                         server serves it, connect to the server instead \
                         (Settings → Library → Server).",
                        dir.display()
                    ));
                }
                Err(TryLockError::Error(e)) => return Err(io(e)),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_library_is_locked_once_at_a_time() {
        let dir = tempfile::tempdir().unwrap();
        let first = LibraryLock::acquire(dir.path(), Duration::ZERO).unwrap();
        let second = LibraryLock::acquire(dir.path(), Duration::ZERO).unwrap_err();
        assert!(second.contains("another Harrier"), "{second}");
        drop(first);
        LibraryLock::acquire(dir.path(), Duration::ZERO).unwrap();
    }

    #[test]
    fn waits_for_a_lock_let_go_meanwhile() {
        let dir = tempfile::tempdir().unwrap();
        let first = LibraryLock::acquire(dir.path(), Duration::ZERO).unwrap();
        let releaser = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            drop(first);
        });
        LibraryLock::acquire(dir.path(), Duration::from_secs(5)).unwrap();
        releaser.join().unwrap();
    }

    #[test]
    fn the_folder_is_made_if_needed() {
        let dir = tempfile::tempdir().unwrap();
        let library = dir.path().join("new/library");
        LibraryLock::acquire(&library, Duration::ZERO).unwrap();
        assert!(library.join(LOCK_FILE).is_file());
    }
}
