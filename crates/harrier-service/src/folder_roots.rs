//! Folders a setting's path must be in, such as the backup folder a page
//! served by harrier-server may choose (its `--backup-root`s), and the
//! folders a page may look through to choose one. Paths are compared with
//! symlinks resolved, as far as they exist, so neither `..` nor a link
//! leads out.

use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{Result, ServiceError};

/// Folders paths must be in, or anywhere.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FolderRoots(Option<Vec<PathBuf>>);

/// A folder's subfolders, for choosing one on the computer with the
/// library.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct FolderChoices {
    /// The folder listed; `null` for the top: the allowed folders.
    pub folder: Option<String>,
    /// The folder above it, when that may be listed too.
    pub parent: Option<String>,
    /// Its subfolders, or at the top the allowed folders, as full paths.
    pub folders: Vec<String>,
    /// Whether only some folders may be chosen; then the top lists them.
    pub restricted: bool,
}

/// `path` with symlinks resolved as far as it exists. `None` unless it is
/// a full path without `.` or `..`.
fn resolve(path: &Path) -> Option<PathBuf> {
    let plain = path.is_absolute()
        && !path
            .components()
            .any(|c| matches!(c, Component::CurDir | Component::ParentDir));
    if !plain {
        return None;
    }
    let mut existing = path;
    let mut missing = Vec::new();
    loop {
        if let Ok(real) = existing.canonicalize() {
            return Some(missing.iter().rev().fold(real, |p, name| p.join(name)));
        }
        missing.push(existing.file_name()?);
        existing = existing.parent()?;
    }
}

fn display(path: &Path) -> String {
    path.display().to_string()
}

impl FolderRoots {
    /// Any folder.
    pub fn anywhere() -> Self {
        Self(None)
    }

    /// Only `roots` and the folders in them; anywhere when there are none.
    pub fn within(roots: &[PathBuf]) -> Result<Self> {
        if roots.is_empty() {
            return Ok(Self::anywhere());
        }
        roots
            .iter()
            .map(|r| {
                resolve(r).ok_or_else(|| {
                    ServiceError::Invalid(format!("{} is not a full path to a folder", r.display()))
                })
            })
            .collect::<Result<Vec<_>>>()
            .map(|roots| Self(Some(roots)))
    }

    /// Whether `path` may be chosen.
    pub fn allows(&self, path: &Path) -> bool {
        match (&self.0, resolve(path)) {
            (_, None) => false,
            (None, Some(_)) => true,
            (Some(roots), Some(path)) => roots.iter().any(|r| path.starts_with(r)),
        }
    }

    /// `Ok` when `path` may be chosen, else why not.
    pub fn check(&self, path: &Path) -> Result<()> {
        if self.allows(path) {
            return Ok(());
        }
        Err(ServiceError::Invalid(match &self.0 {
            None => format!("{} is not a full path to a folder", path.display()),
            Some(roots) => format!(
                "{} is not in a folder this server allows: {}",
                path.display(),
                roots
                    .iter()
                    .map(|r| display(r))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }))
    }

    /// The folders in `folder`, or with `None`, at the top: the allowed
    /// folders, or when any is, those in `home`.
    pub fn choices(&self, folder: Option<&Path>, home: &Path) -> Result<FolderChoices> {
        let folder = match (folder, &self.0) {
            (Some(f), _) => f.to_path_buf(),
            (None, None) => home.to_path_buf(),
            (None, Some(roots)) => {
                return Ok(FolderChoices {
                    folder: None,
                    parent: None,
                    folders: roots.iter().map(|r| display(r)).collect(),
                    restricted: true,
                });
            }
        };
        self.check(&folder)?;
        let parent = folder.parent().filter(|p| self.allows(p)).map(display);
        Ok(FolderChoices {
            folders: self.subfolders(&folder)?,
            folder: Some(display(&folder)),
            parent,
            restricted: self.0.is_some(),
        })
    }

    /// The folders in `folder` that may be chosen, hidden ones left out,
    /// by name. None when it does not exist yet.
    fn subfolders(&self, folder: &Path) -> Result<Vec<String>> {
        let entries = match std::fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(ServiceError::Io(display(folder), e)),
        };
        let mut folders: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                let hidden = p
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with('.'));
                !hidden && p.is_dir() && self.allows(p)
            })
            .collect();
        folders.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
        Ok(folders.iter().map(|p| display(p)).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn real(p: &Path) -> PathBuf {
        p.canonicalize().unwrap()
    }

    #[test]
    fn anywhere_takes_any_full_path() {
        let roots = FolderRoots::anywhere();
        assert!(roots.allows(Path::new("/somewhere/new")));
        assert!(!roots.allows(Path::new("relative")));
        assert!(!roots.allows(Path::new("/a/../b")));
        assert_eq!(FolderRoots::within(&[]).unwrap(), roots);
    }

    #[test]
    fn roots_take_only_their_folders() {
        let dir = tempfile::tempdir().unwrap();
        let backups = dir.path().join("backups");
        std::fs::create_dir(&backups).unwrap();
        let roots = FolderRoots::within(std::slice::from_ref(&backups)).unwrap();

        assert!(roots.allows(&backups));
        assert!(roots.allows(&backups.join("not/made/yet")));
        assert!(!roots.allows(dir.path()));
        assert!(!roots.allows(&backups.join("../elsewhere")));
        let err = roots.check(&dir.path().join("elsewhere")).unwrap_err();
        assert!(
            err.to_string()
                .contains("not in a folder this server allows")
        );

        // A link inside that leads out is outside.
        #[cfg(unix)]
        {
            let outside = dir.path().join("outside");
            std::fs::create_dir(&outside).unwrap();
            std::os::unix::fs::symlink(&outside, backups.join("link")).unwrap();
            assert!(!roots.allows(&backups.join("link")));
            assert!(!roots.allows(&backups.join("link/deeper")));
        }

        assert!(FolderRoots::within(&[PathBuf::from("relative")]).is_err());
    }

    #[test]
    fn choices_list_the_roots_then_their_subfolders() {
        let dir = tempfile::tempdir().unwrap();
        let backups = dir.path().join("backups");
        for sub in ["b", "A", ".hidden"] {
            std::fs::create_dir_all(backups.join(sub)).unwrap();
        }
        std::fs::write(backups.join("file.txt"), "").unwrap();
        let roots = FolderRoots::within(std::slice::from_ref(&backups)).unwrap();
        let home = dir.path();
        let backups = real(&backups);

        let top = roots.choices(None, home).unwrap();
        assert_eq!(top.folder, None);
        assert_eq!(top.folders, [display(&backups)]);
        assert!(top.restricted);

        let inside = roots.choices(Some(&backups), home).unwrap();
        assert_eq!(inside.folder, Some(display(&backups)));
        assert_eq!(inside.parent, None, "above the root is not offered");
        assert_eq!(
            inside.folders,
            [display(&backups.join("A")), display(&backups.join("b"))]
        );
        assert_eq!(
            roots
                .choices(Some(&backups.join("A")), home)
                .unwrap()
                .parent,
            Some(display(&backups))
        );
        assert!(roots.choices(Some(dir.path()), home).is_err());
    }

    #[test]
    fn choices_anywhere_start_at_home() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("Documents")).unwrap();
        let home = real(dir.path());
        let top = FolderRoots::anywhere().choices(None, &home).unwrap();
        assert_eq!(top.folder, Some(display(&home)));
        assert_eq!(top.folders, [display(&home.join("Documents"))]);
        assert!(top.parent.is_some());
        assert!(!top.restricted);
    }
}
