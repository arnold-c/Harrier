//! The fixture files Harrier's tests read: real recordings and exports
//! kept in `test-files/` at the workspace root. A dev-dependency only.
//!
//! The folder is not committed, since its files are personal recordings,
//! so tests that need a fixture start with [`require!`] and are skipped,
//! saying so, where it is missing, as on CI. To run the tests as CI does,
//! point `HARRIER_TEST_FILES` at a missing folder:
//! `cargo test --config 'env.HARRIER_TEST_FILES="/nonexistent"'`.

use std::path::{Path, PathBuf};

/// The folder holding the fixtures: `HARRIER_TEST_FILES` when set,
/// otherwise `test-files/` at the workspace root.
pub fn root() -> PathBuf {
    std::env::var_os("HARRIER_TEST_FILES")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test-files"))
}

/// A fixture's path, relative to [`root`], whether or not it exists.
pub fn path(relative: &str) -> PathBuf {
    root().join(relative)
}

/// A fixture's path when it exists; otherwise `None`, after noting on
/// stderr that the test is skipped.
pub fn find(relative: &str) -> Option<PathBuf> {
    let path = path(relative);
    if path.exists() {
        Some(path)
    } else {
        eprintln!("skipped: fixture {} is missing", path.display());
        None
    }
}

/// Returns from the test, noting that it is skipped, unless every fixture
/// named (files or folders relative to [`root`]) exists.
#[macro_export]
macro_rules! require {
    ($($relative:expr),+ $(,)?) => {
        $(
            if $crate::find($relative).is_none() {
                return;
            }
        )+
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_under_the_root() {
        assert_eq!(path("activities/a.fit"), root().join("activities/a.fit"));
    }

    #[test]
    fn missing_fixtures_are_none() {
        assert_eq!(find("no such fixture, surely"), None);
    }

    #[test]
    fn require_returns_early_when_a_fixture_is_missing() {
        let mut reached = false;
        let mut run = || {
            require!("no such fixture, surely");
            reached = true;
        };
        run();
        assert!(!reached);
    }
}
