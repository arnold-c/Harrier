//! The fixture files Harrier's tests read: real recordings and exports
//! kept in `test-files/` at the workspace root. A dev-dependency only.

use std::path::{Path, PathBuf};

/// The folder holding the fixtures, `test-files/` at the workspace root.
pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test-files")
}

/// A fixture's path, relative to [`root`], whether or not it exists.
pub fn path(relative: &str) -> PathBuf {
    root().join(relative)
}
