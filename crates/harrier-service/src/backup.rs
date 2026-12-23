//! Library backups, restores and resets. A backup is a folder with a
//! consistent copy of the database (SQLite `VACUUM INTO`), the original
//! files (those left in watched folders too), the plugins and the chart
//! scripts.
//! Scripts are backed up from wherever their folder is and restored into
//! the library's own `charts`, so a restore never writes into a folder
//! outside the library. The restored library forgets any other scripts
//! folder, so it uses the restored scripts.
//! With a backup folder set, backups go into it, each in a folder of its
//! own named by when it was made: on request, on a cron schedule, and
//! when a client closes, as the [`BackupOptions`] say. The folder must be
//! in the [`FolderRoots`] the host allows, when it was set and each time a
//! backup goes into it, and the host's [`BackupConfig`] can fix the
//! options in place of the library's (harrier-server's environment).
//! With a number to keep, each backup into the backup folder is followed
//! by deleting the oldest beyond it, of the folders Harrier made there
//! only (named `harrier-backup-<time>`, holding a database).

use std::path::{Path, PathBuf};

use chrono::{DateTime, Local, NaiveDateTime};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;

use crate::chart_scripts::FOLDER_SETTING;
use crate::cron::CronSchedule;
use crate::folder_roots::FolderRoots;
use crate::library::{LIBRARY_FOLDERS, database_files, library_entries};
use crate::{DATABASE_FILE, Library, Result, ServiceError};

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<u64> {
    if !from.exists() {
        return Ok(0);
    }
    std::fs::create_dir_all(to)?;
    let mut n = 0;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            n += copy_tree(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
            n += 1;
        }
    }
    Ok(n)
}

/// The setting holding the backup folder, a path on the library's computer.
pub const BACKUP_FOLDER_SETTING: &str = "backup_folder";

/// The setting holding the [`BackupOptions`].
const OPTIONS_SETTING: &str = "backup_options";

/// The setting recording the [`LastBackup`].
const LAST_SETTING: &str = "backup_last";

/// The steps of a backup, for its progress.
const STEPS: usize = 5;

/// When backups go into the backup folder on their own.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct BackupOptions {
    /// Back up each time a client closes: the app, or a browser tab on a
    /// server's pages.
    pub on_close: bool,
    /// A cron schedule (see [`crate::cron`]), such as `0 3 * * *` for
    /// every day at 3:00, or none.
    pub schedule: Option<String>,
    /// How many backups to keep in the backup folder, the most recent;
    /// all when none.
    pub keep: Option<u32>,
}

impl BackupOptions {
    /// `Ok` when the options make sense: a schedule that reads, and at
    /// least one backup kept.
    pub fn check(&self) -> Result<()> {
        self.cron()?;
        if self.keep == Some(0) {
            return Err(ServiceError::Invalid("keep at least one backup".into()));
        }
        Ok(())
    }

    /// The schedule, read; `None` when there is none.
    pub fn cron(&self) -> Result<Option<CronSchedule>> {
        self.schedule
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| {
                s.parse()
                    .map_err(|e| ServiceError::Invalid(format!("backup schedule: {e}")))
            })
            .transpose()
    }
}

/// What the host fixes about backups beyond the library's settings, such
/// as harrier-server's options.
#[derive(Debug, Clone, Default)]
pub struct BackupConfig {
    /// The folders the backup folder may be in.
    pub roots: FolderRoots,
    /// A schedule taking the place of the library's.
    pub schedule: Option<CronSchedule>,
    /// Whether to back up when a client closes, in place of the library's.
    pub on_close: Option<bool>,
    /// How many backups to keep, in place of the library's choice: `0`
    /// for all of them.
    pub keep: Option<u32>,
}

impl BackupConfig {
    /// `options`, with what the host fixes in their place.
    pub fn apply(&self, options: BackupOptions) -> BackupOptions {
        BackupOptions {
            on_close: self.on_close.unwrap_or(options.on_close),
            schedule: self
                .schedule
                .as_ref()
                .map(ToString::to_string)
                .or(options.schedule),
            keep: match self.keep {
                Some(0) => None,
                Some(n) => Some(n),
                None => options.keep,
            },
        }
    }
}

/// A backup made into the backup folder.
#[derive(Debug, Clone, PartialEq)]
pub struct MadeBackup {
    /// Its folder.
    pub path: PathBuf,
    /// The older backups deleted to keep only the number asked for.
    pub removed: Vec<PathBuf>,
}

/// The last backup into the backup folder, or the last try.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct LastBackup {
    /// When, as an RFC 3339 local time.
    pub at: String,
    /// Where it went, when it was made.
    pub path: Option<String>,
    /// Why it was not, when it failed.
    pub error: Option<String>,
    /// How many older backups were deleted after it, to keep only the
    /// number asked for.
    #[serde(default)]
    pub removed: u32,
}

/// Backups as the settings show them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct BackupStatus {
    /// The library's own options.
    pub options: BackupOptions,
    /// A schedule the host sets in place of the library's.
    pub fixed_schedule: Option<String>,
    /// Whether the host backs up when a client closes, in place of the
    /// library's choice.
    pub fixed_on_close: Option<bool>,
    /// How many backups the host keeps, in place of the library's choice:
    /// `0` for all of them.
    pub fixed_keep: Option<u32>,
    /// When the next scheduled backup is, as an RFC 3339 local time.
    pub next: Option<String>,
    pub last: Option<LastBackup>,
    /// Why backups into the backup folder would not run now, such as a
    /// folder outside the ones the host allows, or none set while backups
    /// run on their own.
    pub problem: Option<String>,
}

/// The start of the name of each backup folder Harrier makes.
const BACKUP_PREFIX: &str = "harrier-backup-";

/// How the time in a backup folder's name is written.
const STAMP: &str = "%Y-%m-%d-%H%M%S";

/// A folder in `folder` not yet there for a backup made `at`.
fn dated_backup(folder: &Path, at: DateTime<Local>) -> PathBuf {
    let base = format!("{BACKUP_PREFIX}{}", at.format(STAMP));
    (1..)
        .map(|i| match i {
            1 => folder.join(&base),
            _ => folder.join(format!("{base}-{i}")),
        })
        .find(|p| !p.exists())
        .expect("some name is free")
}

/// Where a folder Harrier made for a backup comes among the others: the
/// time and count in its name. `None` for any other name.
fn backup_order(name: &str) -> Option<(String, u32)> {
    let rest = name.strip_prefix(BACKUP_PREFIX)?;
    let stamp = rest.get(..17)?;
    NaiveDateTime::parse_from_str(stamp, STAMP).ok()?;
    let count = match &rest[17..] {
        "" => 1,
        more => more.strip_prefix('-')?.parse().ok().filter(|n| *n >= 2)?,
    };
    Some((stamp.to_string(), count))
}

/// Deletes the oldest backups Harrier made in `folder` beyond the `keep`
/// most recent, `made` (the one just made) always among them. Only
/// folders named as Harrier names them and holding a database count;
/// links are left alone. Returns those deleted.
fn prune_backups(folder: &Path, made: &Path, keep: u32) -> Result<Vec<PathBuf>> {
    let io = |p: &Path| {
        let p = p.display().to_string();
        move |e| ServiceError::Io(p, e)
    };
    let mut older: Vec<((String, u32), PathBuf)> = std::fs::read_dir(folder)
        .map_err(io(folder))?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| Some((backup_order(e.file_name().to_str()?)?, e.path())))
        .filter(|(_, p)| p != made && p.join(DATABASE_FILE).is_file())
        .collect();
    older.sort();
    let extra = older.len().saturating_sub(keep.saturating_sub(1) as usize);
    older
        .into_iter()
        .take(extra)
        .map(|(_, p)| {
            std::fs::remove_dir_all(&p).map_err(io(&p))?;
            Ok(p)
        })
        .collect()
}

impl Library {
    /// The backup folder, when one is set.
    pub fn backup_folder(&self) -> Result<Option<PathBuf>> {
        Ok(match self.setting(BACKUP_FOLDER_SETTING)? {
            Some(Value::String(s)) if !s.trim().is_empty() => Some(PathBuf::from(s.trim())),
            _ => None,
        })
    }

    /// Sets the backup folder, one of `roots`, or clears it with `None`.
    pub fn set_backup_folder(&self, folder: Option<&Path>, roots: &FolderRoots) -> Result<()> {
        if let Some(folder) = folder {
            roots.check(folder)?;
        }
        let value = folder.map_or(Value::Null, |f| Value::String(f.display().to_string()));
        self.set_setting(BACKUP_FOLDER_SETTING, &value)
    }

    /// The backup folder, which must be set and in `roots`.
    pub fn checked_backup_folder(&self, roots: &FolderRoots) -> Result<PathBuf> {
        let folder = self.backup_folder()?.ok_or_else(|| {
            ServiceError::Invalid("no backup folder is set (Settings → Library)".into())
        })?;
        roots.check(&folder)?;
        Ok(folder)
    }

    /// Writes a backup into a new dated folder in `folder`, telling
    /// `progress` each step done of all, then with `keep`, deletes the
    /// oldest backups there beyond that many.
    pub fn back_up_into(
        &self,
        folder: &Path,
        keep: Option<u32>,
        progress: &mut dyn FnMut(usize, usize),
    ) -> Result<MadeBackup> {
        let path = dated_backup(folder, Local::now());
        self.export_library_with(&path, progress)?;
        let removed = match keep {
            Some(keep) => prune_backups(folder, &path, keep)?,
            None => Vec::new(),
        };
        Ok(MadeBackup { path, removed })
    }

    /// Writes a backup into `dest`, which must not exist or be empty.
    pub fn export_library(&self, dest: &Path) -> Result<()> {
        self.export_library_with(dest, &mut |_, _| {})
    }

    /// Writes a backup into `dest`, which must not exist or be empty,
    /// telling `progress` each step done of all.
    pub fn export_library_with(
        &self,
        dest: &Path,
        progress: &mut dyn FnMut(usize, usize),
    ) -> Result<()> {
        let io = |e| ServiceError::Io(dest.display().to_string(), e);
        if dest.exists() && std::fs::read_dir(dest).map_err(io)?.next().is_some() {
            return Err(ServiceError::Invalid("backup folder must be empty".into()));
        }
        std::fs::create_dir_all(dest).map_err(io)?;
        progress(0, STEPS);
        let db = dest.join(DATABASE_FILE);
        self.conn()
            .execute("VACUUM INTO ?1", [db.display().to_string()])?;
        progress(1, STEPS);
        for (i, sub) in ["originals", "plugins"].into_iter().enumerate() {
            copy_tree(&self.root().join(sub), &dest.join(sub)).map_err(io)?;
            progress(2 + i, STEPS);
        }
        // Originals left in watched folders go in too, so the backup is
        // whole (restored, they are library copies).
        self.back_up_left_originals(dest)?;
        progress(4, STEPS);
        copy_tree(&self.charts_folder()?, &dest.join("charts")).map_err(io)?;
        progress(STEPS, STEPS);
        Ok(())
    }

    /// The library's own backup options.
    pub fn backup_options(&self) -> Result<BackupOptions> {
        Ok(self
            .setting(OPTIONS_SETTING)?
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default())
    }

    /// Saves the backup options, once they make sense.
    pub fn set_backup_options(&self, options: &BackupOptions) -> Result<()> {
        options.check()?;
        let value = serde_json::to_value(options)
            .map_err(|e| ServiceError::Invalid(format!("backup options: {e}")))?;
        self.set_setting(OPTIONS_SETTING, &value)
    }

    /// Records how a backup into the backup folder went.
    pub fn record_backup(&self, made: std::result::Result<&MadeBackup, &str>) -> Result<()> {
        let last = LastBackup {
            at: Local::now().to_rfc3339(),
            path: made.ok().map(|m| m.path.display().to_string()),
            error: made.err().map(str::to_string),
            removed: made.map_or(0, |m| m.removed.len() as u32),
        };
        let value = serde_json::to_value(last)
            .map_err(|e| ServiceError::Invalid(format!("last backup: {e}")))?;
        self.set_setting(LAST_SETTING, &value)
    }

    /// The backup options and how backups have gone, with what `config`
    /// fixes.
    pub fn backup_status(&self, config: &BackupConfig) -> Result<BackupStatus> {
        let options = self.backup_options()?;
        let effective = config.apply(options.clone());
        let schedule = effective.cron()?;
        let next = schedule
            .as_ref()
            .and_then(|c| c.next_after(Local::now()))
            .map(|t| t.to_rfc3339());
        let problem = match self.backup_folder()? {
            Some(folder) => config.roots.check(&folder).err().map(|e| {
                format!("Every backup will fail: {e}. Choose a backup folder inside them.")
            }),
            None if effective.on_close || schedule.is_some() => Some(
                "No backup folder is set, so scheduled and on-close backups fail. Choose one."
                    .into(),
            ),
            None => None,
        };
        Ok(BackupStatus {
            options,
            fixed_schedule: config.schedule.as_ref().map(ToString::to_string),
            fixed_on_close: config.on_close,
            fixed_keep: config.keep,
            next,
            last: self
                .setting(LAST_SETTING)?
                .and_then(|v| serde_json::from_value(v).ok()),
            problem,
        })
    }
}

/// Restores a backup folder into `root`, replacing what is there. The
/// library at `root` must be closed.
pub fn restore_library(backup: &Path, root: &Path) -> Result<()> {
    let io = |e| ServiceError::Io(root.display().to_string(), e);
    if !backup.join(DATABASE_FILE).is_file() {
        return Err(ServiceError::Invalid(
            "not a Harrier backup: no database".into(),
        ));
    }
    std::fs::create_dir_all(root).map_err(io)?;
    for name in database_files() {
        let f = root.join(name);
        if f.exists() {
            std::fs::remove_file(&f).map_err(io)?;
        }
    }
    std::fs::copy(backup.join(DATABASE_FILE), root.join(DATABASE_FILE)).map_err(io)?;
    harrier_store::open(&root.join(DATABASE_FILE))?
        .execute("DELETE FROM setting WHERE key = ?1", [FOLDER_SETTING])?;
    for sub in LIBRARY_FOLDERS {
        copy_tree(&backup.join(sub), &root.join(sub)).map_err(io)?;
    }
    Ok(())
}

/// Deletes the library at `root`, its database and everything Harrier keeps
/// beside it, so the next open starts an empty library. Other files in the
/// folder and a scripts folder kept elsewhere stay. The library must be
/// closed, or the app restart straight after.
pub fn reset_library(root: &Path) -> Result<()> {
    for name in library_entries() {
        let path = root.join(name);
        let gone = if path.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
        match gone {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(ServiceError::Io(path.display().to_string(), e));
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DuplicatePolicy;
    use chrono::TimeZone;

    #[test]
    fn backup_and_restore() {
        harrier_fixtures::require!("activities");
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(&dir.path().join("lib")).unwrap();
        let ride = harrier_fixtures::path("activities/20240920-091232-activity_17083981009.fit");
        lib.import_file(&ride, DuplicatePolicy::Ask);
        lib.set_charts_folder(Some(&dir.path().join("my-charts")))
            .unwrap();
        lib.create_chart_script("GCT").unwrap();
        let backup = dir.path().join("backup");
        lib.export_library(&backup).unwrap();
        assert!(
            lib.export_library(&backup).is_err(),
            "refuses a non-empty folder"
        );
        drop(lib);

        let restored = dir.path().join("restored");
        restore_library(&backup, &restored).unwrap();
        let lib2 = Library::open(&restored).unwrap();
        assert_eq!(lib2.list_activities(&Default::default()).unwrap().len(), 1);
        assert!(restored.join("originals").exists());
        assert!(restored.join("charts/gct.js").is_file());
        assert_eq!(
            lib2.charts_folder().unwrap(),
            restored.join("charts"),
            "uses the restored scripts, not the old folder"
        );
    }

    #[test]
    fn backups_go_into_dated_folders_in_the_backup_folder() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(&dir.path().join("lib")).unwrap();
        let anywhere = FolderRoots::anywhere();
        assert!(
            lib.checked_backup_folder(&anywhere).is_err(),
            "needs a backup folder"
        );

        let folder = dir.path().join("backups");
        lib.set_backup_folder(Some(&folder), &anywhere).unwrap();
        assert_eq!(lib.checked_backup_folder(&anywhere).unwrap(), folder);
        let mut steps = Vec::new();
        let first = lib
            .back_up_into(&folder, None, &mut |d, t| steps.push((d, t)))
            .unwrap()
            .path;
        assert_eq!(steps.first(), Some(&(0, STEPS)));
        assert_eq!(steps.last(), Some(&(STEPS, STEPS)));
        let second = lib.back_up_into(&folder, None, &mut |_, _| {}).unwrap();
        assert!(second.removed.is_empty(), "all kept");
        let second = second.path;
        assert_ne!(first, second, "one folder per backup");
        for backup in [&first, &second] {
            assert_eq!(backup.parent(), Some(folder.as_path()));
            assert!(backup.join(DATABASE_FILE).is_file());
        }

        lib.set_backup_folder(None, &anywhere).unwrap();
        assert_eq!(lib.backup_folder().unwrap(), None);
    }

    #[test]
    fn the_backup_folder_stays_in_the_allowed_folders() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(&dir.path().join("lib")).unwrap();
        let allowed = dir.path().join("allowed");
        let roots = FolderRoots::within(std::slice::from_ref(&allowed)).unwrap();

        let outside = dir.path().join("outside");
        assert!(lib.set_backup_folder(Some(&outside), &roots).is_err());
        assert_eq!(lib.backup_folder().unwrap(), None, "not set");

        lib.set_backup_folder(Some(&allowed.join("harrier")), &roots)
            .unwrap();
        assert!(lib.checked_backup_folder(&roots).is_ok());

        // Set before the folders were limited, or by the app on this
        // computer: backing up checks again.
        lib.set_backup_folder(Some(&outside), &FolderRoots::anywhere())
            .unwrap();
        assert!(lib.checked_backup_folder(&roots).is_err());
    }

    #[test]
    fn options_are_checked_and_the_host_can_fix_them() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(&dir.path().join("lib")).unwrap();
        assert_eq!(lib.backup_options().unwrap(), BackupOptions::default());
        let bad = BackupOptions {
            schedule: Some("every day".into()),
            ..Default::default()
        };
        assert!(lib.set_backup_options(&bad).is_err());
        let none_kept = BackupOptions {
            keep: Some(0),
            ..Default::default()
        };
        assert!(lib.set_backup_options(&none_kept).is_err());

        let daily = BackupOptions {
            on_close: true,
            schedule: Some("0 3 * * *".into()),
            keep: Some(7),
        };
        lib.set_backup_options(&daily).unwrap();
        let status = lib.backup_status(&BackupConfig::default()).unwrap();
        assert_eq!(status.options, daily);
        assert!(status.next.is_some());
        assert_eq!(status.last, None);

        let fixed = BackupConfig {
            schedule: Some("@weekly".parse().unwrap()),
            on_close: Some(false),
            keep: Some(3),
            ..Default::default()
        };
        let applied = fixed.apply(daily.clone());
        assert_eq!(applied.schedule.as_deref(), Some("@weekly"));
        assert!(!applied.on_close);
        assert_eq!(applied.keep, Some(3));
        let status = lib.backup_status(&fixed).unwrap();
        assert_eq!(status.options, daily, "the library's own stay");
        assert_eq!(status.fixed_schedule.as_deref(), Some("@weekly"));
        assert_eq!(status.fixed_on_close, Some(false));
        assert_eq!(status.fixed_keep, Some(3));

        let keep_all = BackupConfig {
            keep: Some(0),
            ..Default::default()
        };
        assert_eq!(keep_all.apply(daily).keep, None, "0 keeps them all");
    }

    #[test]
    fn only_the_most_recent_backups_harrier_made_are_kept() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(&dir.path().join("lib")).unwrap();
        let folder = dir.path().join("backups");
        let made = |name: &str| {
            std::fs::create_dir_all(folder.join(name)).unwrap();
            std::fs::write(folder.join(name).join(DATABASE_FILE), "").unwrap();
        };
        // Older backups, out of order, one a second count.
        made("harrier-backup-2026-01-02-030000");
        made("harrier-backup-2025-12-31-030000");
        made("harrier-backup-2026-01-02-030000-2");
        made("harrier-backup-2026-01-02-030000-10");
        // Not Harrier's backups: kept whatever their age.
        made("my-backup-2020-01-01-000000");
        made("harrier-backup-notes");
        std::fs::create_dir_all(folder.join("harrier-backup-2020-01-01-000000")).unwrap();
        std::fs::write(folder.join("harrier-backup-2020-01-01-000001"), "a file").unwrap();

        let backup = lib.back_up_into(&folder, Some(3), &mut |_, _| {}).unwrap();
        let names = |paths: &[PathBuf]| -> Vec<String> {
            let mut names: Vec<String> = paths
                .iter()
                .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        };
        assert_eq!(
            names(&backup.removed),
            [
                "harrier-backup-2025-12-31-030000",
                "harrier-backup-2026-01-02-030000",
            ],
            "the oldest, -10 after -2"
        );
        let mut left: Vec<PathBuf> = std::fs::read_dir(&folder)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        left.sort();
        let left = names(&left);
        let new = backup
            .path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        for kept in [
            "harrier-backup-2026-01-02-030000-2",
            "harrier-backup-2026-01-02-030000-10",
            new.as_str(),
            "my-backup-2020-01-01-000000",
            "harrier-backup-notes",
            "harrier-backup-2020-01-01-000000",
            "harrier-backup-2020-01-01-000001",
        ] {
            assert!(left.iter().any(|n| n == kept), "{kept} kept");
        }
        assert_eq!(left.len(), 7);

        let only = lib.back_up_into(&folder, Some(1), &mut |_, _| {}).unwrap();
        assert_eq!(only.removed.len(), 3, "keeping one keeps the new one");
        assert!(only.path.join(DATABASE_FILE).is_file());
    }

    #[test]
    fn backup_folder_names_order_by_time_then_count() {
        assert_eq!(
            backup_order("harrier-backup-2026-01-02-030000"),
            Some(("2026-01-02-030000".into(), 1))
        );
        assert_eq!(
            backup_order("harrier-backup-2026-01-02-030000-10"),
            Some(("2026-01-02-030000".into(), 10))
        );
        for other in [
            "harrier-backup-notes",
            "harrier-backup-2026-13-02-030000",
            "harrier-backup-2026-01-02-030000-1",
            "harrier-backup-2026-01-02-030000x",
            "backup-2026-01-02-030000",
        ] {
            assert_eq!(backup_order(other), None, "{other}");
        }
    }

    #[test]
    fn the_status_says_why_backups_would_not_run() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(&dir.path().join("lib")).unwrap();
        let anywhere = BackupConfig::default();
        assert_eq!(
            lib.backup_status(&anywhere).unwrap().problem,
            None,
            "nothing to run"
        );

        let on_close = BackupOptions {
            on_close: true,
            ..Default::default()
        };
        lib.set_backup_options(&on_close).unwrap();
        let problem = lib.backup_status(&anywhere).unwrap().problem.unwrap();
        assert!(problem.starts_with("No backup folder is set"), "{problem}");

        let outside = dir.path().join("outside");
        lib.set_backup_folder(Some(&outside), &FolderRoots::anywhere())
            .unwrap();
        assert_eq!(lib.backup_status(&anywhere).unwrap().problem, None);
        let limited = BackupConfig {
            roots: FolderRoots::within(&[dir.path().join("allowed")]).unwrap(),
            ..Default::default()
        };
        let problem = lib.backup_status(&limited).unwrap().problem.unwrap();
        assert!(problem.starts_with("Every backup will fail"), "{problem}");
        assert!(
            problem.contains("not in a folder this server allows"),
            "{problem}"
        );
    }

    #[test]
    fn the_last_backup_is_recorded() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(&dir.path().join("lib")).unwrap();
        lib.record_backup(Err("no backup folder is set")).unwrap();
        let last = lib.backup_status(&BackupConfig::default()).unwrap().last;
        let last = last.unwrap();
        assert_eq!(last.error.as_deref(), Some("no backup folder is set"));
        assert_eq!(last.path, None);
        let made = MadeBackup {
            path: PathBuf::from("/b/harrier-backup-1"),
            removed: vec![PathBuf::from("/b/harrier-backup-0")],
        };
        lib.record_backup(Ok(&made)).unwrap();
        let last = lib.backup_status(&BackupConfig::default()).unwrap().last;
        let last = last.unwrap();
        assert_eq!(last.path.as_deref(), Some("/b/harrier-backup-1"));
        assert_eq!(last.removed, 1);
    }

    #[test]
    fn dated_backups_are_named_by_time_and_kept_apart() {
        let dir = tempfile::tempdir().unwrap();
        let at = Local.with_ymd_and_hms(2026, 3, 4, 5, 6, 7).unwrap();
        let first = dated_backup(dir.path(), at);
        assert_eq!(first, dir.path().join("harrier-backup-2026-03-04-050607"));
        std::fs::create_dir(&first).unwrap();
        assert_eq!(
            dated_backup(dir.path(), at),
            dir.path().join("harrier-backup-2026-03-04-050607-2")
        );
    }

    #[test]
    fn reset_leaves_an_empty_library_and_other_files() {
        harrier_fixtures::require!("activities");
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("lib");
        let lib = Library::open(&root).unwrap();
        let ride = harrier_fixtures::path("activities/20240920-091232-activity_17083981009.fit");
        lib.import_file(&ride, DuplicatePolicy::Ask);
        lib.create_chart_script("GCT").unwrap();
        let elsewhere = dir.path().join("my-charts");
        lib.set_charts_folder(Some(&elsewhere)).unwrap();
        lib.create_chart_script("Mine").unwrap();
        std::fs::write(root.join("notes.txt"), "mine").unwrap();

        reset_library(&root).unwrap();
        drop(lib);

        assert!(root.join("notes.txt").is_file(), "other files stay");
        assert!(
            elsewhere.join("mine.js").is_file(),
            "scripts kept elsewhere stay"
        );
        assert!(!root.join("originals").exists());
        let fresh = Library::open(&root).unwrap();
        assert!(
            fresh
                .list_activities(&Default::default())
                .unwrap()
                .is_empty()
        );
        assert_eq!(fresh.charts_folder().unwrap(), root.join("charts"));
        assert!(!root.join("charts/gct.js").exists());
    }
}
