//! Files that move with requests. A page served by the server picks files
//! on its own computer: they are uploaded into the library's `uploads/`
//! folder and the commands read them there. Files commands write (FIT
//! workouts, page bundles) go into a fresh folder under `downloads/`,
//! which the page then downloads, a folder as a zip. Backups never do:
//! they stay in the backup folder on the server. Both are emptied of
//! batches older than a day when the server starts.

use std::fs::File;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use zip::write::SimpleFileOptions;

pub const UPLOADS: &str = "uploads";
pub const DOWNLOADS: &str = "downloads";

/// How long uploads and downloads are kept.
const KEEP: Duration = Duration::from_secs(24 * 60 * 60);

/// A batch id a page may choose: letters, digits and dashes.
pub fn valid_batch(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// A path relative to a batch folder from `/`-separated, percent-encoded
/// URL segments. `None` for anything that would leave the folder.
pub fn relative_path(encoded: &str) -> Option<PathBuf> {
    let mut path = PathBuf::new();
    for segment in encoded.split('/') {
        let segment = percent_decode(segment)?;
        let safe = !segment.is_empty()
            && segment != "."
            && segment != ".."
            && !segment.contains(['/', '\\', '\0'])
            && matches!(
                Path::new(&segment).components().next(),
                Some(Component::Normal(_))
            );
        if !safe {
            return None;
        }
        path.push(segment);
    }
    (!path.as_os_str().is_empty()).then_some(path)
}

fn percent_decode(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Saves an upload of at most `limit` bytes as `rel` in batch `batch`.
/// Returns its path and the batch's folder.
pub fn save_upload(
    root: &Path,
    batch: &str,
    rel: &Path,
    body: &mut dyn Read,
    limit: u64,
) -> io::Result<(PathBuf, PathBuf)> {
    let folder = root.join(UPLOADS).join(batch);
    let path = folder.join(rel);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = File::create(&path)?;
    let written = io::copy(&mut body.take(limit + 1), &mut file)?;
    if written > limit {
        drop(file);
        let _ = std::fs::remove_file(&path);
        return Err(io::Error::other(format!(
            "files of more than {} MB cannot be uploaded",
            limit / 1_000_000
        )));
    }
    Ok((path, folder))
}

/// A new empty folder for a command to write into, and its batch id.
pub fn new_download(root: &Path) -> io::Result<(String, PathBuf)> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let batch = format!(
        "{nanos:x}-{:x}-{:x}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    let folder = root.join(DOWNLOADS).join(&batch);
    std::fs::create_dir_all(&folder)?;
    Ok((batch, folder))
}

/// The file to send for a download: `rel` in batch `batch`, or with no
/// `rel`, the whole batch as a zip. `None` when there is no such file.
pub fn download(root: &Path, batch: &str, rel: Option<&Path>) -> io::Result<Option<PathBuf>> {
    let folder = root.join(DOWNLOADS).join(batch);
    match rel {
        Some(rel) => {
            let path = folder.join(rel);
            Ok(path.is_file().then_some(path))
        }
        None if folder.is_dir() => {
            let zip = root.join(DOWNLOADS).join(format!("{batch}.zip"));
            write_zip(&folder, &zip)?;
            Ok(Some(zip))
        }
        None => Ok(None),
    }
}

/// Zips `folder`'s contents into `zip`.
fn write_zip(folder: &Path, zip: &Path) -> io::Result<()> {
    let mut writer = zip::ZipWriter::new(File::create(zip)?);
    let mut pending = vec![folder.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let mut entries: Vec<_> = std::fs::read_dir(&dir)?.collect::<io::Result<_>>()?;
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let path = entry.path();
            let name = path
                .strip_prefix(folder)
                .map_err(io::Error::other)?
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            if entry.file_type()?.is_dir() {
                writer.add_directory(name, SimpleFileOptions::default())?;
                pending.push(path);
            } else {
                let size = entry.metadata()?.len();
                let options = SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Deflated)
                    .large_file(size >= u32::MAX as u64);
                writer.start_file(name, options)?;
                io::copy(&mut File::open(&path)?, &mut writer)?;
            }
        }
    }
    writer.finish()?;
    Ok(())
}

/// Removes uploads and downloads older than a day.
pub fn prune(root: &Path) {
    for kind in [UPLOADS, DOWNLOADS] {
        let Ok(entries) = std::fs::read_dir(root.join(kind)) else {
            continue;
        };
        for entry in entries.flatten() {
            let old = entry
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|t| t.elapsed().is_ok_and(|age| age > KEEP));
            if old {
                let path = entry.path();
                let _ = if path.is_dir() {
                    std::fs::remove_dir_all(path)
                } else {
                    std::fs::remove_file(path)
                };
            }
        }
    }
}

/// A file name safe inside a quoted `Content-Disposition` header.
pub fn header_file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy())
        .unwrap_or_default()
        .chars()
        .map(|c| {
            if (c.is_ascii_graphic() && c != '"' && c != '\\') || c == ' ' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn batches_are_plain() {
        assert!(valid_batch("3f2a-01"));
        assert!(!valid_batch(""));
        assert!(!valid_batch("../x"));
        assert!(!valid_batch(&"a".repeat(65)));
    }

    #[test]
    fn relative_paths_stay_in_the_folder() {
        assert_eq!(
            relative_path("Athlete/activities/a%20ride.fit"),
            Some(PathBuf::from("Athlete/activities/a ride.fit"))
        );
        assert_eq!(
            relative_path("caf%C3%A9.csv"),
            Some(PathBuf::from("café.csv"))
        );
        for bad in [
            "", "..", "a/../b", "a//b", "%2e%2e", "a%2Fb", "/etc", "%ZZ", "a\\b",
        ] {
            assert_eq!(relative_path(bad), None, "{bad}");
        }
    }

    #[test]
    fn uploads_are_saved_and_limited() {
        let root = tempfile::tempdir().unwrap();
        let (path, folder) = save_upload(
            root.path(),
            "b1",
            Path::new("x/a.fit"),
            &mut &b"ride"[..],
            10,
        )
        .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"ride");
        assert_eq!(folder, root.path().join("uploads/b1"));
        let err = save_upload(root.path(), "b1", Path::new("big"), &mut &[0u8; 11][..], 10);
        assert!(err.is_err());
        assert!(!root.path().join("uploads/b1/big").exists());
    }

    #[test]
    fn a_download_folder_comes_as_a_zip() {
        let root = tempfile::tempdir().unwrap();
        let (batch, folder) = new_download(root.path()).unwrap();
        std::fs::create_dir(folder.join("originals")).unwrap();
        std::fs::write(folder.join("originals/a.fit"), "ride").unwrap();
        std::fs::write(folder.join("harrier.db"), "db").unwrap();

        let file = download(root.path(), &batch, Some(Path::new("harrier.db")))
            .unwrap()
            .unwrap();
        assert_eq!(std::fs::read(file).unwrap(), b"db");

        let zip = download(root.path(), &batch, None).unwrap().unwrap();
        let mut archive = zip::ZipArchive::new(File::open(zip).unwrap()).unwrap();
        let mut names: Vec<String> = archive.file_names().map(str::to_string).collect();
        names.sort();
        assert_eq!(names, ["harrier.db", "originals/", "originals/a.fit"]);
        let mut ride = String::new();
        archive
            .by_name("originals/a.fit")
            .unwrap()
            .read_to_string(&mut ride)
            .unwrap();
        assert_eq!(ride, "ride");

        assert!(download(root.path(), "nothing", None).unwrap().is_none());
    }

    #[test]
    fn new_downloads_are_fresh_folders() {
        let root = tempfile::tempdir().unwrap();
        let (a, _) = new_download(root.path()).unwrap();
        let (b, folder) = new_download(root.path()).unwrap();
        assert_ne!(a, b);
        assert!(valid_batch(&a));
        assert_eq!(std::fs::read_dir(folder).unwrap().count(), 0);
    }

    #[test]
    fn header_names_are_quoted_safely() {
        assert_eq!(
            header_file_name(Path::new("/x/my \"plan\".json")),
            "my _plan_.json"
        );
        assert_eq!(header_file_name(Path::new("café.fit")), "caf_.fit");
    }
}
