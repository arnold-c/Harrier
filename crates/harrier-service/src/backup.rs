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

use std::path::{Path, PathBuf};

use chrono::{DateTime, Local};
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
}

impl BackupOptions {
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
        }
    }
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
    /// When the next scheduled backup is, as an RFC 3339 local time.
    pub next: Option<String>,
    pub last: Option<LastBackup>,
}

/// A folder in `folder` not yet there for a backup made `at`.
fn dated_backup(folder: &Path, at: DateTime<Local>) -> PathBuf {
    let base = format!("harrier-backup-{}", at.format("%Y-%m-%d-%H%M%S"));
    (1..)
        .map(|i| match i {
            1 => folder.join(&base),
            _ => folder.join(format!("{base}-{i}")),
        })
        .find(|p| !p.exists())
        .expect("some name is free")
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
    /// `progress` each step done of all. Returns where it went.
    pub fn back_up_into(
        &self,
        folder: &Path,
        progress: &mut dyn FnMut(usize, usize),
    ) -> Result<PathBuf> {
        let dest = dated_backup(folder, Local::now());
        self.export_library_with(&dest, progress)?;
        Ok(dest)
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

    /// Saves the backup options, once their schedule reads.
    pub fn set_backup_options(&self, options: &BackupOptions) -> Result<()> {
        options.cron()?;
        let value = serde_json::to_value(options)
            .map_err(|e| ServiceError::Invalid(format!("backup options: {e}")))?;
        self.set_setting(OPTIONS_SETTING, &value)
    }

    /// Records how a backup into the backup folder went.
    pub fn record_backup(&self, made: std::result::Result<&Path, &str>) -> Result<()> {
        let last = LastBackup {
            at: Local::now().to_rfc3339(),
            path: made.ok().map(|p| p.display().to_string()),
            error: made.err().map(str::to_string),
        };
        let value = serde_json::to_value(last)
            .map_err(|e| ServiceError::Invalid(format!("last backup: {e}")))?;
        self.set_setting(LAST_SETTING, &value)
    }

    /// The backup options and how backups have gone, with what `config`
    /// fixes.
    pub fn backup_status(&self, config: &BackupConfig) -> Result<BackupStatus> {
        let options = self.backup_options()?;
        let next = config
            .apply(options.clone())
            .cron()?
            .and_then(|c| c.next_after(Local::now()))
            .map(|t| t.to_rfc3339());
        Ok(BackupStatus {
            options,
            fixed_schedule: config.schedule.as_ref().map(ToString::to_string),
            fixed_on_close: config.on_close,
            next,
            last: self
                .setting(LAST_SETTING)?
                .and_then(|v| serde_json::from_value(v).ok()),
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
            .back_up_into(&folder, &mut |d, t| steps.push((d, t)))
            .unwrap();
        assert_eq!(steps.first(), Some(&(0, STEPS)));
        assert_eq!(steps.last(), Some(&(STEPS, STEPS)));
        let second = lib.back_up_into(&folder, &mut |_, _| {}).unwrap();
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
            on_close: false,
            schedule: Some("every day".into()),
        };
        assert!(lib.set_backup_options(&bad).is_err());

        let daily = BackupOptions {
            on_close: true,
            schedule: Some("0 3 * * *".into()),
        };
        lib.set_backup_options(&daily).unwrap();
        let status = lib.backup_status(&BackupConfig::default()).unwrap();
        assert_eq!(status.options, daily);
        assert!(status.next.is_some());
        assert_eq!(status.last, None);

        let fixed = BackupConfig {
            schedule: Some("@weekly".parse().unwrap()),
            on_close: Some(false),
            ..Default::default()
        };
        let applied = fixed.apply(daily.clone());
        assert_eq!(applied.schedule.as_deref(), Some("@weekly"));
        assert!(!applied.on_close);
        let status = lib.backup_status(&fixed).unwrap();
        assert_eq!(status.options, daily, "the library's own stay");
        assert_eq!(status.fixed_schedule.as_deref(), Some("@weekly"));
        assert_eq!(status.fixed_on_close, Some(false));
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
        lib.record_backup(Ok(Path::new("/b/harrier-backup-1")))
            .unwrap();
        let last = lib.backup_status(&BackupConfig::default()).unwrap().last;
        assert_eq!(last.unwrap().path.as_deref(), Some("/b/harrier-backup-1"));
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
