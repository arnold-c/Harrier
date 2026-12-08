//! Watching the scripts folder: charts, the modules they import and
//! `imports.json`, in subfolders too.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;

use notify::{RecursiveMode, Watcher};

use super::{ChartScriptChange, script_name, watched_path};
use crate::{Result, ServiceError};

/// Quiet time before a change is reported: long enough for editors that
/// save by writing a new file and renaming it, short enough to feel live.
pub const SETTLE: Duration = Duration::from_millis(80);

/// Watches a scripts folder until dropped, reporting each chart, module or
/// import map whose contents changed or that was deleted.
pub struct ScriptWatcher {
    _watcher: notify::RecommendedWatcher,
}

impl ScriptWatcher {
    pub fn start(
        folder: &Path,
        on_change: impl Fn(ChartScriptChange) + Send + 'static,
    ) -> Result<Self> {
        let (tx, rx) = channel::<PathBuf>();
        let mut watcher =
            notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
                if let Ok(e) = event {
                    for p in e.paths {
                        let _ = tx.send(p);
                    }
                }
            })
            .map_err(|e| ServiceError::Invalid(format!("watcher: {e}")))?;
        watcher
            .watch(folder, RecursiveMode::Recursive)
            .map_err(|e| ServiceError::Invalid(format!("watching {}: {e}", folder.display())))?;

        // Event paths may be canonical (macOS reports /private/var for
        // /var), so match against both spellings of the folder.
        let folders = [
            folder.to_path_buf(),
            folder
                .canonicalize()
                .unwrap_or_else(|_| folder.to_path_buf()),
        ];
        std::thread::Builder::new()
            .name("harrier-scripts".into())
            .spawn(move || {
                // Editors fire several events per save; report contents once.
                let mut last: HashMap<String, Option<String>> = HashMap::new();
                let mut pending: Vec<PathBuf> = Vec::new();
                loop {
                    match rx.recv_timeout(SETTLE) {
                        Ok(p) => pending.push(p),
                        Err(RecvTimeoutError::Timeout) => {
                            pending.sort();
                            pending.dedup();
                            for p in pending.drain(..) {
                                let Some(path) = folders.iter().find_map(|f| watched_path(f, &p))
                                else {
                                    continue;
                                };
                                let source = std::fs::read_to_string(&p).ok();
                                if last.get(&path) == Some(&source) {
                                    continue;
                                }
                                last.insert(path.clone(), source.clone());
                                let name = (!path.contains('/')).then(|| script_name(&p)).flatten();
                                on_change(ChartScriptChange { path, name, source });
                            }
                        }
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
            })
            .map_err(|e| ServiceError::Io("script watch thread".into(), e))?;
        Ok(Self { _watcher: watcher })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::Receiver;

    fn next(rx: &Receiver<ChartScriptChange>) -> ChartScriptChange {
        rx.recv_timeout(Duration::from_secs(10)).expect("a change")
    }

    #[test]
    fn reports_charts_modules_and_deletes_once() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("lib")).unwrap();
        let (tx, rx) = channel();
        let _w = ScriptWatcher::start(dir.path(), move |c| {
            let _ = tx.send(c);
        })
        .unwrap();
        let file = dir.path().join("gct.js");
        std::fs::write(&file, "export default 1").unwrap();
        std::fs::write(dir.path().join("notes.txt"), "not a script").unwrap();
        assert_eq!(
            next(&rx),
            ChartScriptChange {
                path: "gct.js".into(),
                name: Some("gct".into()),
                source: Some("export default 1".into())
            }
        );
        // Saved the way many editors do: a new file renamed over the old.
        let tmp = dir.path().join(".gct.js.swp");
        std::fs::write(&tmp, "export default 2").unwrap();
        std::fs::rename(&tmp, &file).unwrap();
        assert_eq!(next(&rx).source.as_deref(), Some("export default 2"));
        std::fs::remove_file(&file).unwrap();
        assert_eq!(next(&rx).source, None);

        // A module in a subfolder is reported by path, without a chart name.
        std::fs::write(dir.path().join("lib/pace.js"), "export const k = 1").unwrap();
        let module = next(&rx);
        assert_eq!((module.path.as_str(), module.name), ("lib/pace.js", None));
        assert!(rx.recv_timeout(Duration::from_millis(400)).is_err());
    }
}
