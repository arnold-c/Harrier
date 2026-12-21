//! Library backups, restores and resets. A backup is a folder with a
//! consistent copy of the database (SQLite `VACUUM INTO`), the original
//! files (those left in watched folders too), the plugins and the chart
//! scripts.
//! Scripts are backed up from wherever their folder is and restored into
//! the library's own `charts`, so a restore never writes into a folder
//! outside the library. The restored library forgets any other scripts
//! folder, so it uses the restored scripts.

use std::path::Path;

use crate::chart_scripts::FOLDER_SETTING;
use crate::library::{LIBRARY_FOLDERS, database_files, library_entries};
use crate::{DATABASE_FILE, Library, Result, ServiceError};

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<u64> {
    if !from.exists() {
        return Ok(0);
    }
    std::fs::create_dir_all(to)?;
    let mut n = 0;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            n += copy_tree(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
            n += 1;
        }
    }
    Ok(n)
}

impl Library {
    /// Writes a backup into `dest`, which must not exist or be empty.
    pub fn export_library(&self, dest: &Path) -> Result<()> {
        let io = |e| ServiceError::Io(dest.display().to_string(), e);
        if dest.exists() && std::fs::read_dir(dest).map_err(io)?.next().is_some() {
            return Err(ServiceError::Invalid("backup folder must be empty".into()));
        }
        std::fs::create_dir_all(dest).map_err(io)?;
        let db = dest.join(DATABASE_FILE);
        self.conn()
            .execute("VACUUM INTO ?1", [db.display().to_string()])?;
        for sub in ["originals", "plugins"] {
            copy_tree(&self.root().join(sub), &dest.join(sub)).map_err(io)?;
        }
        // Originals left in watched folders go in too, so the backup is
        // whole (restored, they are library copies).
        self.back_up_left_originals(dest)?;
        copy_tree(&self.charts_folder()?, &dest.join("charts")).map_err(io)?;
        Ok(())
    }
}

/// Restores a backup folder into `root`, replacing what is there. The
/// library at `root` must be closed.
pub fn restore_library(backup: &Path, root: &Path) -> Result<()> {
    let io = |e| ServiceError::Io(root.display().to_string(), e);
    if !backup.join(DATABASE_FILE).is_file() {
        return Err(ServiceError::Invalid(
            "not a Harrier backup: no database".into(),
        ));
    }
    std::fs::create_dir_all(root).map_err(io)?;
    for name in database_files() {
        let f = root.join(name);
        if f.exists() {
            std::fs::remove_file(&f).map_err(io)?;
        }
    }
    std::fs::copy(backup.join(DATABASE_FILE), root.join(DATABASE_FILE)).map_err(io)?;
    harrier_store::open(&root.join(DATABASE_FILE))?
        .execute("DELETE FROM setting WHERE key = ?1", [FOLDER_SETTING])?;
    for sub in LIBRARY_FOLDERS {
        copy_tree(&backup.join(sub), &root.join(sub)).map_err(io)?;
    }
    Ok(())
}

/// Deletes the library at `root`, its database and everything Harrier keeps
/// beside it, so the next open starts an empty library. Other files in the
/// folder and a scripts folder kept elsewhere stay. The library must be
/// closed, or the app restart straight after.
pub fn reset_library(root: &Path) -> Result<()> {
    for name in library_entries() {
        let path = root.join(name);
        let gone = if path.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
        match gone {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(ServiceError::Io(path.display().to_string(), e));
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DuplicatePolicy;

    #[test]
    fn backup_and_restore() {
        harrier_fixtures::require!("activities");
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(&dir.path().join("lib")).unwrap();
        let ride = harrier_fixtures::path("activities/20240920-091232-activity_17083981009.fit");
        lib.import_file(&ride, DuplicatePolicy::Ask);
        lib.set_charts_folder(Some(&dir.path().join("my-charts")))
            .unwrap();
        lib.create_chart_script("GCT").unwrap();
        let backup = dir.path().join("backup");
        lib.export_library(&backup).unwrap();
        assert!(
            lib.export_library(&backup).is_err(),
            "refuses a non-empty folder"
        );
        drop(lib);

        let restored = dir.path().join("restored");
        restore_library(&backup, &restored).unwrap();
        let lib2 = Library::open(&restored).unwrap();
        assert_eq!(lib2.list_activities(&Default::default()).unwrap().len(), 1);
        assert!(restored.join("originals").exists());
        assert!(restored.join("charts/gct.js").is_file());
        assert_eq!(
            lib2.charts_folder().unwrap(),
            restored.join("charts"),
            "uses the restored scripts, not the old folder"
        );
    }

    #[test]
    fn reset_leaves_an_empty_library_and_other_files() {
        harrier_fixtures::require!("activities");
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("lib");
        let lib = Library::open(&root).unwrap();
        let ride = harrier_fixtures::path("activities/20240920-091232-activity_17083981009.fit");
        lib.import_file(&ride, DuplicatePolicy::Ask);
        lib.create_chart_script("GCT").unwrap();
        let elsewhere = dir.path().join("my-charts");
        lib.set_charts_folder(Some(&elsewhere)).unwrap();
        lib.create_chart_script("Mine").unwrap();
        std::fs::write(root.join("notes.txt"), "mine").unwrap();

        reset_library(&root).unwrap();
        drop(lib);

        assert!(root.join("notes.txt").is_file(), "other files stay");
        assert!(
            elsewhere.join("mine.js").is_file(),
            "scripts kept elsewhere stay"
        );
        assert!(!root.join("originals").exists());
        let fresh = Library::open(&root).unwrap();
        assert!(
            fresh
                .list_activities(&Default::default())
                .unwrap()
                .is_empty()
        );
        assert_eq!(fresh.charts_folder().unwrap(), root.join("charts"));
        assert!(!root.join("charts/gct.js").exists());
    }
}
