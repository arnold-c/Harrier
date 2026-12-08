//! Content-addressed store of original files:
//! `originals/<hash[0..2]>/<hash>.<ext>`.

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::{Result, ServiceError};

/// Hex SHA-256 of `bytes`.
pub fn hash(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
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
        assert_eq!(std::fs::read(p).unwrap(), b"abc");
    }
}
