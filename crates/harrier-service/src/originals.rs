//! Content-addressed store of original files:
//! `originals/<hash[0..2]>/<hash>.<ext>`. Files the auto-import read with
//! "leave originals" on are not copied here; their activities record where
//! they are (`source_path`).

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::{Result, ServiceError};

/// Hex SHA-256 of `bytes`.
pub fn hash(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// The hash of the whole file an activity came from: activities of a file
/// with several have `<hash>#<index>`.
pub fn whole_file(hash: &str) -> &str {
    hash.split_once('#').map_or(hash, |(h, _)| h)
}

/// Which of its file's activities an activity is, from its hash: `<index>`
/// of `<hash>#<index>`, else the only one.
pub fn index_in_file(hash: &str) -> Option<usize> {
    hash.split_once('#')
        .map_or(Some(0), |(_, i)| i.parse().ok())
}

/// The extension a file is kept under: the format's, plus `.gz` when the
/// file is gzipped.
pub fn extension(format_extension: &str, bytes: &[u8]) -> String {
    let gz = if bytes.starts_with(&[0x1f, 0x8b]) {
        ".gz"
    } else {
        ""
    };
    format!("{format_extension}{gz}")
}

/// The stored copy of the file with `hash`, whatever its extension.
pub fn stored(root: &Path, hash: &str) -> Option<PathBuf> {
    let dir = root.join("originals").join(hash.get(..2)?);
    let prefix = format!("{hash}.");
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .find(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with(&prefix))
                && !p.extension().is_some_and(|e| e == "partial")
        })
}

/// Where a file with `hash` and `ext` is kept under `root`.
pub fn path_for(root: &Path, hash: &str, ext: &str) -> PathBuf {
    root.join("originals")
        .join(&hash[..2])
        .join(format!("{hash}.{ext}"))
}

/// Writes `bytes` unless a file with the same hash is already stored, and
/// returns its path.
pub fn keep(root: &Path, hash: &str, ext: &str, bytes: &[u8]) -> Result<PathBuf> {
    let path = path_for(root, hash, ext);
    if !path.exists() {
        let dir = path.parent().expect("originals path has a parent");
        std::fs::create_dir_all(dir).map_err(|e| ServiceError::Io(dir.display().to_string(), e))?;
        let tmp = path.with_extension("partial");
        std::fs::write(&tmp, bytes).map_err(|e| ServiceError::Io(tmp.display().to_string(), e))?;
        std::fs::rename(&tmp, &path)
            .map_err(|e| ServiceError::Io(path.display().to_string(), e))?;
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_once_by_hash() {
        let dir = tempfile::tempdir().unwrap();
        let h = hash(b"abc");
        assert_eq!(
            h,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        let p = keep(dir.path(), &h, "fit", b"abc").unwrap();
        assert!(p.ends_with(format!("originals/ba/{h}.fit")));
        assert_eq!(keep(dir.path(), &h, "fit", b"abc").unwrap(), p);
        assert_eq!(std::fs::read(&p).unwrap(), b"abc");
        assert_eq!(stored(dir.path(), &h), Some(p));
        assert_eq!(stored(dir.path(), &hash(b"abd")), None);
    }

    #[test]
    fn names_files_and_extensions() {
        assert_eq!(whole_file("abc#2"), "abc");
        assert_eq!(whole_file("abc"), "abc");
        assert_eq!(extension("gpx", &[0x1f, 0x8b, 0]), "gpx.gz");
        assert_eq!(extension("fit", b".FIT"), "fit");
    }
}
