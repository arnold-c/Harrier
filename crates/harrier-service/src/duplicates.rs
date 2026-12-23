//! A scan of the library for sessions recorded twice. Library activities
//! are matched to one another by time and compared on their streams and
//! metadata, as imports are (see [`crate::matching`]). For each pair, one
//! is kept: the one the user edited, else a device recording over a
//! GoldenCheetah export or a manual entry, else the one stored first.
//! Within the tolerances, the other is stacked onto it (whatever it has
//! that the kept one lacks is added, nothing replaced) and deleted; its
//! file goes in the ignore list with the verdict and its original stays
//! in the store, so it can be reviewed again. Other pairs wait in the
//! review list: the other activity leaves the library, marked as a
//! library duplicate, until the user accepts it back, merges or skips it.

use std::collections::HashSet;

use harrier_core::{Activity, ActivityId, SourceFormat};
use harrier_store::activities::{self, ActivityFilter, Stage};
use harrier_store::imports::{self, ImportMatch};
use harrier_store::streams;

use crate::matching::{TimeMatch, compare, match_by_time, near};
use crate::{ImportOutcome, ImportReport, Library, Result};

/// Whether `a` is kept over `b`: the one the user edited, else a device
/// recording over a GoldenCheetah export or a manual entry, else the one
/// stored first.
fn keeps(a: &Activity, b: &Activity) -> bool {
    let rank = |x: &Activity| {
        (
            x.fields.edited_fields.is_empty(),
            matches!(
                x.fields.format,
                SourceFormat::GoldenCheetah | SourceFormat::Manual
            ),
            x.id,
        )
    };
    rank(a) <= rank(b)
}

impl Library {
    /// Scans the library for sessions recorded twice: close pairs are
    /// stacked, others wait in the review list. Reports what became of each
    /// activity set aside: `Matched` when stacked onto the one kept,
    /// `Staged` when waiting for review.
    pub fn scan_duplicates(
        &self,
        progress: &mut dyn FnMut(usize, usize),
    ) -> Result<Vec<ImportReport>> {
        let options = self.match_options()?;
        let tol = options.time_tolerance_s;
        let mut library =
            activities::list(&self.conn(), self.athlete(), &ActivityFilter::default())?;
        library.sort_by_key(|a| a.fields.start_utc);
        let mut gone: HashSet<ActivityId> = HashSet::new();
        let mut reports = Vec::new();
        for i in 0..library.len() {
            progress(i + 1, library.len());
            // Each pair is met from its earlier activity; keep looking while
            // it stays (or the merge it was stacked into), so a session
            // recorded three times is caught whole.
            loop {
                let a = &library[i].clone();
                if gone.contains(&a.id) {
                    break;
                }
                let later: Vec<Activity> = near(&library[i + 1..], &a.fields, tol)
                    .iter()
                    .filter(|b| !gone.contains(&b.id))
                    .cloned()
                    .collect();
                let Some(t) = match_by_time(&later, &a.fields, tol) else {
                    break;
                };
                let b = t.existing;
                // The offset is from the kept activity's start to the other's.
                let (keep, other, offset_s) = if keeps(a, b) {
                    (a, b, -t.offset_s)
                } else {
                    (b, a, t.offset_s)
                };
                let kept = TimeMatch {
                    existing: keep,
                    kind: t.kind,
                    offset_s,
                };
                let have = streams::load(&self.conn(), keep.id, &[])?;
                let from = streams::load(&self.conn(), other.id, &[])?;
                let m = compare(&kept, &have, &other.fields, &from, tol);
                let outcome = if options.auto && options.accepts(&m) {
                    let outcome = self.stack(other.id, m, &options)?;
                    // The merged activity takes the kept one's place, so
                    // later pairs meet it.
                    if let ImportOutcome::Matched { existing, .. } = &outcome {
                        let merged = self.activity(*existing)?;
                        let keep_id = keep.id;
                        if let Some(slot) = library.iter_mut().find(|x| x.id == keep_id) {
                            *slot = merged;
                        }
                    }
                    outcome
                } else {
                    self.set_aside(other.id, &m)?;
                    ImportOutcome::Staged {
                        id: other.id,
                        likely_duplicate: Some(keep.id),
                    }
                };
                gone.insert(other.id);
                reports.push(ImportReport {
                    path: other.fields.source_path.clone().unwrap_or_default(),
                    index: 0,
                    outcome,
                });
            }
        }
        Ok(reports)
    }

    /// Moves a library activity to the review list as a duplicate, with the
    /// match found for it.
    fn set_aside(&self, id: ActivityId, m: &ImportMatch) -> Result<()> {
        let conn = self.conn();
        let tx = conn.unchecked_transaction()?;
        activities::set_stage(&tx, id, Stage::Review)?;
        imports::save_match(&tx, id, m)?;
        imports::mark_duplicate(&tx, id)?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DuplicatePolicy;
    use crate::import::insert;
    use crate::matching::MatchOptions;
    use harrier_store::activities::ActivityPatch;
    use harrier_store::imports::IgnoreReason;
    use std::path::PathBuf;

    const RIDE: &str = "20260201-110758-activity_21769983496.fit";

    fn fixture(name: &str) -> PathBuf {
        harrier_fixtures::path("activities").join(name)
    }

    /// A library with the ride imported, and the same ride from another
    /// device stored beside it (as from before matching), changed by `edit`.
    fn twice(
        edit: impl FnOnce(&mut harrier_import::Normalised),
    ) -> (tempfile::TempDir, Library, ActivityId, ActivityId) {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let ImportOutcome::Imported { id: first } =
            lib.import_file(&fixture(RIDE), DuplicatePolicy::Ask)[0].outcome
        else {
            panic!()
        };
        let bytes = std::fs::read(fixture(RIDE)).unwrap();
        let mut n = lib
            .read_bytes(&bytes, Some("/watch/other.fit"))
            .unwrap()
            .activities
            .remove(0);
        n.activity.file_hash = Some("other-device".into());
        edit(&mut n);
        let second = insert(&mut lib.conn(), &n, Stage::Library).unwrap();
        (dir, lib, first, second)
    }

    #[test]
    fn a_close_pair_is_stacked_onto_the_activity_edited() {
        harrier_fixtures::require!("activities");
        let (_dir, lib, first, second) = twice(|n| {
            n.streams
                .insert_field("stance_time", "ms", vec![250.0; n.streams.len()]);
            n.activity.weight_kg = Some(71.0);
        });
        // The second was edited, so it is kept and gains what the first has.
        lib.update_activity(
            second,
            &ActivityPatch {
                name: Some("Hill reps".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let r = lib.scan_duplicates(&mut |_, _| {}).unwrap();
        assert_eq!(r.len(), 1, "{r:?}");
        let ImportOutcome::Matched {
            existing: merged,
            ref added,
        } = r[0].outcome
        else {
            panic!("{r:?}")
        };
        assert!(added.is_empty());
        // A merge of the two, the kept one first, both hidden.
        let parts: Vec<ActivityId> = lib
            .merged_from(merged)
            .unwrap()
            .iter()
            .map(|a| a.id)
            .collect();
        assert_eq!(parts, vec![second, first]);
        let listed = lib.list_activities(&Default::default()).unwrap();
        assert_eq!(
            listed.iter().map(|a| a.id).collect::<Vec<_>>(),
            vec![merged]
        );
        let kept = lib.activity(merged).unwrap().fields;
        assert_eq!(kept.name, "Hill reps");
        assert_eq!(kept.weight_kg, Some(71.0));
        assert!(
            lib.streams(merged, &[])
                .unwrap()
                .field("stance_time")
                .is_some()
        );
        assert!(lib.ignored_files().unwrap().is_empty());
        // Nothing is left to find.
        assert!(lib.scan_duplicates(&mut |_, _| {}).unwrap().is_empty());
    }

    #[test]
    fn the_kept_activity_gains_what_the_other_has() {
        harrier_fixtures::require!("activities");
        let (_dir, lib, first, second) = twice(|n| {
            n.streams
                .insert_field("stance_time", "ms", vec![250.0; n.streams.len()]);
            n.activity.notes_md = "Windy".into();
        });
        // Neither edited: the one stored first is kept, and gains the
        // field and the notes only the second has.
        let r = lib.scan_duplicates(&mut |_, _| {}).unwrap();
        let ImportOutcome::Matched {
            existing: merged,
            ref added,
        } = r[0].outcome
        else {
            panic!("{r:?}")
        };
        assert_eq!(added, &vec!["stance_time".to_string(), "notes".to_string()]);
        assert_eq!(lib.merged_from(merged).unwrap()[0].id, first);
        assert!(
            lib.streams(merged, &[])
                .unwrap()
                .field("stance_time")
                .is_some()
        );
        assert_eq!(lib.activity(merged).unwrap().fields.notes_md, "Windy");
        let _ = second;
    }

    #[test]
    fn a_pair_not_close_enough_waits_for_review_marked_as_a_duplicate() {
        harrier_fixtures::require!("activities");
        let (_dir, lib, first, second) = twice(|n| n.activity.rpe = Some(8.0));
        lib.update_activity(
            first,
            &ActivityPatch {
                rpe: Some(Some(5.0)),
                ..Default::default()
            },
        )
        .unwrap();
        let r = lib.scan_duplicates(&mut |_, _| {}).unwrap();
        assert_eq!(
            r[0].outcome,
            ImportOutcome::Staged {
                id: second,
                likely_duplicate: Some(first)
            }
        );
        let staged = lib.staged().unwrap();
        assert_eq!(staged.len(), 1);
        assert!(staged[0].from_library);
        assert_eq!(staged[0].likely_duplicate.as_ref().unwrap().id, first);
        assert_eq!(staged[0].matched.as_ref().unwrap().conflicts, vec!["rpe"]);
        assert_eq!(
            lib.list_activities(&ActivityFilter::default())
                .unwrap()
                .len(),
            1
        );

        // Accepted, it is back in the library and no longer marked.
        lib.accept_staged(&[second]).unwrap();
        assert_eq!(
            lib.list_activities(&ActivityFilter::default())
                .unwrap()
                .len(),
            2
        );
        assert!(imports::duplicates(&lib.conn()).unwrap().is_empty());
    }

    #[test]
    fn skipping_a_library_duplicate_deletes_it_recoverably() {
        harrier_fixtures::require!("activities");
        let (_dir, lib, first, second) = twice(|n| n.activity.rpe = Some(8.0));
        lib.update_activity(
            first,
            &ActivityPatch {
                rpe: Some(Some(5.0)),
                ..Default::default()
            },
        )
        .unwrap();
        lib.scan_duplicates(&mut |_, _| {}).unwrap();
        lib.skip_staged(&[second], false).unwrap();
        assert!(lib.activity(second).is_err());
        let ignored = lib.ignored_files().unwrap();
        assert_eq!(ignored[0].reason, IgnoreReason::Deleted);
    }

    #[test]
    fn without_auto_stacking_every_pair_waits_for_review() {
        harrier_fixtures::require!("activities");
        let (_dir, lib, _, second) = twice(|_| {});
        lib.set_match_options(&MatchOptions {
            auto: false,
            ..Default::default()
        })
        .unwrap();
        let r = lib.scan_duplicates(&mut |_, _| {}).unwrap();
        assert!(
            matches!(r[0].outcome, ImportOutcome::Staged { id, .. } if id == second),
            "{r:?}"
        );
    }
}
