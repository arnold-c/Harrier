//! The auto-import: files that appear in watched folders are read into
//! staged activities that wait for the user to accept, edit, merge or skip
//! them, or, without review, imported at once. Files skipped for good,
//! merged or deleted are listed in the ignore list and not offered again.
//! With "leave originals", a file is read where it is instead of being
//! copied into the library; a scan that finds it moved within the watched
//! folders records its new place.

use std::path::{Path, PathBuf};

use chrono::{DateTime, Utc};
use harrier_core::{Activity, ActivityId};
use harrier_import::normalise;
use harrier_store::activities::{self, Stage};
use harrier_store::imports::{self, IgnoreReason, IgnoredActivity, IgnoredFile, ImportMatch};
use harrier_store::{Connection, recordings, streams};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::import::insert;
use crate::jobs::Job;
use crate::matching::{Resolution, compare, match_by_time, near};
use crate::recordings::{IgnoreList, Seen};
use crate::{
    DuplicatePolicy, ImportOutcome, ImportReport, Library, Result, ServiceError, originals,
};

/// The setting the auto-import options are kept under.
pub const SETTING: &str = "auto_import";
/// The single watched folder of earlier versions, imported without review.
const LEGACY_SETTING: &str = "watch_folder";

/// Auto-import options.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct AutoImport {
    pub enabled: bool,
    /// Folders watched for new files, subfolders included.
    pub folders: Vec<PathBuf>,
    /// Hold new files for review; otherwise import them at once.
    pub review: bool,
    /// Look for files added while Harrier was closed, at start-up and when
    /// the folders change.
    pub scan_on_start: bool,
    /// Those scans read only files modified within this many days, so a
    /// large folder is quick to check; all files when unset. Files that
    /// appear while Harrier runs are always read.
    pub scan_days: Option<u32>,
    /// Leave files where they are instead of copying them into the
    /// library; their activities record where they are, for re-reading.
    pub leave_originals: bool,
}

/// How the auto-import reads a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ReadMode {
    /// Stage the file's activities for review; otherwise import them.
    pub review: bool,
    /// Leave the file where it is instead of copying it into the library.
    pub leave_originals: bool,
}

impl ReadMode {
    pub const REVIEW: ReadMode = ReadMode {
        review: true,
        leave_originals: false,
    };
    pub const IMPORT: ReadMode = ReadMode {
        review: false,
        leave_originals: false,
    };
}

impl Default for AutoImport {
    fn default() -> Self {
        Self {
            enabled: false,
            folders: Vec::new(),
            review: true,
            scan_on_start: true,
            scan_days: None,
            leave_originals: false,
        }
    }
}

impl AutoImport {
    /// The folders to watch, none when disabled.
    pub fn watched(&self) -> &[PathBuf] {
        if self.enabled { &self.folders } else { &[] }
    }

    pub fn mode(&self) -> ReadMode {
        ReadMode {
            review: self.review,
            leave_originals: self.leave_originals,
        }
    }
}

/// An activity waiting for review, with the library activity it matches
/// by time (a recording of the same session, or one it continues) and how
/// the two compare.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct StagedActivity {
    pub activity: Activity,
    pub likely_duplicate: Option<Activity>,
    pub matched: Option<ImportMatch>,
    /// A library activity a duplicate scan moved here, rather than a new
    /// file.
    pub from_library: bool,
}

/// Where a file the auto-import reads comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Origin {
    /// A watched folder: the file may be left there, and may move.
    Folder,
    /// An account, such as Garmin Connect: the file has no place of its
    /// own.
    Fetched,
}

/// The report of a file that could not be read.
fn failed(shown: &str, e: ServiceError) -> Vec<ImportReport> {
    vec![ImportReport {
        path: shown.to_string(),
        index: 0,
        outcome: ImportOutcome::Failed {
            error: e.to_string(),
        },
    }]
}

/// The path with links and `..` resolved as far as it exists.
pub(crate) fn real(p: &Path) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| match (p.parent(), p.file_name()) {
        (Some(parent), Some(name)) => real(parent).join(name),
        _ => p.to_path_buf(),
    })
}

/// How a folder lies relative to the library folder, if they overlap.
fn overlap(folder: &Path, root: &Path) -> Option<&'static str> {
    let (folder, root) = (real(folder), real(root));
    if folder == root {
        Some("is the library folder")
    } else if folder.starts_with(&root) {
        Some("is inside the library folder")
    } else if root.starts_with(&folder) {
        Some("holds the library folder")
    } else {
        None
    }
}

/// Whether the file was modified at or after `since`; true when that
/// cannot be told, so the file is read.
pub fn modified_since(path: &Path, since: DateTime<Utc>) -> bool {
    std::fs::metadata(path)
        .and_then(|m| m.modified())
        .map_or(true, |t| DateTime::<Utc>::from(t) >= since)
}

impl Library {
    pub fn auto_import(&self) -> Result<AutoImport> {
        if let Some(v) = self.athlete_setting(SETTING)? {
            return serde_json::from_value(v).map_err(|e| ServiceError::Invalid(e.to_string()));
        }
        // An earlier version's watched folder kept importing at once.
        Ok(match self.athlete_setting(LEGACY_SETTING)? {
            Some(serde_json::Value::String(folder)) => AutoImport {
                enabled: true,
                folders: vec![folder.into()],
                review: false,
                scan_on_start: false,
                scan_days: None,
                leave_originals: false,
            },
            _ => AutoImport::default(),
        })
    }

    /// The folders to watch: none when the auto-import is off, and never
    /// the library folder, a folder inside it or one holding it (its
    /// database changes all the time, and it keeps the original files).
    pub fn watched_folders(&self, options: &AutoImport) -> Vec<PathBuf> {
        options
            .watched()
            .iter()
            .filter(|f| overlap(f, self.root()).is_none())
            .cloned()
            .collect()
    }

    /// The job that reads files added to the watched folders while they
    /// were not watched, if scanning is on and there are folders; with
    /// `scan_days`, only files modified within them.
    pub fn scan_job(&self, options: &AutoImport) -> Option<Job> {
        options
            .scan_on_start
            .then(|| self.scan_folders_job(options, options.scan_days))
            .flatten()
    }

    /// A job reading the watched folders now, only files modified within
    /// `days` (all when `None`); `None` without folders to watch.
    pub fn scan_folders_job(&self, options: &AutoImport, days: Option<u32>) -> Option<Job> {
        let paths = self.watched_folders(options);
        (!paths.is_empty()).then(|| Job::AutoImport {
            paths,
            mode: options.mode(),
            modified_since: days.map(|d| Utc::now() - chrono::Duration::days(i64::from(d))),
            scan: true,
        })
    }

    /// Saves the options; fails for a folder that overlaps the library.
    pub fn set_auto_import(&self, options: &AutoImport) -> Result<()> {
        if let Some((folder, how)) = options
            .folders
            .iter()
            .find_map(|f| overlap(f, self.root()).map(|how| (f, how)))
        {
            return Err(ServiceError::Invalid(format!(
                "{} {how}; choose a folder outside the library",
                folder.display()
            )));
        }
        let value =
            serde_json::to_value(options).map_err(|e| ServiceError::Invalid(e.to_string()))?;
        self.set_athlete_setting(SETTING, &value)?;
        self.set_athlete_setting(LEGACY_SETTING, &serde_json::Value::Null)
    }

    /// Reads a file found in a watched folder. Files in the ignore list or
    /// already read are left alone (a file left in place that moved is
    /// relinked); others are staged for review, or without review,
    /// imported (likely duplicates are reported, not imported). A file with
    /// nothing readable is reported once, then ignored.
    pub fn auto_import_file(&self, path: &Path, mode: ReadMode) -> Vec<ImportReport> {
        let shown = path.display().to_string();
        match std::fs::read(path) {
            Ok(bytes) => self.read_new(&bytes, &shown, mode, Origin::Folder),
            Err(e) => failed(&shown, ServiceError::Io(shown.clone(), e)),
        }
    }

    /// Reads a file fetched from an account, such as Garmin Connect, as
    /// the auto-import reads a file found in a watched folder: one in the
    /// ignore list or already read is left alone, others are staged for
    /// review or imported as `review` says. The file is always kept in the
    /// library, as it has no place of its own; `source` names it.
    pub fn auto_import_bytes(&self, bytes: &[u8], source: &str, review: bool) -> Vec<ImportReport> {
        let mode = ReadMode {
            review,
            leave_originals: false,
        };
        self.read_new(bytes, source, mode, Origin::Fetched)
    }

    /// Reads a file the auto-import has not seen; see
    /// [`Library::auto_import_file`].
    fn read_new(
        &self,
        bytes: &[u8],
        shown: &str,
        mode: ReadMode,
        origin: Origin,
    ) -> Vec<ImportReport> {
        let report = |outcome| {
            vec![ImportReport {
                path: shown.to_string(),
                index: 0,
                outcome,
            }]
        };
        let result = (|| {
            let hash = originals::hash(bytes);
            let conn = self.conn();
            if imports::is_ignored(&conn, self.athlete(), &hash)? {
                return Ok(report(ImportOutcome::Ignored));
            }
            if let Some(existing) = activities::find_file(&conn, self.athlete(), &hash)? {
                drop(conn);
                if origin == Origin::Folder {
                    self.relink(existing, &hash, shown)?;
                }
                return Ok(report(ImportOutcome::Duplicate { existing }));
            }
            drop(conn);
            let keep = !mode.leave_originals;
            let read = if mode.review {
                self.stage_bytes(bytes, Some(shown), keep, true, IgnoreList::Applies)
            } else {
                self.import_bytes_keeping(
                    bytes,
                    Some(shown),
                    DuplicatePolicy::Ask,
                    keep,
                    IgnoreList::Applies,
                )
                .and_then(|reports| match origin {
                    Origin::Fetched => self.stage_likely_duplicates(bytes, shown, reports),
                    Origin::Folder => Ok(reports),
                })
            };
            let unreadable = match &read {
                Err(ServiceError::Import(_)) => true,
                Ok(reports) => reports.is_empty(),
                Err(_) => false,
            };
            if unreadable {
                imports::ignore(
                    &self.conn(),
                    self.athlete(),
                    &hash,
                    Some(shown),
                    IgnoreReason::Unreadable,
                )?;
            }
            read
        })();
        result.unwrap_or_else(|e| failed(shown, e))
    }

    /// Stages for review the activities of a fetched file that were left
    /// out as likely duplicates: unlike a file in a watched folder, it has
    /// no place to import them from by hand later.
    fn stage_likely_duplicates(
        &self,
        bytes: &[u8],
        shown: &str,
        reports: Vec<ImportReport>,
    ) -> Result<Vec<ImportReport>> {
        let likely = |r: &ImportReport| matches!(r.outcome, ImportOutcome::LikelyDuplicate { .. });
        if !reports.iter().any(likely) {
            return Ok(reports);
        }
        // Activities imported a moment ago are recognised as such.
        let staged = self.stage_bytes(bytes, Some(shown), true, true, IgnoreList::Applies)?;
        Ok(reports
            .into_iter()
            .zip(staged)
            .map(|(r, s)| if likely(&r) { s } else { r })
            .collect())
    }

    /// Records `path` as where a file left in place now is, when the
    /// library has no copy and its recorded place no longer holds it.
    fn relink(&self, existing: ActivityId, hash: &str, path: &str) -> Result<()> {
        if originals::stored(self.root(), hash).is_some() {
            return Ok(());
        }
        let recorded = self.activity(existing)?.fields.source_path;
        let holds = |p: &str| std::fs::read(p).is_ok_and(|b| originals::hash(&b) == hash);
        if recorded.as_deref() == Some(path) || recorded.as_deref().is_some_and(holds) {
            return Ok(());
        }
        Ok(activities::set_file_path(
            &self.conn(),
            self.athlete(),
            hash,
            path,
        )?)
    }

    /// Stores every activity in `bytes` for review, copying the file into
    /// the library when `keep_original`. With `fold`, an activity matching
    /// a library one within the tolerances is folded into it instead.
    /// Sessions the ignore list holds are left alone where `ignore_list`
    /// applies.
    pub fn stage_bytes(
        &self,
        bytes: &[u8],
        source_path: Option<&str>,
        keep_original: bool,
        fold: bool,
        ignore_list: IgnoreList,
    ) -> Result<Vec<ImportReport>> {
        let file = self.read_bytes(bytes, source_path)?;
        let mut reports = Vec::with_capacity(file.activities.len());
        let mut seen = Seen::new(ignore_list);
        for (i, n) in file.activities.iter().enumerate() {
            let outcome = match self.known(n, &mut seen)? {
                Some(outcome) => outcome,
                None => self.stage(n, fold)?,
            };
            reports.push(ImportReport {
                path: source_path.unwrap_or_default().to_string(),
                index: i as u32,
                outcome,
            });
        }
        if keep_original
            && reports.iter().any(|r| {
                matches!(
                    r.outcome,
                    ImportOutcome::Staged { .. } | ImportOutcome::Matched { .. }
                )
            })
        {
            originals::keep(self.root(), &file.hash, &file.ext, bytes)?;
        }
        // The parts stay staged should grouping them fail.
        let _ = self.group_file_parts(&file.parts, &reports);
        Ok(reports)
    }

    /// Stages one activity for review with the match it has, or folds it
    /// into a library activity it matches closely.
    fn stage(&self, n: &harrier_import::Normalised, fold: bool) -> Result<ImportOutcome> {
        let (m, likely_duplicate) = match self.resolve(n, fold)? {
            Resolution::Folded(outcome) => return Ok(outcome),
            Resolution::Unmatched => (None, None),
            Resolution::Candidate(m) => {
                let existing = m.existing;
                (Some(m), Some(existing))
            }
        };
        let mut conn = self.conn();
        let id = insert(&mut conn, n, Stage::Review)?;
        if let Some(m) = m {
            imports::save_match(&conn, id, &m)?;
        }
        Ok(ImportOutcome::Staged {
            id,
            likely_duplicate,
        })
    }

    /// Activities waiting for review, oldest first, each with the library
    /// activity it matches by time and how they compare.
    pub fn staged(&self) -> Result<Vec<StagedActivity>> {
        let tol = self.match_options()?.time_tolerance_s;
        let conn = self.conn();
        let staged = activities::staged(&conn, self.athlete(), Stage::Review)?;
        if staged.is_empty() {
            return Ok(Vec::new());
        }
        // Load library activities once and match in memory via binary search
        // so opening the review dialog with hundreds of GC duplicates is
        // instant; comparisons are measured once and remembered.
        let library = self.library_by_start(&conn)?;
        let duplicates = imports::duplicates(&conn)?;
        staged
            .into_iter()
            .map(|activity| {
                let a = &activity.fields;
                let from_library = duplicates.contains(&activity.id);
                let Some(t) = match_by_time(near(&library, a, tol), a, tol) else {
                    return Ok(StagedActivity {
                        activity,
                        likely_duplicate: None,
                        matched: None,
                        from_library,
                    });
                };
                let matched = match imports::saved_match(&conn, activity.id, t.existing.id)? {
                    Some(m) => m,
                    None => {
                        let have = streams::load(&conn, t.existing.id, &[])?;
                        let from = streams::load(&conn, activity.id, &[])?;
                        let m = compare(&t, &have, a, &from, tol);
                        imports::save_match(&conn, activity.id, &m)?;
                        m
                    }
                };
                Ok(StagedActivity {
                    likely_duplicate: Some(t.existing.clone()),
                    matched: Some(matched),
                    activity,
                    from_library,
                })
            })
            .collect()
    }

    /// Fails unless `id` is waiting at `stage`.
    pub(crate) fn expect_stage(&self, id: ActivityId, stage: Stage) -> Result<()> {
        let found = activities::stage(&self.conn(), id)?;
        if found == stage {
            Ok(())
        } else {
            Err(ServiceError::Invalid(format!(
                "activity {id} is not waiting for review"
            )))
        }
    }

    /// Library activities in start order, for matching staged ones to.
    fn library_by_start(&self, conn: &Connection) -> Result<Vec<Activity>> {
        let mut library =
            activities::list(conn, self.athlete(), &activities::ActivityFilter::default())?;
        library.sort_by_key(|a| a.fields.start_utc);
        Ok(library)
    }

    /// Moves staged activities into the library (library duplicates back
    /// into it). Each was decided about with the library activity the
    /// review offered it as a duplicate of, so a duplicate scan does not
    /// pair them again. Their segment efforts are still to be matched.
    pub fn accept_staged(&self, ids: &[ActivityId]) -> Result<()> {
        for id in ids {
            self.expect_stage(*id, Stage::Review)?;
        }
        let tol = self.match_options()?.time_tolerance_s;
        let conn = self.conn();
        let library = self.library_by_start(&conn)?;
        let tx = conn.unchecked_transaction()?;
        for id in ids {
            let a = activities::get(&tx, *id)?.fields;
            if let Some(t) = match_by_time(near(&library, &a, tol), &a, tol) {
                imports::decide(&tx, &[*id, t.existing.id])?;
            }
            activities::set_stage(&tx, *id, Stage::Library)?;
            imports::unmark_duplicate(&tx, *id)?;
        }
        tx.commit()?;
        drop(conn);
        self.apply_equipment_rules(Some(ids))?;
        Ok(())
    }

    /// Drops staged activities. With `forever`, their files go in the ignore
    /// list; otherwise the auto-import offers them again when it next sees
    /// them (at start-up, or when they change). A library duplicate skipped
    /// once is deleted as a library activity is: its file goes in the ignore
    /// list as deleted, where it can be reviewed again.
    pub fn skip_staged(&self, ids: &[ActivityId], forever: bool) -> Result<()> {
        for id in ids {
            self.expect_stage(*id, Stage::Review)?;
        }
        let duplicates = imports::duplicates(&self.conn())?;
        self.regrouping(ids, || {
            for id in ids {
                if forever {
                    self.ignore_file_of(*id, IgnoreReason::Skipped)?;
                } else if duplicates.contains(id) {
                    self.ignore_file_of(*id, IgnoreReason::Deleted)?;
                }
                activities::delete(&self.conn(), *id)?;
            }
            Ok(())
        })
    }

    /// Puts the file an activity came from in the ignore list, if it has
    /// one, with what it holds, and the session it recorded, so a file
    /// repeating it (a later backup of a lifting app) leaves it alone too.
    pub(crate) fn ignore_file_of(&self, id: ActivityId, reason: IgnoreReason) -> Result<()> {
        let a = self.activity(id)?.fields;
        if let Some(hash) = a.file_hash.as_deref() {
            let hash = originals::whole_file(hash);
            let recording = self.recording_of(id, &a)?;
            let conn = self.conn();
            imports::ignore(
                &conn,
                self.athlete(),
                hash,
                a.source_path.as_deref(),
                reason,
            )?;
            imports::describe(&conn, self.athlete(), hash, Some(&ignored_activity(&a)))?;
            if let Some(recording) = recording {
                recordings::ignore(&conn, self.athlete(), &recording, hash)?;
            }
        }
        Ok(())
    }

    /// Files the auto-import does not offer again, most recent first, with
    /// what they hold. Files ignored before that was kept are read for it
    /// once, from the library's copy or where they were.
    pub fn ignored_files(&self) -> Result<Vec<IgnoredFile>> {
        let unread = imports::undescribed(&self.conn(), self.athlete())?;
        for (hash, path) in unread {
            let held = self
                .original_bytes(&hash, path.as_deref())
                .and_then(|bytes| harrier_import::parse(&bytes).ok())
                .and_then(|(_, raws)| raws.first().map(normalise))
                .map(|n| ignored_activity(&n.activity));
            imports::describe(&self.conn(), self.athlete(), &hash, held.as_ref())?;
        }
        Ok(imports::ignored(&self.conn(), self.athlete())?)
    }

    /// Lets the auto-import offer a file again.
    pub fn unignore_file(&self, file_hash: &str) -> Result<()> {
        Ok(imports::unignore(&self.conn(), self.athlete(), file_hash)?)
    }

    /// Takes a file off the ignore list and stages it for review at once,
    /// never folding it into a library activity, so the user decides. Reads
    /// the library's copy, else the file where it was.
    pub fn review_ignored(&self, file_hash: &str) -> Result<Vec<ImportReport>> {
        let entry = imports::ignored_file(&self.conn(), self.athlete(), file_hash)?
            .ok_or_else(|| ServiceError::Invalid("that file is not in the ignore list".into()))?;
        let bytes = self
            .original_bytes(file_hash, entry.path.as_deref())
            .ok_or_else(|| {
                ServiceError::Invalid(format!(
                    "the file is neither in the library nor at {}",
                    entry.path.as_deref().unwrap_or("a known place")
                ))
            })?;
        // Asked for by hand, so the ignore list does not stop it.
        let reports = self.stage_bytes(
            &bytes,
            entry.path.as_deref(),
            false,
            false,
            IgnoreList::Overlooked,
        )?;
        self.unignore_file(file_hash)?;
        Ok(reports)
    }
}

/// What an ignored file's activity is, for finding the file.
fn ignored_activity(a: &harrier_core::NewActivity) -> IgnoredActivity {
    IgnoredActivity {
        start_utc: a.start_utc,
        tz_offset_s: a.tz_offset_s,
        sport: a.sport,
        sub_sport: a.sub_sport.clone(),
        name: a.name.clone(),
        duration_s: a.duration_s,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use harrier_core::Channel;
    use harrier_store::imports::MatchKind;

    const RIDE: &str = "20260201-110758-activity_21769983496.fit";
    const SKI: &str = "20250102-112940-activity_17896212725.fit";

    fn fixture(name: &str) -> PathBuf {
        harrier_fixtures::path("activities").join(name)
    }

    fn library() -> (tempfile::TempDir, Library) {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        (dir, lib)
    }

    fn staged_id(reports: &[ImportReport]) -> ActivityId {
        match reports[0].outcome {
            ImportOutcome::Staged { id, .. } => id,
            ref other => panic!("{other:?}"),
        }
    }

    #[test]
    fn options_default_to_review_and_read_the_old_watch_folder() {
        let (_dir, lib) = library();
        assert_eq!(lib.auto_import().unwrap(), AutoImport::default());
        assert!(lib.auto_import().unwrap().watched().is_empty());
        lib.set_athlete_setting(LEGACY_SETTING, &"/inbox".into())
            .unwrap();
        let old = lib.auto_import().unwrap();
        assert!(old.enabled && !old.review);
        assert_eq!(old.watched(), &[PathBuf::from("/inbox")]);

        let new = AutoImport {
            enabled: true,
            folders: vec!["/a".into(), "/b".into()],
            ..Default::default()
        };
        lib.set_auto_import(&new).unwrap();
        assert_eq!(lib.auto_import().unwrap(), new);
    }

    #[test]
    fn the_library_folder_is_never_watched() {
        let (dir, lib) = library();
        let inbox = dir.path().join("../inbox-beside-library");
        for (folder, ok) in [
            (dir.path().to_path_buf(), false),
            (dir.path().join("originals"), false),
            (dir.path().join("."), false),
            (dir.path().parent().unwrap().to_path_buf(), false),
            (inbox.clone(), true),
        ] {
            let options = AutoImport {
                enabled: true,
                folders: vec![folder.clone()],
                ..Default::default()
            };
            assert_eq!(
                lib.set_auto_import(&options).is_ok(),
                ok,
                "{}",
                folder.display()
            );
            assert_eq!(lib.watched_folders(&options).len(), usize::from(ok));
        }
    }

    #[test]
    fn scans_can_skip_files_not_modified_lately() {
        let (_dir, lib) = library();
        let downloads = tempfile::tempdir().unwrap();
        let inbox = downloads.path().to_path_buf();
        let old = inbox.join("old.fit");
        std::fs::write(&old, b"x").unwrap();
        let month_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(30 * 86_400);
        std::fs::File::options()
            .write(true)
            .open(&old)
            .unwrap()
            .set_modified(month_ago)
            .unwrap();
        let week_ago = Utc::now() - chrono::Duration::days(7);
        assert!(!modified_since(&old, week_ago));
        assert!(modified_since(&old, week_ago - chrono::Duration::days(30)));
        assert!(modified_since(&inbox.join("missing.fit"), week_ago));

        let mut options = AutoImport {
            enabled: true,
            folders: vec![inbox.clone()],
            ..Default::default()
        };
        let Some(Job::AutoImport {
            modified_since: None,
            paths,
            mode: ReadMode::REVIEW,
            scan: true,
        }) = lib.scan_job(&options)
        else {
            panic!("all files by default")
        };
        assert_eq!(paths, vec![inbox.clone()]);
        options.scan_days = Some(7);
        let Some(Job::AutoImport {
            modified_since: Some(since),
            ..
        }) = lib.scan_job(&options)
        else {
            panic!()
        };
        assert!((since - week_ago).num_seconds().abs() < 60);
        options.scan_on_start = false;
        assert_eq!(lib.scan_job(&options), None);
        // Scanning by hand works whether or not start-up scans are on.
        let Some(Job::AutoImport {
            modified_since: None,
            ..
        }) = lib.scan_folders_job(&options, None)
        else {
            panic!()
        };
        options.enabled = false;
        assert_eq!(lib.scan_folders_job(&options, Some(3)), None);
    }

    #[test]
    fn staged_files_wait_outside_the_library_until_accepted() {
        harrier_fixtures::require!("activities");
        let (dir, lib) = library();
        let reports = lib.auto_import_file(&fixture(RIDE), ReadMode::REVIEW);
        let id = staged_id(&reports);
        assert!(lib.list_activities(&Default::default()).unwrap().is_empty());
        let staged = lib.staged().unwrap();
        assert_eq!(staged.len(), 1);
        assert_eq!(staged[0].activity.id, id);
        assert!(staged[0].likely_duplicate.is_none());
        // Pages can show it, and the original is kept for accepting.
        assert!(lib.streams(id, &[]).unwrap().len() > 1000);
        let hash = lib.activity(id).unwrap().fields.file_hash.unwrap();
        assert!(originals::path_for(dir.path(), &hash, "fit").exists());

        // Seen again, the file is known.
        assert_eq!(
            lib.auto_import_file(&fixture(RIDE), ReadMode::REVIEW)[0].outcome,
            ImportOutcome::Duplicate { existing: id }
        );

        lib.accept_staged(&[id]).unwrap();
        assert!(lib.staged().unwrap().is_empty());
        assert_eq!(lib.list_activities(&Default::default()).unwrap()[0].id, id);
        assert!(lib.accept_staged(&[id]).is_err(), "only staged activities");
    }

    #[test]
    fn skipping_once_offers_the_file_again_and_skipping_for_good_does_not() {
        harrier_fixtures::require!("activities");
        let (_dir, lib) = library();
        let once = staged_id(&lib.auto_import_file(&fixture(RIDE), ReadMode::REVIEW));
        lib.skip_staged(&[once], false).unwrap();
        assert!(lib.activity(once).is_err());

        let again = staged_id(&lib.auto_import_file(&fixture(RIDE), ReadMode::REVIEW));
        lib.skip_staged(&[again], true).unwrap();
        assert_eq!(
            lib.auto_import_file(&fixture(RIDE), ReadMode::REVIEW)[0].outcome,
            ImportOutcome::Ignored
        );
        let ignored = lib.ignored_files().unwrap();
        assert_eq!(ignored[0].reason, IgnoreReason::Skipped);
        assert!(ignored[0].path.as_deref().unwrap().ends_with(RIDE));

        // Importing by hand still works.
        assert!(matches!(
            lib.import_file(&fixture(RIDE), DuplicatePolicy::Ask)[0].outcome,
            ImportOutcome::Imported { .. }
        ));
        lib.unignore_file(&ignored[0].file_hash).unwrap();
        assert!(lib.ignored_files().unwrap().is_empty());
    }

    #[test]
    fn unreadable_files_are_reported_once() {
        let (dir, lib) = library();
        let junk = dir.path().join("notes.txt");
        std::fs::write(&junk, "not an activity").unwrap();
        assert!(matches!(
            lib.auto_import_file(&junk, ReadMode::REVIEW)[0].outcome,
            ImportOutcome::Failed { .. }
        ));
        assert_eq!(
            lib.auto_import_file(&junk, ReadMode::REVIEW)[0].outcome,
            ImportOutcome::Ignored
        );
        assert_eq!(
            lib.ignored_files().unwrap()[0].reason,
            IgnoreReason::Unreadable
        );
    }

    #[test]
    fn without_review_files_are_imported_at_once() {
        harrier_fixtures::require!("activities");
        let (_dir, lib) = library();
        let r = lib.auto_import_file(&fixture(SKI), ReadMode::IMPORT);
        assert!(
            matches!(r[0].outcome, ImportOutcome::Imported { .. }),
            "{r:?}"
        );
        assert!(lib.staged().unwrap().is_empty());
    }

    #[test]
    fn staging_flags_a_likely_duplicate_of_a_library_activity() {
        harrier_fixtures::require!("activities");
        let (_dir, lib) = library();
        // The same ride from another device, already in the library.
        let bytes = std::fs::read(fixture(RIDE)).unwrap();
        let mut n = lib.read_bytes(&bytes, None).unwrap().activities.remove(0);
        n.activity.file_hash = Some("other-device".into());
        n.recording = None;
        let stored = insert(&mut lib.conn(), &n, Stage::Library).unwrap();

        let r = lib
            .stage_bytes(
                &bytes,
                Some("edge.fit"),
                true,
                false,
                IgnoreList::Overlooked,
            )
            .unwrap();
        assert!(
            matches!(r[0].outcome, ImportOutcome::Staged { likely_duplicate: Some(d), .. } if d == stored),
            "{r:?}"
        );
        let staged = lib.staged().unwrap();
        assert_eq!(staged[0].likely_duplicate.as_ref().unwrap().id, stored);
        let m = staged[0].matched.as_ref().unwrap();
        assert_eq!(
            (m.existing, m.kind, m.offset_s),
            (stored, MatchKind::Same, 0)
        );
        assert!(!m.streams.is_empty());
        assert!(m.streams.iter().all(|d| d.diff_pct == 0.0), "{m:?}");

        // Accepted, it is kept beside the library one: a duplicate scan
        // does not stack the two.
        let id = staged[0].activity.id;
        lib.accept_staged(&[id]).unwrap();
        assert!(lib.scan_duplicates(&mut |_, _| {}).unwrap().is_empty());
        assert!(lib.activity(id).is_ok() && lib.activity(stored).is_ok());
    }

    /// The ride in the library from another device, without one of the
    /// file's channels; returns its id and the channel left out.
    fn ride_from_another_device(lib: &Library) -> (ActivityId, Channel) {
        let bytes = std::fs::read(fixture(RIDE)).unwrap();
        let mut n = lib.read_bytes(&bytes, None).unwrap().activities.remove(0);
        n.activity.file_hash = Some("other-device".into());
        n.recording = None;
        let dropped = [Channel::Temp, Channel::Cadence, Channel::Power]
            .into_iter()
            .find(|c| n.streams.has(*c))
            .expect("a channel to leave out");
        n.streams.remove(dropped);
        (
            insert(&mut lib.conn(), &n, Stage::Library).unwrap(),
            dropped,
        )
    }

    #[test]
    fn a_file_matching_a_library_activity_is_stacked_as_a_merge_that_can_be_undone() {
        harrier_fixtures::require!("activities");
        let (_dir, lib) = library();
        let (stored, dropped) = ride_from_another_device(&lib);
        let r = lib.auto_import_file(&fixture(RIDE), ReadMode::REVIEW);
        let ImportOutcome::Matched {
            existing: merged,
            ref added,
        } = r[0].outcome
        else {
            panic!("{r:?}")
        };
        assert_eq!(added, &vec![dropped.as_str().to_string()]);
        assert!(lib.streams(merged, &[dropped]).unwrap().has(dropped));
        assert!(lib.staged().unwrap().is_empty());

        // A merge hiding both recordings, with the verdict, its file known
        // rather than ignored, so not offered again.
        let listed = lib.list_activities(&Default::default()).unwrap();
        assert_eq!(
            listed.iter().map(|a| a.id).collect::<Vec<_>>(),
            vec![merged]
        );
        let parts = lib.merged_from(merged).unwrap();
        assert_eq!(parts[0].id, stored);
        let verdict = lib.merge_verdict(merged).unwrap().unwrap();
        assert_eq!(verdict.measured.existing, stored);
        assert_eq!(verdict.time_tolerance_s, 60);
        assert!(verdict.tolerances.values().all(|t| *t == 1.0));
        assert_eq!(verdict.added, *added);
        assert!(lib.ignored_files().unwrap().is_empty());
        assert!(matches!(
            lib.auto_import_file(&fixture(RIDE), ReadMode::REVIEW)[0].outcome,
            ImportOutcome::Duplicate { .. }
        ));

        // Undoing it puts the library ride back and the file in review.
        lib.undo_merge(merged).unwrap();
        let listed = lib.list_activities(&Default::default()).unwrap();
        assert_eq!(
            listed.iter().map(|a| a.id).collect::<Vec<_>>(),
            vec![stored]
        );
        assert_eq!(lib.staged().unwrap()[0].activity.id, parts[1].id);
    }

    #[test]
    fn ignored_files_say_what_they_hold() {
        harrier_fixtures::require!("activities");
        let (_dir, lib) = library();
        let id = staged_id(&lib.auto_import_file(&fixture(SKI), ReadMode::REVIEW));
        lib.accept_staged(&[id]).unwrap();
        let ski = lib.activity(id).unwrap().fields;
        lib.delete_activity(id).unwrap();
        let held = lib.ignored_files().unwrap()[0].activity.clone().unwrap();
        assert_eq!((held.start_utc, held.sport), (ski.start_utc, ski.sport));

        // A file ignored before what it holds was kept is read for it.
        {
            let conn = lib.conn();
            conn.execute(
                "UPDATE import_ignore SET activity_json = NULL, activity_read = 0",
                [],
            )
            .unwrap();
        }
        let held = lib.ignored_files().unwrap()[0].activity.clone().unwrap();
        assert_eq!((held.start_utc, held.sport), (ski.start_utc, ski.sport));
        assert_eq!(held.name, ski.name);
    }

    #[test]
    fn without_auto_matching_a_close_match_waits_for_review() {
        harrier_fixtures::require!("activities");
        let (_dir, lib) = library();
        let (stored, _) = ride_from_another_device(&lib);
        lib.set_match_options(&crate::matching::MatchOptions {
            auto: false,
            ..Default::default()
        })
        .unwrap();
        let r = lib.auto_import_file(&fixture(RIDE), ReadMode::REVIEW);
        assert!(
            matches!(r[0].outcome, ImportOutcome::Staged { likely_duplicate: Some(d), .. } if d == stored),
            "{r:?}"
        );
    }

    #[test]
    fn fetched_files_are_read_like_watched_ones_and_always_kept() {
        harrier_fixtures::require!("activities");
        let (dir, lib) = library();
        let bytes = std::fs::read(fixture(RIDE)).unwrap();
        let id = staged_id(&lib.auto_import_bytes(&bytes, "Garmin Connect 1", true));
        let a = lib.activity(id).unwrap().fields;
        assert_eq!(a.source_path.as_deref(), Some("Garmin Connect 1"));
        let hash = a.file_hash.unwrap();
        assert!(originals::path_for(dir.path(), &hash, "fit").exists());
        assert_eq!(
            lib.auto_import_bytes(&bytes, "Garmin Connect 1", true)[0].outcome,
            ImportOutcome::Duplicate { existing: id }
        );
        lib.skip_staged(&[id], true).unwrap();
        assert_eq!(
            lib.auto_import_bytes(&bytes, "Garmin Connect 1", false)[0].outcome,
            ImportOutcome::Ignored
        );
    }

    #[test]
    fn likely_duplicates_of_fetched_files_wait_for_review() {
        harrier_fixtures::require!("activities");
        let (_dir, lib) = library();
        let (stored, _) = ride_from_another_device(&lib);
        lib.set_match_options(&crate::matching::MatchOptions {
            auto: false,
            ..Default::default()
        })
        .unwrap();
        let bytes = std::fs::read(fixture(RIDE)).unwrap();
        let r = lib.auto_import_bytes(&bytes, "Garmin Connect 1", false);
        assert!(
            matches!(r[0].outcome, ImportOutcome::Staged { likely_duplicate: Some(d), .. } if d == stored),
            "{r:?}"
        );
        assert_eq!(lib.staged().unwrap().len(), 1);
    }

    #[test]
    fn deleting_an_imported_activity_keeps_the_auto_import_away() {
        harrier_fixtures::require!("activities");
        let (_dir, lib) = library();
        let id = staged_id(&lib.auto_import_file(&fixture(SKI), ReadMode::REVIEW));
        lib.accept_staged(&[id]).unwrap();
        lib.delete_activity(id).unwrap();
        assert_eq!(
            lib.auto_import_file(&fixture(SKI), ReadMode::REVIEW)[0].outcome,
            ImportOutcome::Ignored
        );
        assert_eq!(
            lib.ignored_files().unwrap()[0].reason,
            IgnoreReason::Deleted
        );
    }
}
