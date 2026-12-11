//! The import pipeline: detect, parse, normalise, deduplicate, persist, and
//! keep the original file.

use std::path::Path;

use harrier_core::{ActivityId, Channel, NewActivity, Streams};
use harrier_import::{Normalised, normalise};
use harrier_store::activities::Stage;
use harrier_store::{Connection, activities, streams};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{Library, Result, ServiceError, originals};

/// Seconds between start times within which two activities may be the same.
pub const DUPLICATE_WINDOW_S: i64 = 60;
/// Maximum timezone offset shift (14 hours) to consider when matching
/// GoldenCheetah files whose `STARTTIME` was saved with the host's local
/// timezone instead of the recording's timezone.
const GC_TZ_SHIFT_WINDOW_S: i64 = 14 * 3600 + DUPLICATE_WINDOW_S;
/// Relative duration difference within which two activities may be the same.
pub const DUPLICATE_DURATION_TOLERANCE: f64 = 0.05;

/// What to do when an activity looks like one already stored (same sport,
/// start within 60 s, duration within 5%).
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
    /// Read into the review list by the auto-import. `likely_duplicate` is
    /// a library activity it resembles.
    Staged {
        id: ActivityId,
        likely_duplicate: Option<ActivityId>,
    },
    /// The auto-import leaves this file alone: it was skipped for good,
    /// merged into another activity, or deleted.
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
        self.import_bytes_keeping(bytes, source_path, policy, true)
    }

    /// Imports every activity in `bytes`, copying the file into the
    /// library when `keep_original`; otherwise only `source_path` says
    /// where it is.
    pub(crate) fn import_bytes_keeping(
        &self,
        bytes: &[u8],
        source_path: Option<&str>,
        policy: DuplicatePolicy,
        keep_original: bool,
    ) -> Result<Vec<ImportReport>> {
        let file = self.read_bytes(bytes, source_path)?;
        let reports: Vec<ImportReport> = file
            .activities
            .into_iter()
            .enumerate()
            .map(|(i, n)| ImportReport {
                path: source_path.unwrap_or_default().to_string(),
                index: i as u32,
                outcome: self
                    .store(n, policy)
                    .unwrap_or_else(|e| ImportOutcome::Failed {
                        error: e.to_string(),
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
                )
            })
        {
            originals::keep(self.root(), &file.hash, &file.ext, bytes)?;
        }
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
        if harrier_store::imports::is_ignored(&self.conn(), self.athlete(), &hash)
            .unwrap_or(false)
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
        for (i, n) in file.activities.into_iter().enumerate() {
            let outcome = self
                .store_gc_activity(n, policy)
                .unwrap_or_else(|e| ImportOutcome::Failed {
                    error: e.to_string(),
                });
            if matches!(
                outcome,
                ImportOutcome::Imported { .. }
                    | ImportOutcome::Replaced { .. }
                    | ImportOutcome::Merged { .. }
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

    fn store_gc_activity(&self, n: Normalised, policy: DuplicatePolicy) -> Result<ImportOutcome> {
        let mut conn = self.conn();
        let hash = n.activity.file_hash.as_deref().unwrap_or_default();
        if let Some(existing) = activities::find_by_hash(&conn, self.athlete(), hash)? {
            return Ok(ImportOutcome::Duplicate { existing });
        }
        let Some(existing) = likely_duplicate(&conn, &n.activity)? else {
            return Ok(ImportOutcome::Imported {
                id: insert(&mut conn, &n, Stage::Library)?,
            });
        };
        match policy {
            DuplicatePolicy::Ask => {
                let staged_id = insert(&mut conn, &n, Stage::Review)?;
                Ok(ImportOutcome::Staged {
                    id: staged_id,
                    likely_duplicate: Some(existing),
                })
            }
            DuplicatePolicy::Merge => {
                let staged_id = insert(&mut conn, &n, Stage::Review)?;
                drop(conn);
                let setup = self.suggest_merge(
                    crate::merge::MergeMode::Combine,
                    &[existing, staged_id],
                )?;
                let preview_id = self.preview_merge(&setup.plan, None)?;
                self.commit_merge(preview_id, &[existing, staged_id], true)?;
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
                let tx = conn.transaction()?;
                activities::delete(&tx, existing)?;
                tx.commit()?;
                Ok(ImportOutcome::Replaced {
                    id: insert(&mut conn, &n, Stage::Library)?,
                    replaced: existing,
                })
            }
        }
    }

    /// Parses and normalises every activity in `bytes`, ready to store.
    pub(crate) fn read_bytes(&self, bytes: &[u8], source_path: Option<&str>) -> Result<ReadFile> {
        let file_hash = originals::hash(bytes);
        let (format, raws) = harrier_import::parse(bytes)?;
        let many = raws.len() > 1;
        let activities = raws
            .iter()
            .enumerate()
            .map(|(i, raw)| {
                let mut n = normalise(raw);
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
            ext: originals::extension(format.source().extension(), bytes),
            hash: file_hash,
            activities,
        })
    }

    fn store(&self, n: Normalised, policy: DuplicatePolicy) -> Result<ImportOutcome> {
        let mut conn = self.conn();
        let hash = n.activity.file_hash.as_deref().unwrap_or_default();
        if let Some(existing) = activities::find_by_hash(&conn, self.athlete(), hash)? {
            return Ok(ImportOutcome::Duplicate { existing });
        }
        let Some(existing) = likely_duplicate(&conn, &n.activity)? else {
            return Ok(ImportOutcome::Imported {
                id: insert(&mut conn, &n, Stage::Library)?,
            });
        };
        Ok(match policy {
            DuplicatePolicy::Ask => ImportOutcome::LikelyDuplicate { existing },
            DuplicatePolicy::Skip => ImportOutcome::Skipped { existing },
            DuplicatePolicy::Keep => ImportOutcome::Imported {
                id: insert(&mut conn, &n, Stage::Library)?,
            },
            DuplicatePolicy::Replace => {
                let tx = conn.transaction()?;
                activities::delete(&tx, existing)?;
                tx.commit()?;
                ImportOutcome::Replaced {
                    id: insert(&mut conn, &n, Stage::Library)?,
                    replaced: existing,
                }
            }
            DuplicatePolicy::Merge => ImportOutcome::Merged {
                existing,
                channels: merge(&conn, existing, &n)?,
            },
        })
    }
}

fn duration_close(a: f64, b: f64) -> bool {
    let longest = a.max(b).max(1.0);
    (a - b).abs() / longest <= DUPLICATE_DURATION_TOLERANCE
}

fn distance_close(a: Option<f64>, b: Option<f64>) -> bool {
    match (a, b) {
        (Some(da), Some(db)) if da > 50.0 && db > 50.0 => {
            (da - db).abs() / da.max(db) <= DUPLICATE_DURATION_TOLERANCE
        }
        _ => false,
    }
}

fn sports_compatible(a: &NewActivity, b: &NewActivity) -> bool {
    if a.sport == b.sport {
        return true;
    }
    if a.sub_sport.is_some()
        && b.sub_sport.is_some()
        && a.sub_sport
            .as_deref()
            .zip(b.sub_sport.as_deref())
            .is_some_and(|(sa, sb)| sa.eq_ignore_ascii_case(sb))
    {
        return true;
    }
    matches!(
        (a.sport, b.sport),
        (harrier_core::Sport::Other, harrier_core::Sport::Strength)
            | (harrier_core::Sport::Strength, harrier_core::Sport::Other)
    ) || distance_close(a.distance_m, b.distance_m)
}

/// True when `delta_s` is within [`DUPLICATE_WINDOW_S`] of an integer multiple
/// of 30 minutes (a timezone offset difference, as happens when GoldenCheetah
/// converts a travel activity's local time using the host timezone).
fn looks_like_tz_shift(delta_s: i64) -> bool {
    let abs = delta_s.abs();
    if abs <= DUPLICATE_WINDOW_S || abs > GC_TZ_SHIFT_WINDOW_S {
        return false;
    }
    let rem = abs % 1800;
    rem <= DUPLICATE_WINDOW_S || (1800 - rem) <= DUPLICATE_WINDOW_S
}

/// Matches `a` against a pre-sorted (by `start_utc` ascending) slice of library
/// activities. Uses the same rules as [`likely_duplicate`] in O(log N) per lookup.
pub(crate) fn find_duplicate_in<'a>(
    sorted_asc: &'a [harrier_core::Activity],
    a: &NewActivity,
) -> Option<&'a harrier_core::Activity> {
    let t = a.start_utc.timestamp();
    let window = |half: i64| -> &'a [harrier_core::Activity] {
        let lo = sorted_asc.partition_point(|b| b.fields.start_utc.timestamp() < t - half);
        let hi = sorted_asc.partition_point(|b| b.fields.start_utc.timestamp() <= t + half);
        &sorted_asc[lo..hi]
    };

    let near = window(DUPLICATE_WINDOW_S);
    if let Some(exact) = near
        .iter()
        .find(|b| b.fields.sport == a.sport && duration_close(a.duration_s, b.fields.duration_s))
    {
        return Some(exact);
    }

    let is_gc = a.format == harrier_core::SourceFormat::GoldenCheetah;
    if let Some(compat) = near.iter().find(|b| {
        (is_gc || b.fields.format == harrier_core::SourceFormat::GoldenCheetah)
            && duration_close(a.duration_s, b.fields.duration_s)
            && sports_compatible(a, &b.fields)
    }) {
        return Some(compat);
    }

    let wide = window(GC_TZ_SHIFT_WINDOW_S);
    wide.iter().find(|b| {
        let gc_pair = is_gc || b.fields.format == harrier_core::SourceFormat::GoldenCheetah;
        if !gc_pair {
            return false;
        }
        let delta = (a.start_utc - b.fields.start_utc).num_seconds();
        looks_like_tz_shift(delta)
            && duration_close(a.duration_s, b.fields.duration_s)
            && (a.sport == b.fields.sport || distance_close(a.distance_m, b.fields.distance_m))
    })
}

/// A library activity that looks like `a`: same sport, a start within
/// [`DUPLICATE_WINDOW_S`] and a duration within
/// [`DUPLICATE_DURATION_TOLERANCE`]. When either activity is a GoldenCheetah
/// file, also checks compatible sport/sub-sport mappings (e.g. FIT `other/yoga`
/// vs GC `strength/yoga`) and timezone-shifted start times (within ±14 h on an
/// integer 30-minute boundary) with matching duration and sport or distance.
pub(crate) fn likely_duplicate(conn: &Connection, a: &NewActivity) -> Result<Option<ActivityId>> {
    let wide = activities::find_near(conn, a.athlete_id, a.start_utc, GC_TZ_SHIFT_WINDOW_S)?;
    Ok(find_duplicate_in(&wide, a).map(|b| b.id))
}

/// Persists the activity, laps and streams at `stage` in one transaction.
pub(crate) fn insert(conn: &mut Connection, n: &Normalised, stage: Stage) -> Result<ActivityId> {
    let tx = conn.transaction()?;
    let id = activities::insert(&tx, &n.activity)?;
    activities::set_stage(&tx, id, stage)?;
    activities::set_reader_version(&tx, id, harrier_import::READER_VERSION)?;
    activities::insert_laps(&tx, id, &n.laps)?;
    streams::save(&tx, id, &n.streams)?;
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

/// Adds channels and fields the stored activity lacks, aligned by start
/// time. Returns the channels added.
fn merge(conn: &Connection, existing: ActivityId, n: &Normalised) -> Result<Vec<Channel>> {
    let stored = activities::get(conn, existing)?;
    let offset = (n.activity.start_utc - stored.fields.start_utc).num_seconds();
    merge_streams(conn, existing, &n.streams, offset)
}

/// Adds the channels and fields of `from` that the stored activity lacks,
/// with sample `i` of `from` at second `i + offset` of the activity.
/// Returns the channels added.
pub(crate) fn merge_streams(
    conn: &Connection,
    existing: ActivityId,
    from: &Streams,
    offset: i64,
) -> Result<Vec<Channel>> {
    let mut have = streams::load(conn, existing, &[])?;
    let added: Vec<Channel> = from
        .channels()
        .map(|(c, _)| c)
        .filter(|c| *c != Channel::Moving && !have.has(*c))
        .collect();
    let new_fields: Vec<(&str, &str)> = from
        .fields()
        .filter(|(k, _)| have.field(k).is_none())
        .map(|(k, f)| (k, f.unit.as_str()))
        .collect();
    if added.is_empty() && new_fields.is_empty() {
        return Ok(added);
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
    let fields: Vec<(&str, &str, Vec<f32>)> = new_fields
        .iter()
        .map(|(k, unit)| {
            (
                *k,
                *unit,
                align(&from.field(k).expect("field listed above").values),
            )
        })
        .collect();
    for (c, values) in channels {
        have.insert(c, values);
    }
    for (k, unit, values) in fields {
        have.insert_field(k, unit, values);
    }
    let tx = conn.unchecked_transaction()?;
    streams::save(&tx, existing, &have)?;
    if added.contains(&Channel::Lat) {
        activities::set_places(&tx, existing, &crate::places::route_places(&have))?;
    }
    tx.commit()?;
    Ok(added)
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
    use harrier_store::activities::ActivityFilter;
    use std::path::PathBuf;

    fn fixture(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../test-files/activities")
            .join(name)
    }

    const RIDE: &str = "20260201-110758-activity_21769983496.fit";

    fn library() -> (tempfile::TempDir, Library) {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        (dir, lib)
    }

    #[test]
    fn imports_a_fit_file_and_keeps_the_original() {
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
    fn similar_activity_follows_the_policy() {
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
        let len = n.streams.len();
        n.streams.insert(Channel::Power, vec![200.0; len]);
        n.streams
            .insert_field("stance_time", "ms", vec![250.0; len]);

        assert_eq!(
            lib.store(n.clone(), DuplicatePolicy::Ask).unwrap(),
            ImportOutcome::LikelyDuplicate { existing: id }
        );
        assert_eq!(
            lib.store(n.clone(), DuplicatePolicy::Skip).unwrap(),
            ImportOutcome::Skipped { existing: id }
        );
        assert_eq!(
            lib.store(n.clone(), DuplicatePolicy::Merge).unwrap(),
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
        } = lib.store(n, DuplicatePolicy::Replace).unwrap()
        else {
            panic!()
        };
        assert_eq!(replaced, id);
        assert!(lib.activity(id).is_err());
        assert!(lib.activity(new_id).is_ok());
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
        let files = collect_files(&[fixture("")]).unwrap();
        assert!(files.len() >= 3);
    }
}
