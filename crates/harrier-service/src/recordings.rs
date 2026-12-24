//! Sessions read before from another file. Each activity read from a file
//! keeps what it recorded (see [`harrier_import::recording`]), so a file
//! repeating a session already held, such as a lifting app's backup that
//! holds its whole history each time, leaves it alone. Activities imported
//! before recordings were kept, or whose recordings older readers worked
//! out, have theirs worked out from their original files when a session
//! starting at the same time is read.

use std::collections::HashMap;

use chrono::{DateTime, Utc};
use harrier_core::ActivityId;
use harrier_import::{Normalised, READER_VERSION};
use harrier_store::recordings;

use crate::{Library, Result, originals};

/// What each activity of the original files read during one import
/// recorded, by whole-file hash, so each file is read once.
#[derive(Debug, Default)]
pub(crate) struct ReadOriginals(HashMap<String, Vec<String>>);

impl Library {
    /// The activity in the library, the review list or a merge that
    /// recorded what `n` did, if any.
    pub(crate) fn same_recording(
        &self,
        n: &Normalised,
        read: &mut ReadOriginals,
    ) -> Result<Option<ActivityId>> {
        let Some(recording) = n.recording.as_deref() else {
            return Ok(None);
        };
        self.record_unrecorded(n.activity.start_utc, read)?;
        Ok(recordings::find(&self.conn(), self.athlete(), recording)?)
    }

    /// Works out from their originals what activities starting at `start`
    /// recorded, for those imported before recordings were kept or whose
    /// recordings older readers worked out.
    fn record_unrecorded(&self, start: DateTime<Utc>, read: &mut ReadOriginals) -> Result<()> {
        let unrecorded =
            recordings::unrecorded_at(&self.conn(), self.athlete(), start, READER_VERSION)?;
        for a in unrecorded {
            let whole = originals::whole_file(&a.file_hash).to_string();
            let in_file = read
                .0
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
            .stage_bytes(&backup(&[UPPER]), None, true, true)
            .unwrap();
        let ImportOutcome::Staged { id: upper, .. } = first[0].outcome else {
            panic!("{first:?}")
        };
        // Waiting for review or accepted, the session is held either way.
        let r = lib
            .stage_bytes(&backup(&[UPPER, LOWER]), None, true, true)
            .unwrap();
        assert_eq!(r[0].outcome, ImportOutcome::Duplicate { existing: upper });
        lib.accept_staged(&[upper]).unwrap();
        let r = lib
            .stage_bytes(&backup(&[UPPER, LOWER]), None, true, true)
            .unwrap();
        assert_eq!(r[0].outcome, ImportOutcome::Duplicate { existing: upper });
        assert!(
            matches!(r[1].outcome, ImportOutcome::Duplicate { .. }),
            "{r:?}"
        );
        assert_eq!(lib.staged().unwrap().len(), 1, "only the new session waits");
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
