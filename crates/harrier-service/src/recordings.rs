//! Sessions read before from another file. Each activity read from a file
//! keeps what it recorded (see [`harrier_import::recording`]), so a file
//! repeating a session already held, such as a lifting app's backup that
//! holds its whole history each time, leaves it alone. Activities imported
//! before recordings were kept, or whose recordings older readers worked
//! out, have theirs worked out from their original files when a session
//! starting at the same time is read. A session whose activity went in the
//! ignore list is left alone by the auto-import in any file too.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use harrier_core::{ActivityId, NewActivity};
use harrier_import::{Normalised, READER_VERSION};
use harrier_store::{activities, recordings};

use crate::{ImportOutcome, Library, Result, originals};

/// Whether an import leaves alone what the ignore list holds: the
/// auto-import does; files imported or reviewed by hand do not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IgnoreList {
    Applies,
    Overlooked,
}

/// What one import learns of sessions held before: whether the ignore
/// list applies, and what each activity of the original files read
/// recorded, by whole-file hash, so each file is read once.
#[derive(Debug)]
pub(crate) struct Seen {
    ignore_list: IgnoreList,
    originals: HashMap<String, Vec<String>>,
}

impl Seen {
    pub(crate) fn new(ignore_list: IgnoreList) -> Self {
        Self {
            ignore_list,
            originals: HashMap::new(),
        }
    }
}

impl Library {
    /// What becomes of `n` when it is already known: a duplicate of the
    /// activity read from the same file, or of one in the library, the
    /// review list or a merge that recorded the same session; or ignored,
    /// where the ignore list applies and leaves its session alone.
    pub(crate) fn known(&self, n: &Normalised, seen: &mut Seen) -> Result<Option<ImportOutcome>> {
        let hash = n.activity.file_hash.as_deref().unwrap_or_default();
        let same_file = activities::find_by_hash(&self.conn(), self.athlete(), hash)?;
        if let Some(existing) = same_file {
            return Ok(Some(ImportOutcome::Duplicate { existing }));
        }
        let Some(recording) = n.recording.as_deref() else {
            return Ok(None);
        };
        self.record_unrecorded(n.activity.start_utc, seen)?;
        let conn = self.conn();
        if let Some(existing) = recordings::find(&conn, self.athlete(), recording)? {
            return Ok(Some(ImportOutcome::Duplicate { existing }));
        }
        let ignored = seen.ignore_list == IgnoreList::Applies
            && recordings::is_ignored(&conn, self.athlete(), recording)?;
        Ok(ignored.then_some(ImportOutcome::Ignored))
    }

    /// What activity `id` (with fields `a`) recorded: as kept, else as its
    /// original says; none without a readable original.
    pub(crate) fn recording_of(&self, id: ActivityId, a: &NewActivity) -> Result<Option<String>> {
        let kept = recordings::get(&self.conn(), id)?;
        Ok(kept.or_else(|| {
            let hash = a.file_hash.as_deref()?;
            let index = originals::index_in_file(hash)?;
            self.recordings_in(hash, a.source_path.as_deref())
                .into_iter()
                .nth(index)
        }))
    }

    /// Works out from their originals what activities starting at `start`
    /// recorded, for those imported before recordings were kept or whose
    /// recordings older readers worked out.
    fn record_unrecorded(&self, start: DateTime<Utc>, seen: &mut Seen) -> Result<()> {
        let unrecorded =
            recordings::unrecorded_at(&self.conn(), self.athlete(), start, READER_VERSION)?;
        for a in unrecorded {
            let whole = originals::whole_file(&a.file_hash).to_string();
            let in_file = seen
                .originals
                .entry(whole)
                .or_insert_with(|| self.recordings_in(&a.file_hash, a.source_path.as_deref()));
            let found = originals::index_in_file(&a.file_hash).and_then(|i| in_file.get(i));
            if let Some(recording) = found {
                recordings::save(&self.conn(), a.id, recording, READER_VERSION)?;
            }
        }
        Ok(())
    }

    /// What each activity of an original file recorded, in file order;
    /// nothing when the file is gone or no longer reads.
    fn recordings_in(&self, file_hash: &str, source_path: Option<&str>) -> Vec<String> {
        self.original_bytes(file_hash, source_path)
            .and_then(|bytes| harrier_import::parse(&bytes).ok())
            .map(|(_, raws)| raws.iter().map(harrier_import::recording).collect())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DuplicatePolicy, ImportOutcome};

    const UPPER: &str = r#"{"d": "2025-07-21", "start": 1753110000000, "end": 1753113600000,
        "tz": "Europe/Zurich", "name": "Upper A", "entries": [{"id": "cu_1", "sets": [
            {"w": 40, "r": 8, "done": true, "phase": "warmup"},
            {"w": 80, "r": 5, "done": true, "rir": 1}]}]}"#;
    const UPPER_WITH_ANOTHER_SET: &str = r#"{"d": "2025-07-21", "start": 1753110000000,
        "end": 1753113600000, "tz": "Europe/Zurich", "name": "Upper A", "entries": [{"id": "cu_1", "sets": [
            {"w": 40, "r": 8, "done": true, "phase": "warmup"},
            {"w": 80, "r": 5, "done": true, "rir": 1},
            {"w": 80, "r": 4, "done": true, "rir": 0}]}]}"#;
    const LOWER: &str = r#"{"d": "2025-07-23", "start": 1753282800000, "end": 1753286400000,
        "tz": "Europe/Zurich", "name": "Lower A", "entries": [{"id": "cu_1", "sets": [
            {"w": 60, "r": 5, "done": true}]}]}"#;

    /// An openGym backup holding `workouts`, as each backup holds the whole
    /// history.
    fn backup(workouts: &[&str]) -> Vec<u8> {
        format!(
            r#"{{"unit": "kg", "routines": [], "customEx": [{{"id": "cu_1", "n": "Bench Press"}}],
                "workouts": [{}]}}"#,
            workouts.join(", ")
        )
        .into_bytes()
    }

    fn library() -> (tempfile::TempDir, Library) {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        (dir, lib)
    }

    fn import(lib: &Library, bytes: &[u8]) -> Vec<ImportOutcome> {
        lib.import_bytes(bytes, Some("opengym-backup.json"), DuplicatePolicy::Ask)
            .unwrap()
            .into_iter()
            .map(|r| r.outcome)
            .collect()
    }

    #[test]
    fn a_later_backup_imports_only_its_new_sessions() {
        let (_dir, lib) = library();
        let [ImportOutcome::Imported { id: upper }] = import(&lib, &backup(&[UPPER]))[..] else {
            panic!()
        };
        let r = import(&lib, &backup(&[UPPER, LOWER]));
        assert_eq!(r[0], ImportOutcome::Duplicate { existing: upper });
        assert!(matches!(r[1], ImportOutcome::Imported { .. }), "{r:?}");
    }

    #[test]
    fn the_auto_import_does_not_offer_sessions_already_held() {
        let (_dir, lib) = library();
        let first = lib
            .stage_bytes(&backup(&[UPPER]), None, true, true, IgnoreList::Applies)
            .unwrap();
        let ImportOutcome::Staged { id: upper, .. } = first[0].outcome else {
            panic!("{first:?}")
        };
        // Waiting for review or accepted, the session is held either way.
        let r = lib
            .stage_bytes(
                &backup(&[UPPER, LOWER]),
                None,
                true,
                true,
                IgnoreList::Applies,
            )
            .unwrap();
        assert_eq!(r[0].outcome, ImportOutcome::Duplicate { existing: upper });
        lib.accept_staged(&[upper]).unwrap();
        let r = lib
            .stage_bytes(
                &backup(&[UPPER, LOWER]),
                None,
                true,
                true,
                IgnoreList::Applies,
            )
            .unwrap();
        assert_eq!(r[0].outcome, ImportOutcome::Duplicate { existing: upper });
        assert!(
            matches!(r[1].outcome, ImportOutcome::Duplicate { .. }),
            "{r:?}"
        );
        assert_eq!(lib.staged().unwrap().len(), 1, "only the new session waits");
    }

    /// Stages `bytes` as the auto-import does, with what became of each.
    fn auto_import(lib: &Library, bytes: &[u8]) -> Vec<ImportOutcome> {
        lib.stage_bytes(bytes, None, true, true, IgnoreList::Applies)
            .unwrap()
            .into_iter()
            .map(|r| r.outcome)
            .collect()
    }

    #[test]
    fn a_session_skipped_for_good_is_left_alone_in_later_backups() {
        let (_dir, lib) = library();
        let [ImportOutcome::Staged { id: upper, .. }] = auto_import(&lib, &backup(&[UPPER]))[..]
        else {
            panic!()
        };
        lib.skip_staged(&[upper], true).unwrap();
        let r = auto_import(&lib, &backup(&[UPPER, LOWER]));
        assert_eq!(r[0], ImportOutcome::Ignored);
        assert!(matches!(r[1], ImportOutcome::Staged { .. }), "{r:?}");
        // By hand, the ignore list does not stop it.
        let r = import(&lib, &backup(&[UPPER, LOWER]));
        assert!(matches!(r[0], ImportOutcome::Imported { .. }), "{r:?}");
    }

    #[test]
    fn a_deleted_session_is_left_alone_until_its_file_is_allowed_again() {
        let (_dir, lib) = library();
        let first = backup(&[UPPER]);
        let [ImportOutcome::Staged { id: upper, .. }] = auto_import(&lib, &first)[..] else {
            panic!()
        };
        lib.accept_staged(&[upper]).unwrap();
        lib.delete_activity(upper).unwrap();
        let later = backup(&[UPPER, LOWER]);
        assert_eq!(auto_import(&lib, &later)[0], ImportOutcome::Ignored);
        lib.unignore_file(&originals::hash(&first)).unwrap();
        assert!(
            matches!(auto_import(&lib, &later)[0], ImportOutcome::Staged { .. }),
            "allowed again, the session is offered"
        );
    }

    #[test]
    fn reviewing_an_ignored_file_again_stages_its_session() {
        let (_dir, lib) = library();
        let first = backup(&[UPPER]);
        let [ImportOutcome::Staged { id: upper, .. }] = auto_import(&lib, &first)[..] else {
            panic!()
        };
        lib.skip_staged(&[upper], true).unwrap();
        let r = lib.review_ignored(&originals::hash(&first)).unwrap();
        assert!(
            matches!(r[0].outcome, ImportOutcome::Staged { .. }),
            "{r:?}"
        );
        assert!(
            matches!(
                auto_import(&lib, &backup(&[UPPER, LOWER]))[0],
                ImportOutcome::Duplicate { .. }
            ),
            "waiting for review again, it is held"
        );
    }

    #[test]
    fn a_session_changed_since_is_offered_again() {
        let (_dir, lib) = library();
        import(&lib, &backup(&[UPPER]));
        let r = import(&lib, &backup(&[UPPER_WITH_ANOTHER_SET]));
        assert!(
            matches!(r[0], ImportOutcome::LikelyDuplicate { .. }),
            "{r:?}"
        );
    }

    #[test]
    fn recordings_made_by_older_readers_are_worked_out_again() {
        let (_dir, lib) = library();
        let [ImportOutcome::Imported { id: upper }] = import(&lib, &backup(&[UPPER]))[..] else {
            panic!()
        };
        // As if an older reader had read the session differently.
        lib.conn()
            .execute(
                "UPDATE activity_recording SET recording = 'old', reader_version = 0",
                [],
            )
            .unwrap();
        let r = import(&lib, &backup(&[UPPER, LOWER]));
        assert_eq!(r[0], ImportOutcome::Duplicate { existing: upper });
    }

    #[test]
    fn sessions_imported_before_recordings_were_kept_are_known_from_their_originals() {
        let (_dir, lib) = library();
        let [ImportOutcome::Imported { id: upper }] = import(&lib, &backup(&[UPPER]))[..] else {
            panic!()
        };
        lib.conn()
            .execute("DELETE FROM activity_recording", [])
            .unwrap();
        let r = import(&lib, &backup(&[UPPER, LOWER]));
        assert_eq!(r[0], ImportOutcome::Duplicate { existing: upper });
        let kept: i64 = lib
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM activity_recording WHERE activity_id = ?1",
                [upper],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(kept, 1);
    }
}
