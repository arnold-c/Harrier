//! Re-reads stored activities from their original files after the readers
//! learn to keep more (see [`harrier_import::READER_VERSION`]), adding the
//! channels and fields the store lacks, and the RPE and RIR of sets that
//! have none. Nothing stored is changed. Files left in watched folders are
//! read where they are, if still there.

use harrier_core::{Activity, ActivityId};
use harrier_import::{Normalised, READER_VERSION, normalise};
use harrier_store::activities;

use crate::import::merge_streams;
use crate::sets::fill_efforts;
use crate::{Library, Result};

impl Library {
    /// Re-reads every activity an older reader read, reporting progress as
    /// (done, total). Returns how many were re-read.
    pub fn reread_outdated(&self, progress: &mut dyn FnMut(usize, usize)) -> Result<usize> {
        let ids = activities::read_before(&self.conn(), self.athlete(), READER_VERSION)?;
        for (i, id) in ids.iter().enumerate() {
            self.reread(*id)?;
            progress(i + 1, ids.len());
        }
        Ok(ids.len())
    }

    /// Adds what the current readers find in the activity's original file.
    /// Activities without a readable original are only marked as re-read.
    fn reread(&self, id: ActivityId) -> Result<()> {
        let fresh = self.original(&self.activity(id)?);
        let conn = self.conn();
        if let Some(n) = fresh {
            let added = merge_streams(&conn, id, &n.streams, 0)?;
            // Only where the stored sets are the file's: sets edited or
            // merged since are left alone.
            let rated = fill_efforts(&conn, id, &n.sets)?;
            if !added.is_empty() || rated {
                harrier_store::metrics::mark_activity_stale(&conn, id)?;
            }
        }
        activities::set_reader_version(&conn, id, READER_VERSION)?;
        Ok(())
    }

    /// What the current readers make of the activity's original file, if
    /// it is stored or still where it was left, and still reads.
    fn original(&self, a: &Activity) -> Option<Normalised> {
        let stored = a.fields.file_hash.as_deref()?;
        // Files with several activities have `<hash>#<index>`.
        let index = match stored.split_once('#') {
            Some((_, i)) => i.parse::<usize>().ok()?,
            None => 0,
        };
        let bytes = self.original_bytes(stored, a.fields.source_path.as_deref())?;
        let (_, raws) = harrier_import::parse(&bytes).ok()?;
        Some(normalise(raws.get(index)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DuplicatePolicy, ImportOutcome};
    use harrier_core::streams::finite_mean;
    use harrier_core::{Channel, Streams};

    #[test]
    fn rereads_fill_missing_set_ratings() {
        let csv = "date,start_time,end_time,workout,workout_note,exercise,exercise_id,body_part,superset_id,set,set_type,side,weight,unit,reps,rpe,rir,distance_km,seconds
2025-07-21,2025-07-21 17:00,2025-07-21 18:00,Upper A,,Barbell Bench Press,0025,chest,,1,normal,,80,kg,5,,2,,
2025-07-21,2025-07-21 17:00,2025-07-21 18:00,Upper A,,Barbell Bench Press,0025,chest,,2,failure,,80,kg,4,,,,
";
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let reports = lib
            .import_bytes(csv.as_bytes(), Some("opengym.csv"), DuplicatePolicy::Ask)
            .unwrap();
        let ImportOutcome::Imported { id } = reports[0].outcome else {
            panic!("{reports:?}")
        };
        let rir = |lib: &Library| {
            lib.strength_sets(id)
                .unwrap()
                .iter()
                .map(|s| s.rir)
                .collect::<Vec<_>>()
        };
        assert_eq!(rir(&lib), vec![Some(2.0), Some(0.0)]);

        // As if read before failure sets were rated.
        {
            let conn = lib.conn();
            conn.execute("UPDATE strength_set SET rir = NULL WHERE set_idx = 1", [])
                .unwrap();
            conn.execute("UPDATE activity SET reader_version = 1", [])
                .unwrap();
        }
        lib.recompute_stale(&mut |_, _| ()).unwrap();
        assert_eq!(lib.reread_outdated(&mut |_, _| ()).unwrap(), 1);
        assert_eq!(rir(&lib), vec![Some(2.0), Some(0.0)]);
        assert_eq!(lib.stale_count().unwrap(), 1, "hard sets count again");

        // Sets changed since the import are left alone.
        {
            let conn = lib.conn();
            conn.execute(
                "UPDATE strength_set SET rir = NULL, reps = 3 WHERE set_idx = 1",
                [],
            )
            .unwrap();
            conn.execute("UPDATE activity SET reader_version = 1", [])
                .unwrap();
        }
        lib.reread_outdated(&mut |_, _| ()).unwrap();
        assert_eq!(rir(&lib), vec![Some(2.0), None]);
    }

    #[test]
    fn rereads_outdated_activities_from_their_originals() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        // A ski with power.
        let ski = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../test-files/activities/20250102-112940-activity_17896212725.fit");
        let ImportOutcome::Imported { id } = lib.import_file(&ski, DuplicatePolicy::Ask)[0].outcome
        else {
            panic!()
        };
        let full = lib.streams(id, &[]).unwrap();
        assert!(!full.field_infos().is_empty());
        assert_eq!(lib.reread_outdated(&mut |_, _| ()).unwrap(), 0);

        // As if read before fields were kept: no fields and no power.
        let mut old = Streams::new(full.len());
        for (c, v) in full.channels().filter(|(c, _)| *c != Channel::Power) {
            old.insert(c, v.to_vec());
        }
        {
            let conn = lib.conn();
            harrier_store::streams::save(&conn, id, &old).unwrap();
            conn.execute("UPDATE activity SET reader_version = 0", [])
                .unwrap();
        }
        lib.recompute_stale(&mut |_, _| ()).unwrap();
        assert_eq!(lib.stale_count().unwrap(), 0);

        assert_eq!(lib.reread_outdated(&mut |_, _| ()).unwrap(), 1);
        let again = lib.streams(id, &[]).unwrap();
        assert_eq!(again.field_infos(), full.field_infos());
        let mean = |s: &Streams| s.get(Channel::Power).and_then(finite_mean);
        assert!(mean(&full).is_some());
        assert_eq!(mean(&again), mean(&full));
        // Power came back, so the metrics are computed again.
        assert_eq!(lib.stale_count().unwrap(), 1);
        assert_eq!(lib.reread_outdated(&mut |_, _| ()).unwrap(), 0);
    }
}
