//! The import pipeline: detect, parse, normalise, deduplicate, persist, and
//! keep the original file.

use std::path::Path;

use harrier_core::{ActivityId, Channel, RawPart, Streams};
use harrier_import::{NormaliseOptions, Normalised, normalise_with};
use harrier_store::activities::Stage;
use harrier_store::imports::{self, MatchKind};
use harrier_store::{Connection, activities, streams};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::matching::Resolution;
use crate::recordings::{IgnoreList, Seen};
use crate::{Library, Result, ServiceError, originals};

/// Setting holding the [`NormaliseOptions`].
pub const NORMALISE_SETTING: &str = "normalise";

/// What to do when an activity is a recording of the same session as one
/// already stored (see [`crate::matching`]) but not close enough to fold
/// into it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum DuplicatePolicy {
    /// Do nothing and report it, so the UI can ask.
    #[default]
    Ask,
    Skip,
    /// Delete the stored activity and import this one.
    Replace,
    /// Keep the stored activity and add channels it lacks from this one.
    Merge,
    /// Import it as a separate activity.
    Keep,
}

/// The result of importing one activity from a file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ImportOutcome {
    Imported {
        id: ActivityId,
    },
    /// The identical file was imported before.
    Duplicate {
        existing: ActivityId,
    },
    /// A similar activity exists; nothing was done (policy `ask`).
    LikelyDuplicate {
        existing: ActivityId,
    },
    Skipped {
        existing: ActivityId,
    },
    Replaced {
        id: ActivityId,
        replaced: ActivityId,
    },
    Merged {
        existing: ActivityId,
        channels: Vec<Channel>,
    },
    /// It matched a library activity within the tolerances and was stacked
    /// onto it: `existing` is the merged activity, which hides both until
    /// the merge is undone, and `added` what the file added to it (streams,
    /// fields and metadata, by name).
    Matched {
        existing: ActivityId,
        added: Vec<String>,
    },
    /// Read into the review list by the auto-import. `likely_duplicate` is
    /// a library activity it resembles.
    Staged {
        id: ActivityId,
        likely_duplicate: Option<ActivityId>,
    },
    /// The auto-import leaves this file, or this session of it, alone: it
    /// was skipped for good, merged into another activity, or deleted.
    Ignored,
    Failed {
        error: String,
    },
}

/// A file read and normalised, ready to store.
pub(crate) struct ReadFile {
    /// Hash of the whole file; activities of a file with several have
    /// `<hash>#<index>`.
    pub hash: String,
    /// Extension the original is kept under, such as `fit` or `gpx.gz`.
    pub ext: String,
    /// Each activity with its athlete, hash, source path and places set.
    pub activities: Vec<Normalised>,
    /// Each activity's place in a multisport file.
    pub parts: Vec<Option<RawPart>>,
}

/// One activity's outcome; `index` counts activities within the file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ImportReport {
    pub path: String,
    pub index: u32,
    pub outcome: ImportOutcome,
}

impl Library {
    /// Imports every activity in the file at `path`. Never fails as a whole:
    /// problems are reported per activity.
    pub fn import_file(&self, path: &Path, policy: DuplicatePolicy) -> Vec<ImportReport> {
        let shown = path.display().to_string();
        let failed = |e: String| {
            vec![ImportReport {
                path: shown.clone(),
                index: 0,
                outcome: ImportOutcome::Failed { error: e },
            }]
        };
        match std::fs::read(path) {
            Ok(bytes) => self
                .import_bytes(&bytes, Some(&shown), policy)
                .unwrap_or_else(|e| failed(e.to_string())),
            Err(e) => failed(e.to_string()),
        }
    }

    /// Imports every activity in `bytes`. `source_path` is recorded on the
    /// activity for reference.
    pub fn import_bytes(
        &self,
        bytes: &[u8],
        source_path: Option<&str>,
        policy: DuplicatePolicy,
    ) -> Result<Vec<ImportReport>> {
        self.import_bytes_keeping(bytes, source_path, policy, true, IgnoreList::Overlooked)
    }

    /// Imports every activity in `bytes`, copying the file into the
    /// library when `keep_original`; otherwise only `source_path` says
    /// where it is. Sessions the ignore list holds are left alone where
    /// `ignore_list` applies.
    pub(crate) fn import_bytes_keeping(
        &self,
        bytes: &[u8],
        source_path: Option<&str>,
        policy: DuplicatePolicy,
        keep_original: bool,
        ignore_list: IgnoreList,
    ) -> Result<Vec<ImportReport>> {
        let file = self.read_bytes(bytes, source_path)?;
        let parts = file.parts;
        let mut seen = Seen::new(ignore_list);
        let reports: Vec<ImportReport> = file
            .activities
            .into_iter()
            .enumerate()
            .map(|(i, n)| ImportReport {
                path: source_path.unwrap_or_default().to_string(),
                index: i as u32,
                outcome: self.store(n, policy, &mut seen).unwrap_or_else(|e| {
                    ImportOutcome::Failed {
                        error: e.to_string(),
                    }
                }),
            })
            .collect();
        if keep_original
            && reports.iter().any(|r| {
                matches!(
                    r.outcome,
                    ImportOutcome::Imported { .. }
                        | ImportOutcome::Replaced { .. }
                        | ImportOutcome::Merged { .. }
                        | ImportOutcome::Matched { .. }
                )
            })
        {
            originals::keep(self.root(), &file.hash, &file.ext, bytes)?;
        }
        // The parts stay imported should grouping them fail.
        let _ = self.group_file_parts(&parts, &reports);
        Ok(reports)
    }

    /// Imports one GoldenCheetah activity file with merge-aware duplicate
    /// handling:
    /// - Already-ignored (previously merged/skipped) files are left alone.
    /// - With `DuplicatePolicy::Ask`, a likely duplicate of an existing library
    ///   activity is staged at `Stage::Review` so the user can resolve conflicts
    ///   in the Merge UI (keeping one merged result and discarding the other).
    /// - With `DuplicatePolicy::Merge`, a likely duplicate is automatically
    ///   merged using Harrier's conflict-aware proposal (existing user edits
    ///   take precedence; FIT streams kept; GC metadata fills unedited blanks)
    ///   and both originals are replaced by the merged activity.
    pub fn import_gc_activity_file(
        &self,
        path: &Path,
        policy: DuplicatePolicy,
    ) -> Vec<ImportReport> {
        let shown = path.display().to_string();
        let failed = |e: String| {
            vec![ImportReport {
                path: shown.clone(),
                index: 0,
                outcome: ImportOutcome::Failed { error: e },
            }]
        };
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) => return failed(e.to_string()),
        };
        let hash = originals::hash(&bytes);
        if harrier_store::imports::is_ignored(&self.conn(), self.athlete(), &hash).unwrap_or(false)
        {
            return vec![ImportReport {
                path: shown,
                index: 0,
                outcome: ImportOutcome::Ignored,
            }];
        }
        let file = match self.read_bytes(&bytes, Some(&shown)) {
            Ok(f) => f,
            Err(e) => return failed(e.to_string()),
        };
        let mut reports = Vec::with_capacity(file.activities.len());
        let mut keep_orig = false;
        // The GoldenCheetah import leaves ignored files alone, as the
        // auto-import does.
        let mut seen = Seen::new(IgnoreList::Applies);
        for (i, n) in file.activities.into_iter().enumerate() {
            let outcome = self
                .store_gc_activity(n, policy, &mut seen)
                .unwrap_or_else(|e| ImportOutcome::Failed {
                    error: e.to_string(),
                });
            if matches!(
                outcome,
                ImportOutcome::Imported { .. }
                    | ImportOutcome::Replaced { .. }
                    | ImportOutcome::Merged { .. }
                    | ImportOutcome::Matched { .. }
                    | ImportOutcome::Staged { .. }
            ) {
                keep_orig = true;
            }
            reports.push(ImportReport {
                path: shown.clone(),
                index: i as u32,
                outcome,
            });
        }
        if keep_orig {
            let _ = originals::keep(self.root(), &file.hash, &file.ext, &bytes);
        }
        reports
    }

    /// Stores a GoldenCheetah activity. One that continues a library
    /// activity is staged with `Ask`, and imported otherwise.
    fn store_gc_activity(
        &self,
        n: Normalised,
        policy: DuplicatePolicy,
        seen: &mut Seen,
    ) -> Result<ImportOutcome> {
        if let Some(outcome) = self.known(&n, seen)? {
            return Ok(outcome);
        }
        let m = match self.resolve(&n, true)? {
            Resolution::Folded(outcome) => return Ok(outcome),
            Resolution::Candidate(m)
                if m.kind == MatchKind::Same || policy == DuplicatePolicy::Ask =>
            {
                m
            }
            Resolution::Candidate(_) | Resolution::Unmatched => {
                return Ok(ImportOutcome::Imported {
                    id: insert(&mut self.conn(), &n, Stage::Library)?,
                });
            }
        };
        let existing = m.existing;
        let mut conn = self.conn();
        match policy {
            DuplicatePolicy::Ask => {
                let staged_id = insert(&mut conn, &n, Stage::Review)?;
                imports::save_match(&conn, staged_id, &m)?;
                Ok(ImportOutcome::Staged {
                    id: staged_id,
                    likely_duplicate: Some(existing),
                })
            }
            DuplicatePolicy::Merge => {
                let staged_id = insert(&mut conn, &n, Stage::Review)?;
                drop(conn);
                let setup =
                    self.suggest_merge(crate::merge::MergeMode::Combine, &[existing, staged_id])?;
                let preview_id = self.preview_merge(&setup.plan, None)?;
                self.commit_merge(
                    preview_id,
                    &[existing, staged_id],
                    crate::merge::MergeSources::Hide,
                )?;
                Ok(ImportOutcome::Replaced {
                    id: preview_id,
                    replaced: existing,
                })
            }
            DuplicatePolicy::Skip => Ok(ImportOutcome::Skipped { existing }),
            DuplicatePolicy::Keep => Ok(ImportOutcome::Imported {
                id: insert(&mut conn, &n, Stage::Library)?,
            }),
            DuplicatePolicy::Replace => {
                let id = insert(&mut conn, &n, Stage::Library)?;
                let tx = conn.transaction()?;
                harrier_store::equipment::carry_equipment(&tx, existing, id)?;
                activities::delete(&tx, existing)?;
                tx.commit()?;
                Ok(ImportOutcome::Replaced {
                    id,
                    replaced: existing,
                })
            }
        }
    }

    /// How samples become 1 Hz streams, as set.
    pub fn normalise_options(&self) -> Result<NormaliseOptions> {
        Ok(match self.setting(NORMALISE_SETTING)? {
            Some(v) => {
                serde_json::from_value(v).map_err(|e| ServiceError::Invalid(e.to_string()))?
            }
            None => NormaliseOptions::default(),
        })
    }

    /// Sets how samples become 1 Hz streams, for files read from now on.
    pub fn set_normalise_options(&self, options: &NormaliseOptions) -> Result<()> {
        if let Some(problem) = options.problem() {
            return Err(ServiceError::Invalid(problem));
        }
        let value =
            serde_json::to_value(options).map_err(|e| ServiceError::Invalid(e.to_string()))?;
        self.set_setting(NORMALISE_SETTING, &value)
    }

    /// Parses and normalises every activity in `bytes`, ready to store.
    pub(crate) fn read_bytes(&self, bytes: &[u8], source_path: Option<&str>) -> Result<ReadFile> {
        let file_hash = originals::hash(bytes);
        let (format, raws) = harrier_import::parse(bytes)?;
        let many = raws.len() > 1;
        let options = self.normalise_options()?;
        let activities = raws
            .iter()
            .enumerate()
            .map(|(i, raw)| {
                let mut n = normalise_with(raw, &options);
                n.activity.athlete_id = self.athlete();
                n.activity.file_hash = Some(if many {
                    format!("{file_hash}#{i}")
                } else {
                    file_hash.clone()
                });
                n.activity.source_path = source_path.map(str::to_string);
                n.activity.places = crate::places::route_places(&n.streams);
                n
            })
            .collect();
        Ok(ReadFile {
            ext: originals::extension(format.extension(), bytes),
            hash: file_hash,
            activities,
            parts: raws.iter().map(|r| r.part).collect(),
        })
    }

    /// Stores an activity, folding it into a library activity it matches
    /// within the tolerances. One of the same session that does not match
    /// closely follows `policy`; one that continues another is imported.
    fn store(
        &self,
        n: Normalised,
        policy: DuplicatePolicy,
        seen: &mut Seen,
    ) -> Result<ImportOutcome> {
        if let Some(outcome) = self.known(&n, seen)? {
            return Ok(outcome);
        }
        let m = match self.resolve(&n, true)? {
            Resolution::Folded(outcome) => return Ok(outcome),
            Resolution::Candidate(m) if m.kind == MatchKind::Same => m,
            Resolution::Candidate(_) | Resolution::Unmatched => {
                return Ok(ImportOutcome::Imported {
                    id: insert(&mut self.conn(), &n, Stage::Library)?,
                });
            }
        };
        let existing = m.existing;
        let mut conn = self.conn();
        Ok(match policy {
            DuplicatePolicy::Ask => ImportOutcome::LikelyDuplicate { existing },
            DuplicatePolicy::Skip => ImportOutcome::Skipped { existing },
            DuplicatePolicy::Keep => ImportOutcome::Imported {
                id: insert(&mut conn, &n, Stage::Library)?,
            },
            DuplicatePolicy::Replace => {
                let id = insert(&mut conn, &n, Stage::Library)?;
                let tx = conn.transaction()?;
                harrier_store::equipment::carry_equipment(&tx, existing, id)?;
                activities::delete(&tx, existing)?;
                tx.commit()?;
                ImportOutcome::Replaced {
                    id,
                    replaced: existing,
                }
            }
            DuplicatePolicy::Merge => {
                crate::sets::stack_sets(&conn, existing, &n.sets)?;
                ImportOutcome::Merged {
                    existing,
                    channels: merge_streams(&conn, existing, &n.streams, m.offset_s)?.0,
                }
            }
        })
    }
}

/// Persists the activity, laps and streams at `stage` in one transaction.
pub(crate) fn insert(conn: &mut Connection, n: &Normalised, stage: Stage) -> Result<ActivityId> {
    let tx = conn.transaction()?;
    let id = activities::insert(&tx, &n.activity)?;
    activities::set_stage(&tx, id, stage)?;
    activities::set_reader_version(&tx, id, harrier_import::READER_VERSION)?;
    if let Some(recording) = &n.recording {
        harrier_store::recordings::save(&tx, id, recording, harrier_import::READER_VERSION)?;
    }
    activities::insert_laps(&tx, id, &n.laps)?;
    streams::save(&tx, id, &n.streams)?;
    if let Some(pool) = &n.pool {
        harrier_store::swims::save(&tx, id, harrier_store::swims::SwimState::Read, pool)?;
    }
    harrier_store::strength::save_sets(&tx, id, &n.sets)?;
    for &(start_s, end_s) in &n.test_intervals {
        let range_mean = |c: Channel| {
            let v = n.streams.get(c)?;
            let (a, b) = (
                start_s.floor().max(0.0) as usize,
                (end_s.ceil() as usize).min(v.len()),
            );
            (a < b)
                .then(|| harrier_metrics::series::mean(&v[a..b]))
                .flatten()
        };
        let t = harrier_store::cp::TestInterval {
            id: None,
            activity_id: id,
            start_s,
            end_s,
            duration_s: end_s - start_s,
            avg_power: range_mean(Channel::Power),
            avg_speed: range_mean(Channel::Speed),
        };
        harrier_store::cp::insert_test_interval(&tx, &t)?;
    }
    tx.commit()?;
    Ok(id)
}

/// The channels and fields `from` has that `have` lacks; never the moving
/// mask, which is worked out again.
pub(crate) fn missing_streams(have: &Streams, from: &Streams) -> (Vec<Channel>, Vec<String>) {
    let channels = from
        .channels()
        .map(|(c, _)| c)
        .filter(|c| *c != Channel::Moving && !have.has(*c))
        .collect();
    let fields = from
        .fields()
        .filter(|(k, _)| have.field(k).is_none())
        .map(|(k, _)| k.to_string())
        .collect();
    (channels, fields)
}

/// Adds the channels and fields of `from` that the stored activity lacks,
/// with sample `i` of `from` at second `i + offset` of the activity.
/// Returns the channels and fields added.
pub(crate) fn merge_streams(
    conn: &Connection,
    existing: ActivityId,
    from: &Streams,
    offset: i64,
) -> Result<(Vec<Channel>, Vec<String>)> {
    let mut have = streams::load(conn, existing, &[])?;
    let (added, new_fields) = missing_streams(&have, from);
    if added.is_empty() && new_fields.is_empty() {
        return Ok((added, new_fields));
    }
    if have.is_empty() {
        have = Streams::new(from.len().saturating_add_signed(offset as isize));
    }
    let align = |src: &[f32]| -> Vec<f32> {
        (0..have.len())
            .map(|i| {
                let j = i as i64 - offset;
                usize::try_from(j)
                    .ok()
                    .and_then(|j| src.get(j))
                    .copied()
                    .unwrap_or(f32::NAN)
            })
            .collect()
    };
    let channels: Vec<(Channel, Vec<f32>)> = added
        .iter()
        .map(|c| (*c, align(from.get(*c).expect("channel listed above"))))
        .collect();
    let fields: Vec<(&str, String, Vec<f32>)> = new_fields
        .iter()
        .map(|k| {
            let f = from.field(k).expect("field listed above");
            (k.as_str(), f.unit.clone(), align(&f.values))
        })
        .collect();
    for (c, values) in channels {
        have.insert(c, values);
    }
    for (k, unit, values) in fields {
        have.insert_field(k, &unit, values);
    }
    let tx = conn.unchecked_transaction()?;
    streams::save(&tx, existing, &have)?;
    if added.contains(&Channel::Lat) {
        activities::set_places(&tx, existing, &crate::places::route_places(&have))?;
    }
    tx.commit()?;
    Ok((added, new_fields))
}

/// Collects importable files under `paths`, descending into folders and
/// skipping hidden files.
pub fn collect_files(paths: &[impl AsRef<Path>]) -> Result<Vec<std::path::PathBuf>> {
    let mut out = Vec::new();
    for p in paths {
        let p = p.as_ref();
        if p.is_dir() {
            let mut entries: Vec<_> = std::fs::read_dir(p)
                .map_err(|e| ServiceError::Io(p.display().to_string(), e))?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|e| {
                    !e.file_name()
                        .is_some_and(|n| n.to_string_lossy().starts_with('.'))
                })
                .collect();
            entries.sort();
            out.extend(collect_files(&entries)?);
        } else if p.is_file() {
            out.push(p.to_path_buf());
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use harrier_import::normalise;
    use harrier_store::activities::ActivityFilter;
    use std::path::PathBuf;

    fn fixture(name: &str) -> PathBuf {
        harrier_fixtures::path("activities").join(name)
    }

    const RIDE: &str = "20260201-110758-activity_21769983496.fit";

    fn library() -> (tempfile::TempDir, Library) {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        (dir, lib)
    }

    #[test]
    fn imports_a_fit_file_and_keeps_the_original() {
        harrier_fixtures::require!("activities");
        let (dir, lib) = library();
        let reports = lib.import_file(&fixture(RIDE), DuplicatePolicy::Ask);
        let ImportOutcome::Imported { id } = reports[0].outcome else {
            panic!("{reports:?}")
        };
        let a = lib.activity(id).unwrap();
        assert_eq!(a.fields.sport, harrier_core::Sport::Bike);
        assert_eq!(lib.laps(id).unwrap().len(), 10);
        let hr = lib.streams(id, &[Channel::Hr]).unwrap();
        assert_eq!(hr.len(), 15604);
        let hash = a.fields.file_hash.unwrap();
        assert!(originals::path_for(dir.path(), &hash, "fit").exists());
    }

    #[test]
    fn same_file_twice_is_a_duplicate() {
        harrier_fixtures::require!("activities");
        let (_dir, lib) = library();
        let first = lib.import_file(&fixture(RIDE), DuplicatePolicy::Ask);
        let ImportOutcome::Imported { id } = first[0].outcome else {
            panic!()
        };
        let again = lib.import_file(&fixture(RIDE), DuplicatePolicy::Ask);
        assert_eq!(again[0].outcome, ImportOutcome::Duplicate { existing: id });
        assert_eq!(
            lib.list_activities(&ActivityFilter::default())
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn the_longest_gap_filled_is_a_setting() {
        let (_dir, lib) = library();
        assert_eq!(lib.normalise_options().unwrap().max_gap_s, 25.0);
        let strict = NormaliseOptions { max_gap_s: 10.0 };
        lib.set_normalise_options(&strict).unwrap();
        assert_eq!(lib.normalise_options().unwrap(), strict);
        assert!(
            lib.set_normalise_options(&NormaliseOptions { max_gap_s: 0.0 })
                .is_err()
        );
        assert_eq!(lib.normalise_options().unwrap(), strict);
    }

    #[test]
    fn similar_activity_follows_the_policy() {
        harrier_fixtures::require!("activities");
        let (_dir, lib) = library();
        let bytes = std::fs::read(fixture(RIDE)).unwrap();
        let ImportOutcome::Imported { id } = lib
            .import_bytes(&bytes, None, DuplicatePolicy::Ask)
            .unwrap()[0]
            .outcome
        else {
            panic!()
        };
        // Simulate a second device by importing a normalised copy under
        // another hash, with an extra channel.
        let (_, raws) = harrier_import::parse(&bytes).unwrap();
        let mut n = normalise(&raws[0]);
        n.activity.file_hash = Some("other-device".into());
        n.recording = None;
        let len = n.streams.len();
        n.streams.insert(Channel::Power, vec![200.0; len]);
        n.streams
            .insert_field("stance_time", "ms", vec![250.0; len]);

        // Folding close matches in is tested below; here, every one asks.
        let mut seen = Seen::new(IgnoreList::Overlooked);
        lib.set_match_options(&crate::matching::MatchOptions {
            auto: false,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(
            lib.store(n.clone(), DuplicatePolicy::Ask, &mut seen)
                .unwrap(),
            ImportOutcome::LikelyDuplicate { existing: id }
        );
        assert_eq!(
            lib.store(n.clone(), DuplicatePolicy::Skip, &mut seen)
                .unwrap(),
            ImportOutcome::Skipped { existing: id }
        );
        assert_eq!(
            lib.store(n.clone(), DuplicatePolicy::Merge, &mut seen)
                .unwrap(),
            ImportOutcome::Merged {
                existing: id,
                channels: vec![Channel::Power]
            }
        );
        assert_eq!(
            lib.streams(id, &[Channel::Power])
                .unwrap()
                .get(Channel::Power)
                .unwrap()[10],
            200.0
        );
        let merged = lib.streams(id, &[]).unwrap();
        assert_eq!(merged.field("stance_time").unwrap().values[10], 250.0);
        assert!(merged.field("enhanced_respiration_rate").is_some());

        let ImportOutcome::Replaced {
            id: new_id,
            replaced,
        } = lib.store(n, DuplicatePolicy::Replace, &mut seen).unwrap()
        else {
            panic!()
        };
        assert_eq!(replaced, id);
        assert!(lib.activity(id).is_err());
        assert!(lib.activity(new_id).is_ok());
    }

    #[test]
    fn a_close_match_is_folded_into_the_library_activity_whatever_the_policy() {
        harrier_fixtures::require!("activities");
        let (_dir, lib) = library();
        let bytes = std::fs::read(fixture(RIDE)).unwrap();
        let ImportOutcome::Imported { id } = lib
            .import_bytes(&bytes, None, DuplicatePolicy::Ask)
            .unwrap()[0]
            .outcome
        else {
            panic!()
        };
        let (_, raws) = harrier_import::parse(&bytes).unwrap();
        let mut n = normalise(&raws[0]);
        n.activity.file_hash = Some("other-device".into());
        n.recording = None;
        n.activity.rpe = Some(6.0);
        n.streams
            .insert_field("stance_time", "ms", vec![250.0; n.streams.len()]);
        let mut seen = Seen::new(IgnoreList::Overlooked);
        let ImportOutcome::Matched {
            existing: merged,
            added,
        } = lib
            .store(n.clone(), DuplicatePolicy::Keep, &mut seen)
            .unwrap()
        else {
            panic!()
        };
        assert_eq!(added, vec!["stance_time".to_string(), "rpe".to_string()]);
        assert_eq!(lib.merged_from(merged).unwrap()[0].id, id);
        let a = lib.activity(merged).unwrap().fields;
        assert_eq!(a.rpe, Some(6.0));
        assert!(a.edited_fields.is_empty(), "filled, not edited");
        assert!(
            lib.streams(merged, &[])
                .unwrap()
                .field("stance_time")
                .is_some()
        );
        assert_eq!(
            lib.list_activities(&ActivityFilter::default())
                .unwrap()
                .len(),
            1
        );

        // A different RPE is a conflict, so it is not folded in.
        n.activity.rpe = Some(9.0);
        n.activity.file_hash = Some("third-device".into());
        assert_eq!(
            lib.store(n, DuplicatePolicy::Ask, &mut seen).unwrap(),
            ImportOutcome::LikelyDuplicate { existing: merged }
        );
    }

    #[test]
    fn unreadable_files_are_reported() {
        let (dir, lib) = library();
        let junk = dir.path().join("junk.txt");
        std::fs::write(&junk, "hello").unwrap();
        let r = lib.import_file(&junk, DuplicatePolicy::Ask);
        assert!(matches!(r[0].outcome, ImportOutcome::Failed { .. }));
    }

    #[test]
    fn collects_files_recursively() {
        harrier_fixtures::require!("activities");
        let files = collect_files(&[fixture("")]).unwrap();
        assert!(files.len() >= 3);
    }
}
