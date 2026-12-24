//! Re-reads stored activities from their original files. After the readers
//! learn to keep more (see [`harrier_import::READER_VERSION`]), every
//! activity an older reader read gains the channels and fields the store
//! lacks, and the RPE and RIR of sets that have none; nothing stored is
//! changed. A merge has no file of its own, so it gains what the
//! activities it keeps gained. Chosen activities can also be read again
//! replacing what was read before, as when a reader got a recording
//! wrong. Files left in watched folders are read where they are, if still
//! there.

use harrier_core::{Activity, ActivityId, Sport};
use harrier_import::{Normalised, POOL_LENGTH_TIMES, READER_VERSION, normalise_with};
use harrier_store::swims::{self, SwimState};
use harrier_store::{activities, merges, streams};

use crate::import::merge_streams;
use crate::sets::fill_efforts;
use crate::{Library, Result, ServiceError};

/// An activity that could not be read again, and why.
#[derive(Debug, Clone, PartialEq)]
pub struct RereadFailure {
    pub id: ActivityId,
    pub name: String,
    pub reason: String,
}

impl Library {
    /// Re-reads every activity an older reader read, reporting progress as
    /// (done, total). Returns how many were re-read.
    pub fn reread_outdated(&self, progress: &mut dyn FnMut(usize, usize)) -> Result<usize> {
        let ids = activities::read_before(&self.conn(), self.athlete(), READER_VERSION)?;
        let mistimed = activities::read_before(&self.conn(), self.athlete(), POOL_LENGTH_TIMES)?;
        for (i, id) in ids.iter().enumerate() {
            // A pool swim whose lengths were mistimed is read again
            // replacing what was read; failing that, as any other.
            let replaced = mistimed.contains(id)
                && self.is_pool_swim(*id)?
                && self.reread_replacing(*id).is_ok();
            if replaced || self.reread(*id)? {
                self.extend_merges_of(*id)?;
            }
            progress(i + 1, ids.len());
        }
        Ok(ids.len())
    }

    /// Passes the streams activity `part` gained up the merges kept with
    /// it, a merge of merges included.
    fn extend_merges_of(&self, part: ActivityId) -> Result<()> {
        let mut at = part;
        loop {
            let Some(merge) = merges::merged_into(&self.conn(), at)? else {
                return Ok(());
            };
            if !self.extend_merge(merge)? {
                return Ok(());
            }
            at = merge;
        }
    }

    /// Adds to merge `id` the streams it lacks that it gets when built
    /// again from the activities it keeps. Returns whether it gained any.
    fn extend_merge(&self, id: ActivityId) -> Result<bool> {
        let Some(rebuilt) = self.rebuild_merge(id)? else {
            return Ok(false);
        };
        let conn = self.conn();
        let (channels, fields) = merge_streams(&conn, id, &rebuilt.streams, 0)?;
        if !channels.is_empty() {
            harrier_store::metrics::mark_activity_stale(&conn, id)?;
        }
        Ok(!channels.is_empty() || !fields.is_empty())
    }

    /// Whether the activity was swum in a pool, so read from its lengths.
    fn is_pool_swim(&self, id: ActivityId) -> Result<bool> {
        let a = self.activity(id)?.fields;
        Ok(a.sport == Sport::Swim && a.sub_sport.as_deref() == Some("lap_swimming"))
    }

    /// Adds what the current readers find in the activity's original file.
    /// Activities without a readable original are only marked as re-read.
    /// Returns whether it gained streams.
    fn reread(&self, id: ActivityId) -> Result<bool> {
        let fresh = self.original(&self.activity(id)?);
        let conn = self.conn();
        let mut gained = false;
        if let Some(n) = fresh {
            let (channels, fields) = merge_streams(&conn, id, &n.streams, 0)?;
            gained = !channels.is_empty() || !fields.is_empty();
            // Only where the stored sets are the file's: sets edited or
            // merged since are left alone.
            let rated = fill_efforts(&conn, id, &n.sets)?;
            if !channels.is_empty() || rated {
                harrier_store::metrics::mark_activity_stale(&conn, id)?;
            }
            // Lengths read before readers kept them.
            if let Some(pool) = &n.pool
                && swims::load(&conn, id, SwimState::Read)?.is_none()
            {
                swims::save(&conn, id, SwimState::Read, pool)?;
            }
        }
        activities::set_reader_version(&conn, id, READER_VERSION)?;
        Ok(gained)
    }

    /// Reads activities again from their original files, replacing what was
    /// read from them: streams, laps, start, totals, device and places.
    /// What the user gave them (title, sport, RPE, notes and the rest), their
    /// sets and their test efforts stay. A merged activity that keeps the
    /// activities it was merged from reads those again and is built again
    /// from the plan it was built with. Reports progress as (done, total)
    /// and returns those that could not be read again.
    pub fn reread_activities(
        &self,
        ids: &[ActivityId],
        progress: &mut dyn FnMut(usize, usize),
    ) -> Result<Vec<RereadFailure>> {
        let mut failed = Vec::new();
        for (i, id) in ids.iter().enumerate() {
            if let Err(e) = self.reread_replacing(*id) {
                let name = self
                    .activity(*id)
                    .map(|a| a.fields.name)
                    .unwrap_or_default();
                failed.push(RereadFailure {
                    id: *id,
                    name,
                    reason: e.to_string(),
                });
            }
            progress(i + 1, ids.len());
        }
        Ok(failed)
    }

    fn reread_replacing(&self, id: ActivityId) -> Result<()> {
        let a = self.activity(id)?;
        let kept = merges::parts(&self.conn(), id)?;
        let fresh = if kept.is_empty() {
            self.original(&a).ok_or_else(|| {
                ServiceError::Invalid(match a.fields.file_hash {
                    Some(_) => "its original file is neither in the library nor where it was read".into(),
                    None => "it has no original file: it was entered by hand, or merged from activities that were not kept".into(),
                })
            })?
        } else {
            for p in &kept {
                self.reread_replacing(p.part)?;
            }
            self.rebuild_merge(id)?.ok_or_else(|| {
                ServiceError::Invalid("the plan it was merged with was not kept".into())
            })?
        };
        self.replace_recorded(id, &fresh)
    }

    /// Stores `n` as what was read of activity `id`, which has its metrics
    /// computed again.
    fn replace_recorded(&self, id: ActivityId, n: &Normalised) -> Result<()> {
        let mut recorded = n.activity.clone();
        recorded.places = crate::places::route_places(&n.streams);
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        streams::save(&tx, id, &n.streams)?;
        match &n.pool {
            Some(pool) => swims::save(&tx, id, SwimState::Read, pool)?,
            None => swims::delete(&tx, id, SwimState::Read)?,
        }
        activities::insert_laps(&tx, id, &n.laps)?;
        activities::set_recorded(&tx, id, &recorded)?;
        activities::set_reader_version(&tx, id, READER_VERSION)?;
        if let Some(recording) = &n.recording {
            harrier_store::recordings::save(&tx, id, recording, READER_VERSION)?;
        }
        fill_efforts(&tx, id, &n.sets)?;
        harrier_store::metrics::mark_activity_stale(&tx, id)?;
        tx.commit()?;
        drop(conn);
        // Edits by hand outlast reading the file again.
        self.apply_edited_distance(id)
    }

    /// What the current readers make of the activity's original file, if
    /// it is stored or still where it was left, and still reads.
    fn original(&self, a: &Activity) -> Option<Normalised> {
        let stored = a.fields.file_hash.as_deref()?;
        let index = crate::originals::index_in_file(stored)?;
        let bytes = self.original_bytes(stored, a.fields.source_path.as_deref())?;
        let (_, raws) = harrier_import::parse(&bytes).ok()?;
        let options = self.normalise_options().ok()?;
        Some(normalise_with(raws.get(index)?, &options))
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
    fn a_merge_gains_what_the_activities_it_keeps_gain() {
        // A run, its cadence in `RCAD` as GoldenCheetah keeps it.
        let gc = |cadence: bool, extra: &str| {
            let samples = (0..120)
                .map(|s| {
                    let rcad = if cadence {
                        format!(r#","RCAD":{}"#, 85 + s % 4)
                    } else {
                        String::new()
                    };
                    format!(
                        r#"{{"SECS":{s},"KM":{:.4},"KPH":12.0,"HR":{}{rcad}}}"#,
                        s as f64 * 0.0033,
                        130 + s % 25,
                    )
                })
                .collect::<Vec<_>>()
                .join(",");
            format!(
                r#"{{"RIDE":{{"STARTTIME":"2024/07/10 08:00:00 UTC ","TAGS":{{"Sport":"Run"}},"SAMPLES":[{samples}]{extra}}}}}"#
            )
        };
        let form_power = (0..120)
            .map(|s| format!(r#"{{"SECS":{s},"KM":0,"VALUE":{}}}"#, 60 + s % 5))
            .collect::<Vec<_>>()
            .join(",");
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let device = gc(false, "");
        lib.import_bytes(device.as_bytes(), Some("device.json"), DuplicatePolicy::Ask)
            .unwrap();
        let export = gc(
            true,
            &format!(
                r#","XDATA":[{{"NAME":"DEVELOPER","VALUE":"Form Power","UNIT":"Watts","SAMPLES":[{form_power}]}}]"#
            ),
        );
        let reports = lib
            .import_bytes(export.as_bytes(), Some("export.json"), DuplicatePolicy::Ask)
            .unwrap();
        let ImportOutcome::Matched {
            existing: merged, ..
        } = reports[0].outcome
        else {
            panic!("{reports:?}")
        };
        let has = |lib: &Library| {
            let s = lib.stored_streams(merged).unwrap();
            (s.has(Channel::Cadence), s.field("Form Power").is_some())
        };
        assert_eq!(has(&lib), (true, true));

        // As if the export were read before its cadence and XDATA were.
        {
            let conn = lib.conn();
            conn.execute(
                "DELETE FROM stream WHERE channel IN ('cadence', 'field:Form Power')",
                [],
            )
            .unwrap();
            conn.execute("UPDATE activity SET reader_version = 4", [])
                .unwrap();
        }
        lib.recompute_stale(&mut |_, _| ()).unwrap();
        assert_eq!(has(&lib), (false, false));

        lib.reread_outdated(&mut |_, _| ()).unwrap();
        assert_eq!(has(&lib), (true, true));
        assert!(lib.stale_count().unwrap() > 0, "cadence counts again");
    }

    #[test]
    fn rereads_outdated_activities_from_their_originals() {
        harrier_fixtures::require!("activities");
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        // A ski with power.
        let ski = harrier_fixtures::path("activities/20250102-112940-activity_17896212725.fit");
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

    #[test]
    fn pool_swims_with_mistimed_lengths_are_read_again_replacing_them() {
        const SWIM: &str = "20210809-191609-activity_7284381182.fit";
        harrier_fixtures::require!(SWIM);
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let id = imported(&lib, SWIM);
        lib.update_activity(
            id,
            &harrier_store::activities::ActivityPatch {
                name: Some("Pool".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let speed = |lib: &Library| {
            let s = lib.streams(id, &[Channel::Speed]).unwrap();
            finite_mean(s.get(Channel::Speed).unwrap()).unwrap()
        };
        let good = speed(&lib);

        // As an older reader stored it: every length far too slow.
        {
            let mut old = lib.streams(id, &[]).unwrap();
            let slow: Vec<f32> = old
                .get(Channel::Speed)
                .unwrap()
                .iter()
                .map(|v| v / 4.0)
                .collect();
            old.insert(Channel::Speed, slow);
            let conn = lib.conn();
            harrier_store::streams::save(&conn, id, &old).unwrap();
            conn.execute("UPDATE activity SET reader_version = 2", [])
                .unwrap();
        }
        assert!(speed(&lib) < good / 2.0);

        assert_eq!(lib.reread_outdated(&mut |_, _| ()).unwrap(), 1);
        assert!((speed(&lib) - good).abs() < 1e-6);
        assert_eq!(lib.activity(id).unwrap().fields.name, "Pool");

        // Lengths read before readers kept them are added.
        let lengths = |lib: &Library| {
            swims::load(&lib.conn(), id, SwimState::Read)
                .unwrap()
                .map(|p| p.lengths.len())
        };
        assert_eq!(lengths(&lib), Some(80));
        {
            let conn = lib.conn();
            swims::delete(&conn, id, SwimState::Read).unwrap();
            conn.execute("UPDATE activity SET reader_version = 3", [])
                .unwrap();
        }
        assert_eq!(lib.reread_outdated(&mut |_, _| ()).unwrap(), 1);
        assert_eq!(lengths(&lib), Some(80));
    }

    const RIDE: &str = "activities/20260201-110758-activity_21769983496.fit";
    const SKI: &str = "activities/20250102-112940-activity_17896212725.fit";

    fn imported(lib: &Library, fixture: &str) -> ActivityId {
        let path = harrier_fixtures::path(fixture);
        match lib.import_file(&path, DuplicatePolicy::Ask)[0].outcome {
            ImportOutcome::Imported { id } => id,
            ref o => panic!("{o:?}"),
        }
    }

    /// Stores half of the activity's streams, as a reader that got it wrong.
    fn spoil(lib: &Library, id: ActivityId) {
        let full = lib.streams(id, &[]).unwrap();
        let mut half = Streams::new(full.len() / 2);
        for (c, v) in full.channels() {
            half.insert(c, v[..full.len() / 2].to_vec());
        }
        harrier_store::streams::save(&lib.conn(), id, &half).unwrap();
    }

    #[test]
    fn chosen_activities_are_read_again_keeping_the_users_details() {
        harrier_fixtures::require!("activities");
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let id = imported(&lib, RIDE);
        let full = lib.streams(id, &[]).unwrap();
        lib.update_activity(
            id,
            &harrier_store::activities::ActivityPatch {
                name: Some("Hill reps".into()),
                rpe: Some(Some(7.0)),
                ..Default::default()
            },
        )
        .unwrap();
        spoil(&lib, id);
        lib.recompute_stale(&mut |_, _| ()).unwrap();

        assert!(
            lib.reread_activities(&[id], &mut |_, _| ())
                .unwrap()
                .is_empty()
        );
        assert_eq!(lib.streams(id, &[]).unwrap().len(), full.len());
        let a = lib.activity(id).unwrap().fields;
        assert_eq!((a.name.as_str(), a.rpe), ("Hill reps", Some(7.0)));
        assert_eq!(lib.stale_count().unwrap(), 1, "metrics computed again");
    }

    #[test]
    fn a_merge_keeping_its_parts_is_read_again_and_built_again() {
        use crate::merge::{MergeMode, MergeSources};
        harrier_fixtures::require!("activities");
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let (ski, ride) = (imported(&lib, SKI), imported(&lib, RIDE));
        let ids = [ski, ride];
        let setup = lib.suggest_merge(MergeMode::Join, &ids).unwrap();
        let merged = lib.preview_merge(&setup.plan, None).unwrap();
        lib.commit_merge(merged, &ids, MergeSources::Hide).unwrap();
        lib.update_activity(
            merged,
            &harrier_store::activities::ActivityPatch {
                name: Some("Ski then ride".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let len = lib.streams(merged, &[]).unwrap().len();
        let ride_len = lib.streams(ride, &[]).unwrap().len();
        spoil(&lib, ride);

        assert!(
            lib.reread_activities(&[merged], &mut |_, _| ())
                .unwrap()
                .is_empty()
        );
        assert_eq!(lib.streams(ride, &[]).unwrap().len(), ride_len);
        assert_eq!(lib.streams(merged, &[]).unwrap().len(), len);
        assert_eq!(lib.activity(merged).unwrap().fields.name, "Ski then ride");
    }

    #[test]
    fn activities_without_a_readable_file_are_reported() {
        use crate::merge::{MergeMode, MergeSources};
        harrier_fixtures::require!("activities");
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let ids = [imported(&lib, SKI), imported(&lib, RIDE)];
        let setup = lib.suggest_merge(MergeMode::Join, &ids).unwrap();
        let merged = lib.preview_merge(&setup.plan, None).unwrap();
        lib.commit_merge(merged, &ids, MergeSources::Delete)
            .unwrap();
        let failed = lib.reread_activities(&[merged], &mut |_, _| ()).unwrap();
        assert_eq!(failed.len(), 1);
        assert!(
            failed[0].reason.contains("no original file"),
            "{}",
            failed[0].reason
        );
    }
}
