//! A background job queue for long work (imports, recomputes, segment
//! matching). Submitting returns a job id at once; progress arrives through
//! a [`ProgressSink`], which the desktop app forwards as events.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use serde::{Deserialize, Serialize};
use specta::Type;

use harrier_core::{ActivityId, AthleteId};

use crate::auto_import::{ReadMode, modified_since as modified_since_at};
use crate::garmin::GarminAccount;
use crate::import::collect_files;
use crate::metrics::RecomputeScope;
use crate::{DuplicatePolicy, ImportOutcome, ImportReport, Library};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Job {
    /// Import files and folders, then compute metrics and match segments.
    Import {
        paths: Vec<PathBuf>,
        policy: DuplicatePolicy,
    },
    /// Import an entire GoldenCheetah athlete folder (profile, body metrics,
    /// thresholds/zones, seasons, activities and unconfirmed segments).
    ImportGcAthlete {
        folder: PathBuf,
        policy: DuplicatePolicy,
    },
    /// Read new files from watched folders: stage them for review or
    /// import them, as `mode` says. Files already read or in the ignore
    /// list are left alone, and with `modified_since`, files modified
    /// before it.
    AutoImport {
        paths: Vec<PathBuf>,
        mode: ReadMode,
        modified_since: Option<chrono::DateTime<chrono::Utc>>,
        /// A scan of whole folders, rather than files seen appearing; it
        /// reports as "Folder scan", so the UI can say when nothing is new.
        scan: bool,
    },
    /// Read the food tracker's weigh-ins (and trend weight) into body
    /// metrics, then recompute metrics that use the weights changed.
    SyncFoodTracker,
    /// Fetch new activities from Garmin Connect with the default key,
    /// from `since` on (by default, from a little before the last sync),
    /// and stage them for review or import them as the options say.
    SyncGarmin { since: Option<chrono::NaiveDate> },
    /// Match activities just accepted into the library against every
    /// segment.
    MatchSegments { activities: Vec<ActivityId> },
    /// Look for sessions recorded twice in the library: stack close pairs
    /// and move the rest to the review list (see [`crate::duplicates`]).
    ScanDuplicates,
    /// Re-read activities an older importer read from their original files,
    /// compute metrics for every stale activity, and look up the places of
    /// activities stored before places were recorded.
    Recompute,
    /// As `Recompute`, computing metrics for the activities `scope` covers:
    /// a recompute asked for, which includes those whose processing rules
    /// changed while set to recompute on request.
    RecomputeMetrics { scope: RecomputeScope },
    /// Read activities again from their original files, replacing what was
    /// read before (see [`Library::reread_activities`]), then compute their
    /// metrics and match their segments again.
    Reread { activities: Vec<ActivityId> },
    /// Match one segment against the whole history.
    RematchSegment { segment: i64 },
    /// Solve the adaptive training plan over the requested horizon.
    PlanSolve {
        horizon_start: chrono::NaiveDate,
        horizon_days: Option<u32>,
        fixed_days: Vec<(chrono::NaiveDate, String)>,
    },
    /// Refit one capacity model (or all capacities when `capacity` is `None`).
    ModelRefit { capacity: Option<String> },
    /// Back the library up: with `dated`, into a new dated folder in
    /// `folder` (the backup folder, recording how it went), keeping only
    /// the `keep` most recent there when given; else into `folder` itself,
    /// which must be empty.
    Backup {
        folder: PathBuf,
        dated: bool,
        keep: Option<u32>,
    },
    /// A backup that ran on its own (on a schedule, on close) but could
    /// not start, such as for want of a backup folder: recorded and
    /// reported as a failed backup, like one that failed part way.
    BackupRefused { why: String },
}

impl Job {
    /// Whether the job is one athlete's, rather than the library's (a
    /// backup).
    fn is_athletes(&self) -> bool {
        !matches!(self, Job::Backup { .. } | Job::BackupRefused { .. })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct JobProgress {
    pub job_id: u64,
    pub label: String,
    pub done: u32,
    pub total: u32,
    pub finished: bool,
    pub error: Option<String>,
    /// Per-file outcomes, on the final event of an import.
    pub reports: Vec<ImportReport>,
    /// What a finished job made, such as the folder a backup went into.
    pub detail: Option<String>,
    /// The athlete the job is for; none for the library's, such as a
    /// backup.
    pub athlete: Option<AthleteId>,
    /// The athletes with jobs queued behind this one, which it holds up
    /// as jobs run one at a time.
    pub waiting: Vec<AthleteId>,
}

pub trait ProgressSink: Send + Sync {
    fn progress(&self, p: JobProgress);
}

/// The jobs queued and not yet started, by id, with their athletes.
type Pending = Mutex<VecDeque<(u64, AthleteId)>>;

/// The athletes other than `athlete` (none: the library's) with jobs
/// queued, once each, in queue order.
fn waiting_behind(pending: &Pending, athlete: Option<AthleteId>) -> Vec<AthleteId> {
    let mut out: Vec<AthleteId> = Vec::new();
    for &(_, a) in pending.lock().unwrap_or_else(|p| p.into_inner()).iter() {
        if Some(a) != athlete && !out.contains(&a) {
            out.push(a);
        }
    }
    out
}

/// Stamps a job's progress with its athlete and the athletes waiting
/// behind it.
struct Stamped<'a> {
    sink: &'a dyn ProgressSink,
    athlete: Option<AthleteId>,
    pending: &'a Pending,
}

impl ProgressSink for Stamped<'_> {
    fn progress(&self, p: JobProgress) {
        self.sink.progress(JobProgress {
            athlete: self.athlete,
            waiting: waiting_behind(self.pending, self.athlete),
            ..p
        });
    }
}

/// Runs jobs one at a time on a worker thread, each for its athlete, so
/// the library's athletes share one queue.
pub struct Jobs {
    tx: Option<Sender<(u64, AthleteId, Job)>>,
    next: AtomicU64,
    pending: Arc<Pending>,
    worker: Option<JoinHandle<()>>,
}

impl Jobs {
    pub fn start(lib: Arc<Library>, sink: Arc<dyn ProgressSink>) -> Self {
        let (tx, rx) = channel::<(u64, AthleteId, Job)>();
        let pending: Arc<Pending> = Arc::default();
        let queued = pending.clone();
        let worker = std::thread::Builder::new()
            .name("harrier-jobs".into())
            .spawn(move || {
                for (id, athlete, job) in rx {
                    queued
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .retain(|(j, _)| *j != id);
                    let stamped = Stamped {
                        sink: sink.as_ref(),
                        athlete: job.is_athletes().then_some(athlete),
                        pending: &queued,
                    };
                    run(&lib.for_athlete(athlete), &stamped, id, job);
                }
            })
            .expect("spawn job worker");
        Self {
            tx: Some(tx),
            next: AtomicU64::new(1),
            pending,
            worker: Some(worker),
        }
    }

    /// Queues a job for `athlete` and returns its id.
    pub fn submit_for(&self, athlete: AthleteId, job: Job) -> u64 {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        if let Some(tx) = &self.tx {
            self.pending
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push_back((id, athlete));
            let _ = tx.send((id, athlete, job));
        }
        id
    }
}

/// Queues jobs for one athlete.
#[derive(Clone)]
pub struct AthleteJobs {
    jobs: Arc<Jobs>,
    athlete: AthleteId,
}

impl AthleteJobs {
    pub fn new(jobs: Arc<Jobs>, athlete: AthleteId) -> Self {
        Self { jobs, athlete }
    }

    /// Queues a job and returns its id.
    pub fn submit(&self, job: Job) -> u64 {
        self.jobs.submit_for(self.athlete, job)
    }

    /// The same queue, for another athlete.
    pub fn for_athlete(&self, athlete: AthleteId) -> Self {
        Self::new(self.jobs.clone(), athlete)
    }
}

impl Drop for Jobs {
    /// Finishes queued jobs before returning.
    fn drop(&mut self) {
        self.tx.take();
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

fn run(lib: &Library, sink: &dyn ProgressSink, id: u64, job: Job) {
    let emit = |label: &str, done: usize, total: usize| {
        sink.progress(JobProgress {
            job_id: id,
            label: label.into(),
            done: done as u32,
            total: total as u32,
            ..Default::default()
        })
    };
    let mut detail = None;
    // Metrics (staged activities' too, for their pages), then segments
    // for activities that joined the library.
    let after_import = |reports: Vec<ImportReport>| -> crate::Result<Vec<ImportReport>> {
        lib.recompute_stale(&mut |d, t| emit("Computing metrics", d, t))?;
        let new: Vec<ActivityId> = reports
            .iter()
            .filter_map(|r| match r.outcome {
                // A stacked import is a new merged activity too.
                ImportOutcome::Imported { id }
                | ImportOutcome::Replaced { id, .. }
                | ImportOutcome::Matched { existing: id, .. } => Some(id),
                _ => None,
            })
            .collect();
        lib.apply_equipment_rules(Some(&new))?;
        match_segments(lib, &new, &emit)?;
        lib.write_stream_catalog()?;
        Ok(reports)
    };
    let result: crate::Result<Vec<ImportReport>> = (|| match &job {
        Job::Import { paths, policy } => {
            // If the user picked or dropped a GoldenCheetah athlete folder
            // directly, run the full athlete-folder import automatically.
            if paths.len() == 1 && harrier_import::gc_athlete::looks_like_athlete_dir(&paths[0]) {
                let (_summary, reports) =
                    lib.import_gc_athlete(&paths[0], *policy, &mut |l, d, t| emit(l, d, t))?;
                return Ok(reports);
            }
            let files = collect_files(paths)?;
            let mut reports = Vec::new();
            for (i, f) in files.iter().enumerate() {
                reports.extend(lib.import_file(f, *policy));
                emit("Importing", i + 1, files.len());
            }
            after_import(reports)
        }
        Job::ImportGcAthlete { folder, policy } => {
            let (_summary, reports) =
                lib.import_gc_athlete(folder, *policy, &mut |l, d, t| emit(l, d, t))?;
            Ok(reports)
        }
        Job::AutoImport {
            paths,
            mode,
            modified_since,
            scan: _,
        } => {
            let files: Vec<PathBuf> = collect_files(paths)?
                .into_iter()
                .filter(|f| modified_since.is_none_or(|since| modified_since_at(f, since)))
                .collect();
            let mut reports = Vec::new();
            for (i, f) in files.iter().enumerate() {
                reports.extend(lib.auto_import_file(f, *mode));
                emit("Reading new files", i + 1, files.len());
            }
            after_import(reports)
        }
        Job::SyncFoodTracker => {
            emit("Reading the food tracker", 0, 1);
            lib.sync_food_tracker()?;
            lib.recompute_stale(&mut |d, t| emit("Computing metrics", d, t))?;
            Ok(vec![])
        }
        Job::SyncGarmin { since } => {
            let account = GarminAccount::default_account()?;
            let sync = lib.sync_garmin(&account, *since, &mut |d, t| {
                emit("Fetching from Garmin Connect", d, t)
            })?;
            let reports = after_import(sync.reports)?;
            match sync.stopped {
                Some(why) => Err(crate::ServiceError::Invalid(why)),
                None => Ok(reports),
            }
        }
        Job::MatchSegments { activities } => {
            match_segments(lib, activities, &emit)?;
            Ok(vec![])
        }
        Job::ScanDuplicates => {
            let reports = lib.scan_duplicates(&mut |d, t| emit("Looking for duplicates", d, t))?;
            lib.write_stream_catalog()?;
            Ok(reports)
        }
        Job::Recompute => recompute(lib, None, &emit),
        Job::RecomputeMetrics { scope } => recompute(lib, Some(*scope), &emit),
        Job::Reread { activities } => {
            let failed =
                lib.reread_activities(activities, &mut |d, t| emit("Re-reading files", d, t))?;
            lib.recompute_stale(&mut |d, t| emit("Computing metrics", d, t))?;
            let read: Vec<ActivityId> = activities
                .iter()
                .copied()
                .filter(|a| !failed.iter().any(|f| f.id == *a))
                .collect();
            match_segments(lib, &read, &emit)?;
            lib.write_stream_catalog()?;
            if failed.is_empty() {
                return Ok(vec![]);
            }
            let why: Vec<String> = failed
                .iter()
                .map(|f| format!("{} ({})", f.name, f.reason))
                .collect();
            Err(crate::ServiceError::Invalid(format!(
                "{} of {} not read again: {}",
                failed.len(),
                activities.len(),
                why.join("; ")
            )))
        }
        Job::RematchSegment { segment } => {
            lib.rematch_segment(*segment, &mut |d, t| emit("Matching segment", d, t))?;
            Ok(vec![])
        }
        Job::PlanSolve {
            horizon_start,
            horizon_days,
            fixed_days,
        } => {
            emit("Solving plan", 0, 1);
            lib.plan_solve(*horizon_start, *horizon_days, fixed_days.clone())?;
            emit("Solving plan", 1, 1);
            Ok(vec![])
        }
        Job::ModelRefit { capacity } => {
            emit("Fitting capacity model", 0, 1);
            lib.model_refit(capacity.as_deref())?;
            emit("Fitting capacity model", 1, 1);
            Ok(vec![])
        }
        Job::Backup {
            folder,
            dated,
            keep,
        } => {
            let progress = &mut |d, t| emit("Backing up", d, t);
            let made = if *dated {
                let made = lib.back_up_into(folder, *keep, progress);
                let why = made.as_ref().map_err(ToString::to_string);
                lib.record_backup(why.as_ref().copied().map_err(String::as_str))?;
                made?
            } else {
                lib.export_library_with(folder, progress)?;
                crate::backup::MadeBackup {
                    path: folder.clone(),
                    removed: Vec::new(),
                }
            };
            detail = Some(match made.removed.len() {
                0 => made.path.display().to_string(),
                n => format!(
                    "{} (deleted {n} older backup{})",
                    made.path.display(),
                    if n == 1 { "" } else { "s" }
                ),
            });
            Ok(vec![])
        }
        Job::BackupRefused { why } => {
            lib.record_backup(Err(why))?;
            Err(crate::ServiceError::Invalid(why.clone()))
        }
    })();
    let label = match job {
        Job::Import { .. } => "Import",
        Job::ImportGcAthlete { .. } => "GoldenCheetah import",
        Job::AutoImport { scan: true, .. } => "Folder scan",
        Job::AutoImport { .. } => "Auto-import",
        Job::SyncFoodTracker => "Food tracker",
        Job::SyncGarmin { .. } => "Garmin Connect",
        Job::MatchSegments { .. } => "Segments",
        Job::ScanDuplicates => "Duplicate scan",
        Job::Recompute | Job::RecomputeMetrics { .. } => "Metrics",
        Job::Reread { .. } => "Re-read",
        Job::RematchSegment { .. } => "Segment",
        Job::PlanSolve { .. } => "Plan",
        Job::ModelRefit { .. } => "Model refit",
        Job::Backup { .. } | Job::BackupRefused { .. } => "Backup",
    };
    let (error, reports) = match result {
        Ok(r) => (None, r),
        Err(e) => (Some(e.to_string()), vec![]),
    };
    sink.progress(JobProgress {
        job_id: id,
        label: label.into(),
        finished: true,
        error,
        reports,
        detail,
        ..Default::default()
    });
}

/// Re-reads activities an older importer read, rebuilds outdated groups,
/// computes metrics (for the activities `scope` covers, else the stale
/// ones) and looks up missing places.
fn recompute(
    lib: &Library,
    scope: Option<RecomputeScope>,
    emit: &dyn Fn(&str, usize, usize),
) -> crate::Result<Vec<ImportReport>> {
    lib.reread_outdated(&mut |d, t| emit("Re-reading files", d, t))?;
    lib.rebuild_outdated_groups()?;
    let progress = &mut |d, t| emit("Computing metrics", d, t);
    match scope {
        Some(scope) => lib.recompute(scope, progress)?,
        None => lib.recompute_stale(progress)?,
    };
    lib.place_unplaced(&mut |d, t| emit("Finding places", d, t))?;
    lib.write_stream_catalog()?;
    Ok(vec![])
}

fn match_segments(
    lib: &Library,
    activities: &[ActivityId],
    emit: &dyn Fn(&str, usize, usize),
) -> crate::Result<()> {
    for (i, a) in activities.iter().enumerate() {
        lib.match_activity_segments(*a)?;
        emit("Matching segments", i + 1, activities.len());
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    pub struct Collect(pub Mutex<Vec<JobProgress>>);
    impl ProgressSink for Collect {
        fn progress(&self, p: JobProgress) {
            self.0.lock().unwrap().push(p);
        }
    }

    #[test]
    fn import_job_reports_progress_and_outcomes() {
        harrier_fixtures::require!("activities");
        let dir = tempfile::tempdir().unwrap();
        let lib = Arc::new(Library::open(dir.path()).unwrap());
        let sink = Arc::new(Collect::default());
        let jobs = Jobs::start(lib.clone(), sink.clone());
        let fixtures = harrier_fixtures::path("activities");
        let id = jobs.submit_for(
            lib.athlete(),
            Job::Import {
                paths: vec![fixtures],
                policy: DuplicatePolicy::Ask,
            },
        );
        let id2 = jobs.submit_for(lib.athlete(), Job::Recompute);
        drop(jobs);
        let events = sink.0.lock().unwrap();
        let done = events
            .iter()
            .find(|e| e.job_id == id && e.finished)
            .unwrap();
        assert!(done.error.is_none());
        assert_eq!(done.reports.len(), 3);
        assert!(events.iter().any(|e| e.label == "Importing" && e.done == 3));
        assert!(events.iter().any(|e| e.job_id == id2 && e.finished));
        assert_eq!(lib.stale_count().unwrap(), 0);
    }

    #[test]
    fn progress_says_whose_job_it_is_and_who_waits_behind_it() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Arc::new(Library::open(dir.path()).unwrap());
        let (me, sam) = (lib.athlete(), lib.create_athlete("Sam").unwrap().id);
        let sink = Arc::new(Collect::default());
        let jobs = Jobs::start(lib.clone(), sink.clone());
        let (first, second) = {
            // The first job waits for the database while Sam's is queued.
            let _held = lib.conn();
            let first = jobs.submit_for(me, Job::Recompute);
            (first, jobs.submit_for(sam, Job::Recompute))
        };
        drop(jobs);
        let events = sink.0.lock().unwrap();
        let finished = |id| {
            events
                .iter()
                .find(|e| e.job_id == id && e.finished)
                .unwrap()
                .clone()
        };
        let (first, second) = (finished(first), finished(second));
        assert_eq!((first.athlete, first.waiting), (Some(me), vec![sam]));
        assert_eq!((second.athlete, second.waiting), (Some(sam), vec![]));
    }

    #[test]
    fn folder_scans_report_as_such_even_when_nothing_is_new() {
        let dir = tempfile::tempdir().unwrap();
        let inbox = tempfile::tempdir().unwrap();
        let lib = Arc::new(Library::open(dir.path()).unwrap());
        let sink = Arc::new(Collect::default());
        let jobs = Jobs::start(lib.clone(), sink.clone());
        let id = jobs.submit_for(
            lib.athlete(),
            Job::AutoImport {
                paths: vec![inbox.path().to_path_buf()],
                mode: ReadMode::REVIEW,
                modified_since: None,
                scan: true,
            },
        );
        drop(jobs);
        let events = sink.0.lock().unwrap();
        let done = events
            .iter()
            .find(|e| e.job_id == id && e.finished)
            .unwrap();
        assert_eq!(done.label, "Folder scan");
        assert!(done.reports.is_empty() && done.error.is_none());
    }

    #[test]
    fn backups_report_progress_and_where_they_went() {
        let dir = tempfile::tempdir().unwrap();
        let backups = tempfile::tempdir().unwrap();
        let lib = Arc::new(Library::open(dir.path()).unwrap());
        let sink = Arc::new(Collect::default());
        let jobs = AthleteJobs::new(
            Arc::new(Jobs::start(lib.clone(), sink.clone())),
            lib.athlete(),
        );
        let dated = jobs.submit(Job::Backup {
            folder: backups.path().to_path_buf(),
            dated: true,
            keep: None,
        });
        let chosen = backups.path().join("chosen");
        let plain = jobs.submit(Job::Backup {
            folder: chosen.clone(),
            dated: false,
            keep: None,
        });
        let kept = jobs.submit(Job::Backup {
            folder: backups.path().to_path_buf(),
            dated: true,
            keep: Some(1),
        });
        drop(jobs);
        let events = sink.0.lock().unwrap();
        let finished = |id| {
            events
                .iter()
                .find(|e| e.job_id == id && e.finished)
                .unwrap()
        };
        let made = finished(dated);
        assert_eq!(made.label, "Backup");
        assert_eq!(made.athlete, None, "the library's, not an athlete's");
        let path = PathBuf::from(made.detail.as_deref().unwrap());
        assert_eq!(path.parent(), Some(backups.path()));
        assert!(events.iter().any(|e| e.label == "Backing up"));
        assert_eq!(
            finished(plain).detail.as_deref(),
            Some(chosen.display().to_string().as_str())
        );
        let kept = finished(kept).detail.clone().unwrap();
        let (kept_path, note) = kept.split_once(" (").unwrap();
        assert_eq!(note, "deleted 1 older backup)");
        assert!(!path.exists(), "the first backup was deleted");
        assert!(chosen.exists(), "a folder not named as a backup stays");
        let last = lib
            .backup_status(&Default::default())
            .unwrap()
            .last
            .unwrap();
        assert_eq!(last.path.as_deref(), Some(kept_path), "recorded");
        assert_eq!(last.removed, 1);
    }
}
