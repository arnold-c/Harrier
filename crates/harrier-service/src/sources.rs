//! Where activities' original files are: copied into the library's store,
//! or, for files the auto-import left in a watched folder, at the path the
//! activity records (checked by hash, so a changed file is never used).

use std::path::Path;

use harrier_store::activities;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::auto_import::real;
use crate::{Library, Result, ServiceError, originals};

/// Library copies of original files that are also in a watched folder.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct CopyCleanup {
    pub files: u32,
    pub bytes: u64,
}

/// The file at `path`, if it still hashes to `hash`.
fn same_file(path: &str, hash: &str) -> Option<Vec<u8>> {
    std::fs::read(path)
        .ok()
        .filter(|b| originals::hash(b) == hash)
}

impl Library {
    /// The original file of an activity: the library's copy, else the file
    /// at its recorded path if that is still the same file.
    pub(crate) fn original_bytes(
        &self,
        file_hash: &str,
        source_path: Option<&str>,
    ) -> Option<Vec<u8>> {
        let hash = originals::whole_file(file_hash);
        originals::stored(self.root(), hash)
            .and_then(|p| std::fs::read(p).ok())
            .or_else(|| same_file(source_path?, hash))
    }

    /// Library copies of files that are also in a watched folder at the
    /// path their activities record. With `remove`, deletes those copies;
    /// the activities then read the files where they are.
    pub fn redundant_copies(&self, remove: bool) -> Result<CopyCleanup> {
        let folders: Vec<_> = self
            .watched_folders(&self.auto_import()?)
            .iter()
            .map(|f| real(f))
            .collect();
        let sources = activities::file_sources(&self.conn(), self.athlete())?;
        let mut found = CopyCleanup::default();
        for (hash, path, _) in sources {
            let Some(path) = path else { continue };
            if !folders
                .iter()
                .any(|f| real(Path::new(&path)).starts_with(f))
            {
                continue;
            }
            let Some(copy) = originals::stored(self.root(), &hash) else {
                continue;
            };
            if same_file(&path, &hash).is_none() {
                continue;
            }
            found.files += 1;
            found.bytes += std::fs::metadata(&copy).map_or(0, |m| m.len());
            if remove {
                std::fs::remove_file(&copy)
                    .map_err(|e| ServiceError::Io(copy.display().to_string(), e))?;
            }
        }
        Ok(found)
    }

    /// Copies the originals left in watched folders that are still there
    /// into a backup's store, so the backup holds every original. Returns
    /// how many.
    pub(crate) fn back_up_left_originals(&self, dest: &Path) -> Result<usize> {
        let sources = activities::file_sources(&self.conn(), self.athlete())?;
        let mut copied = 0;
        for (hash, path, format) in sources {
            if originals::stored(self.root(), &hash).is_some() {
                continue;
            }
            if let Some(bytes) = path.as_deref().and_then(|p| same_file(p, &hash)) {
                let read_as = harrier_import::unwrap_gzip(&bytes)
                    .ok()
                    .and_then(|b| harrier_import::detect(&b));
                let ext = originals::extension(
                    read_as.map_or(format.extension(), |f| f.extension()),
                    &bytes,
                );
                originals::keep(dest, &hash, &ext, &bytes)?;
                copied += 1;
            }
        }
        Ok(copied)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ImportOutcome;
    use crate::auto_import::{AutoImport, ReadMode};

    const SKI: &str = "20250102-112940-activity_17896212725.fit";

    /// A library, and a watched folder holding a copy of a fixture.
    fn setup() -> (
        tempfile::TempDir,
        tempfile::TempDir,
        Library,
        std::path::PathBuf,
    ) {
        let lib_dir = tempfile::tempdir().unwrap();
        let inbox = tempfile::tempdir().unwrap();
        let lib = Library::open(lib_dir.path()).unwrap();
        let file = inbox.path().join(SKI);
        std::fs::copy(harrier_fixtures::path("activities").join(SKI), &file).unwrap();
        lib.set_auto_import(&AutoImport {
            enabled: true,
            folders: vec![inbox.path().to_path_buf()],
            leave_originals: true,
            ..Default::default()
        })
        .unwrap();
        (lib_dir, inbox, lib, file)
    }

    const LEAVE: ReadMode = ReadMode {
        review: false,
        leave_originals: true,
    };

    #[test]
    fn originals_left_in_place_are_read_and_relinked_where_they_move() {
        harrier_fixtures::require!("activities");
        let (_l, inbox, lib, file) = setup();
        let ImportOutcome::Imported { id } = lib.auto_import_file(&file, LEAVE)[0].outcome else {
            panic!()
        };
        let a = lib.activity(id).unwrap().fields;
        let hash = a.file_hash.clone().unwrap();
        assert!(originals::stored(lib.root(), &hash).is_none(), "not copied");
        assert!(
            lib.original_bytes(&hash, a.source_path.as_deref())
                .is_some()
        );

        // Moved within the watched folder: the next scan finds it there.
        let moved = inbox.path().join("2025").join(SKI);
        std::fs::create_dir_all(moved.parent().unwrap()).unwrap();
        std::fs::rename(&file, &moved).unwrap();
        assert!(
            lib.original_bytes(&hash, a.source_path.as_deref())
                .is_none()
        );
        assert_eq!(
            lib.auto_import_file(&moved, LEAVE)[0].outcome,
            ImportOutcome::Duplicate { existing: id }
        );
        let now = lib.activity(id).unwrap().fields.source_path.unwrap();
        assert_eq!(now, moved.display().to_string());
        assert!(lib.original_bytes(&hash, Some(&now)).is_some());

        // A changed file at that path is not taken for the original.
        std::fs::write(&moved, b"edited").unwrap();
        assert!(lib.original_bytes(&hash, Some(&now)).is_none());
    }

    #[test]
    fn copies_of_files_still_in_a_watched_folder_can_be_removed() {
        harrier_fixtures::require!("activities");
        let (_l, _inbox, lib, file) = setup();
        // Imported earlier with a copy.
        let ImportOutcome::Imported { id } =
            lib.auto_import_file(&file, ReadMode::IMPORT)[0].outcome
        else {
            panic!()
        };
        let hash = lib.activity(id).unwrap().fields.file_hash.unwrap();
        let size = std::fs::metadata(&file).unwrap().len();
        let found = lib.redundant_copies(false).unwrap();
        assert_eq!(
            found,
            CopyCleanup {
                files: 1,
                bytes: size
            }
        );
        assert!(
            originals::stored(lib.root(), &hash).is_some(),
            "only counted"
        );
        assert_eq!(lib.redundant_copies(true).unwrap(), found);
        assert!(originals::stored(lib.root(), &hash).is_none());
        assert_eq!(lib.redundant_copies(false).unwrap(), CopyCleanup::default());

        // Backups still hold the original.
        let backup = tempfile::tempdir().unwrap();
        let dest = backup.path().join("b");
        lib.export_library(&dest).unwrap();
        assert!(originals::stored(&dest, &hash).is_some());
    }

    #[test]
    fn staged_files_are_left_in_place_too() {
        harrier_fixtures::require!("activities");
        let (_l, _inbox, lib, file) = setup();
        let mode = ReadMode {
            review: true,
            leave_originals: true,
        };
        let ImportOutcome::Staged { id, .. } = lib.auto_import_file(&file, mode)[0].outcome else {
            panic!()
        };
        let hash = lib.activity(id).unwrap().fields.file_hash.unwrap();
        assert!(originals::stored(lib.root(), &hash).is_none());
    }

    #[test]
    fn copies_whose_file_changed_or_left_are_kept() {
        harrier_fixtures::require!("activities");
        let (_l, _inbox, lib, file) = setup();
        lib.auto_import_file(&file, ReadMode::IMPORT);
        std::fs::write(&file, b"edited").unwrap();
        assert_eq!(lib.redundant_copies(true).unwrap(), CopyCleanup::default());
        std::fs::remove_file(&file).unwrap();
        assert_eq!(lib.redundant_copies(true).unwrap(), CopyCleanup::default());
    }
}
