//! Re-reads stored activities from their original files after the readers
//! learn to keep more (see [`harrier_import::READER_VERSION`]), adding the
//! channels and fields the store lacks. Nothing stored is changed.

use harrier_core::{Activity, ActivityId, Streams};
use harrier_import::{READER_VERSION, normalise};
use harrier_store::activities;

use crate::import::merge_streams;
use crate::{Library, Result, originals};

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
        let fresh = self.original_streams(&self.activity(id)?);
        let conn = self.conn();
        if let Some(streams) = fresh {
            let added = merge_streams(&conn, id, &streams, 0)?;
            if !added.is_empty() {
                harrier_store::metrics::mark_activity_stale(&conn, id)?;
            }
        }
        activities::set_reader_version(&conn, id, READER_VERSION)?;
        Ok(())
    }

    /// The streams the current readers make of the activity's original
    /// file, if it is stored and still reads.
    fn original_streams(&self, a: &Activity) -> Option<Streams> {
        let stored = a.fields.file_hash.as_deref()?;
        // Files with several activities have `<hash>#<index>`.
        let (hash, index) = match stored.split_once('#') {
            Some((h, i)) => (h, i.parse::<usize>().ok()?),
            None => (stored, 0),
        };
        let ext = a.fields.format.extension();
        let bytes = [ext.to_string(), format!("{ext}.gz")]
            .iter()
            .map(|e| originals::path_for(self.root(), hash, e))
            .find_map(|p| std::fs::read(p).ok())?;
        let (_, raws) = harrier_import::parse(&bytes).ok()?;
        Some(normalise(raws.get(index)?).streams)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DuplicatePolicy, ImportOutcome};
    use harrier_core::Channel;
    use harrier_core::streams::finite_mean;

    #[test]
    fn rereads_outdated_activities_from_their_originals() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        // A ski with power.
        let ski = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../activities/20250102-112940-activity_17896212725.fit");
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
