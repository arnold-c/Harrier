//! Chart scripts: plain JavaScript files in a folder of the user's choosing
//! (`charts/` in the library by default), each one a chart type
//! `script:<name>`. The folder is watched, so a script saved in any editor
//! redraws its charts at once. What a script exports is described in
//! `chart_scripts/harrier.d.ts`, which is written into the folder with the
//! data types and a catalog of the library's streams
//! (`harrier-streams.d.ts`), so editors' JavaScript language servers can
//! check scripts and complete stream names.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;

use notify::{RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;

use harrier_core::StreamKey;
use harrier_store::streams::StreamUse;

use crate::{Library, Result, ServiceError};

/// Setting: the scripts folder; unset means `charts/` in the library.
pub const FOLDER_SETTING: &str = "charts_folder";
/// Setting: the command that opens a script; empty means `$VISUAL` or
/// `$EDITOR` in a Terminal window.
pub const EDITOR_SETTING: &str = "chart_editor_command";
/// Setting: whether a new script opens in the editor (else the UI says
/// where it is); on unless set to false.
pub const OPEN_ON_CREATE_SETTING: &str = "chart_open_on_create";

/// Quiet time before a change is reported: long enough for editors that
/// save by writing a new file and renaming it, short enough to feel live.
pub const SETTLE: Duration = Duration::from_millis(80);

/// Errors in `file:line:column: message` form, for an editor's quickfix
/// list (`:cfile` in Vim).
pub const ERRORS_FILE: &str = ".harrier-errors";

const TEMPLATE: &str = include_str!("chart_scripts/template.js");
const TYPES: &str = include_str!("chart_scripts/harrier.d.ts");
const DATA_TYPES: &str = include_str!("chart_scripts/harrier-data.d.ts");
const JSCONFIG: &str = r#"{
  "compilerOptions": {
    "checkJs": true,
    "module": "esnext",
    "moduleResolution": "bundler",
    "target": "es2022",
    "lib": ["es2022", "dom"]
  },
  "include": ["*.js", "*.d.ts"]
}
"#;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ChartScript {
    /// The file name without `.js`; the chart type is `script:<name>`.
    pub name: String,
    pub path: String,
}

/// A script changed on disk: its new source, or none once deleted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ChartScriptChange {
    pub name: String,
    pub source: Option<String>,
}

/// Where a script failed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ChartScriptError {
    pub line: u32,
    pub column: u32,
    pub message: String,
}

/// The chart script `name` for a path, if it is one: a `.js` file whose
/// name does not start with a dot.
pub fn script_name(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    let stem = name.strip_suffix(".js")?;
    valid_name(stem).then(|| stem.to_string())
}

/// Script names are file names without folders, dots in front or odd
/// characters, so a name can never reach outside the folder.
fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// A file name for a title: "Power vs GCT" → "power-vs-gct".
pub fn slug(title: &str) -> String {
    let words: Vec<String> = title
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect();
    if words.is_empty() {
        "chart".into()
    } else {
        words.join("-")
    }
}

/// A new script's source.
pub fn template(title: &str) -> String {
    let one_line = title.replace(['\n', '\r'], " ");
    let literal = serde_json::to_string(&one_line).expect("strings serialise");
    TEMPLATE
        .replace("{{title}}", &one_line)
        .replace("{{name}}", &literal)
}

/// `existing` quickfix lines with `file`'s replaced by `error`.
pub fn quickfix(existing: &str, file: &str, error: Option<&ChartScriptError>) -> String {
    let prefix = format!("{file}:");
    let mut lines: Vec<String> = existing
        .lines()
        .filter(|l| !l.starts_with(&prefix))
        .map(str::to_string)
        .collect();
    if let Some(e) = error {
        let message = e.message.lines().next().unwrap_or_default();
        lines.push(format!("{file}:{}:{}: {message}", e.line, e.column));
    }
    lines.iter().map(|l| format!("{l}\n")).collect()
}

/// Quotes a word for a POSIX shell.
fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// Quotes text for AppleScript.
fn applescript_string(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', r"\\").replace('"', "\\\""))
}

/// The command that opens `file`. A `template` (the editor setting) runs
/// in the user's login shell, so it finds what their terminal finds, with
/// `{file}` and `{line}` filled in. An empty one opens `$VISUAL` or
/// `$EDITOR` in a new Terminal window on macOS, and the file's default app
/// elsewhere.
pub fn editor_command(template: &str, file: &Path, line: Option<u32>, shell: &str) -> Vec<String> {
    let quoted = shell_quote(&file.display().to_string());
    if template.trim().is_empty() {
        if cfg!(target_os = "macos") {
            let run = format!("exec ${{VISUAL:-${{EDITOR:-vi}}}} {quoted}");
            return vec![
                "osascript".into(),
                "-e".into(),
                format!(
                    "tell application \"Terminal\" to do script {}",
                    applescript_string(&run)
                ),
                "-e".into(),
                "tell application \"Terminal\" to activate".into(),
            ];
        }
        return vec!["xdg-open".into(), file.display().to_string()];
    }
    let run = template
        .replace("{file}", &quoted)
        .replace("{line}", &line.unwrap_or(1).to_string());
    vec![shell.into(), "-lc".into(), run]
}

/// Name of the generated catalog of the library's streams.
pub const STREAMS_FILE: &str = "harrier-streams.d.ts";

/// The catalog of the library's streams as TypeScript: an interface with a
/// property per stream, documented with its unit and how many activities
/// have it, so editors complete stream names and show what they are.
pub fn streams_types(uses: &[StreamUse]) -> String {
    let mut out = String::from(
        "// The streams in your library, for completing stream names in chart\n\
         // scripts. Harrier rewrites this file at start-up and after imports.\n\
         //\n\
         // Channels have fixed units; fields keep the unit their file gave them.\n\
         // Not every activity has every stream: a `stream-info` request lists\n\
         // one activity's, and `h.series` returns undefined for a missing one.\n\
         \n\
         export interface Streams {\n",
    );
    for u in uses {
        let (name, what) = match &u.key {
            StreamKey::Channel(c) => (
                c.as_str().to_string(),
                format!("Channel, in {}", c.unit().as_str().replace('_', " ")),
            ),
            StreamKey::Field(k) => (
                k.clone(),
                match u.unit.as_deref().unwrap_or_default() {
                    "" => "Field from the file, without a unit".to_string(),
                    unit => format!("Field from the file, in {unit}"),
                },
            ),
        };
        let plural = if u.activities == 1 { "y" } else { "ies" };
        let doc = format!("{what}. In {} activit{plural}.", u.activities).replace("*/", "* /");
        let key = serde_json::to_string(&name).expect("strings serialise");
        out.push_str(&format!("  /** {doc} */\n  {key}: true;\n"));
    }
    out.push_str("}\n");
    out
}

/// Writes the type files, and a `jsconfig.json` unless there is one, so
/// language servers check scripts.
pub fn write_types(folder: &Path) -> Result<()> {
    let write = |name: &str, text: &str| {
        let p = folder.join(name);
        std::fs::write(&p, text).map_err(|e| ServiceError::Io(p.display().to_string(), e))
    };
    write("harrier.d.ts", TYPES)?;
    write("harrier-data.d.ts", DATA_TYPES)?;
    if !folder.join("jsconfig.json").exists() {
        write("jsconfig.json", JSCONFIG)?;
    }
    Ok(())
}

fn io(path: &Path) -> impl FnOnce(std::io::Error) -> ServiceError + '_ {
    move |e| ServiceError::Io(path.display().to_string(), e)
}

impl Library {
    /// The scripts folder: the setting, else `charts/` in the library.
    pub fn charts_folder(&self) -> Result<PathBuf> {
        Ok(match self.setting(FOLDER_SETTING)? {
            Some(Value::String(s)) if !s.is_empty() => PathBuf::from(s),
            _ => self.root().join("charts"),
        })
    }

    /// Chooses the scripts folder (`None` for the default) and prepares it.
    /// Scripts in the old folder stay there.
    pub fn set_charts_folder(&self, folder: Option<&Path>) -> Result<PathBuf> {
        let value = folder.map_or(Value::Null, |f| Value::String(f.display().to_string()));
        self.set_setting(FOLDER_SETTING, &value)?;
        self.prepare_charts_folder()
    }

    /// Creates the scripts folder if needed and refreshes its type files.
    pub fn prepare_charts_folder(&self) -> Result<PathBuf> {
        let folder = self.charts_folder()?;
        std::fs::create_dir_all(&folder).map_err(io(&folder))?;
        write_types(&folder)?;
        self.write_stream_catalog()?;
        Ok(folder)
    }

    /// Every channel and field of the library's activities, channels first.
    pub fn stream_catalog(&self) -> Result<Vec<StreamUse>> {
        Ok(harrier_store::streams::catalog(
            &self.conn(),
            self.athlete(),
        )?)
    }

    /// Rewrites the scripts folder's catalog of streams, if the folder
    /// exists and the catalog changed.
    pub fn write_stream_catalog(&self) -> Result<()> {
        let folder = self.charts_folder()?;
        if !folder.is_dir() {
            return Ok(());
        }
        let path = folder.join(STREAMS_FILE);
        let text = streams_types(&self.stream_catalog()?);
        if std::fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
            std::fs::write(&path, text).map_err(io(&path))?;
        }
        Ok(())
    }

    /// The scripts in the folder, by name.
    pub fn chart_scripts(&self) -> Result<Vec<ChartScript>> {
        let folder = self.charts_folder()?;
        if !folder.is_dir() {
            return Ok(vec![]);
        }
        let mut scripts: Vec<ChartScript> = std::fs::read_dir(&folder)
            .map_err(io(&folder))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_file())
            .filter_map(|p| {
                Some(ChartScript {
                    name: script_name(&p)?,
                    path: p.display().to_string(),
                })
            })
            .collect();
        scripts.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(scripts)
    }

    fn chart_script_path(&self, name: &str) -> Result<PathBuf> {
        if !valid_name(name) {
            return Err(ServiceError::Invalid(format!(
                "bad chart script name {name:?}"
            )));
        }
        Ok(self.charts_folder()?.join(format!("{name}.js")))
    }

    pub fn chart_script_source(&self, name: &str) -> Result<String> {
        let path = self.chart_script_path(name)?;
        std::fs::read_to_string(&path).map_err(io(&path))
    }

    /// Writes a new script from the template, named after `title`, with
    /// `-2`, `-3`, ... added if the name is taken.
    pub fn create_chart_script(&self, title: &str) -> Result<ChartScript> {
        let folder = self.prepare_charts_folder()?;
        let base = slug(title);
        let name = (1..)
            .map(|i| {
                if i == 1 {
                    base.clone()
                } else {
                    format!("{base}-{i}")
                }
            })
            .find(|n| !folder.join(format!("{n}.js")).exists())
            .expect("some name is free");
        let path = folder.join(format!("{name}.js"));
        std::fs::write(&path, template(title)).map_err(io(&path))?;
        Ok(ChartScript {
            name,
            path: path.display().to_string(),
        })
    }

    /// Whether new scripts open in the editor.
    pub fn chart_open_on_create(&self) -> Result<bool> {
        Ok(!matches!(
            self.setting(OPEN_ON_CREATE_SETTING)?,
            Some(Value::Bool(false))
        ))
    }

    /// Opens a script in the user's editor (see [`editor_command`]).
    pub fn open_chart_script(&self, name: &str, line: Option<u32>) -> Result<()> {
        let path = self.chart_script_path(name)?;
        let template = match self.setting(EDITOR_SETTING)? {
            Some(Value::String(s)) => s,
            _ => String::new(),
        };
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
        let argv = editor_command(&template, &path, line, &shell);
        let mut child = Command::new(&argv[0])
            .args(&argv[1..])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| ServiceError::Invalid(format!("opening the editor ({}): {e}", argv[0])))?;
        // Reap it whenever the editor (or the launcher) exits.
        std::thread::spawn(move || child.wait());
        Ok(())
    }

    /// Records a script's error, or clears it, in the quickfix file.
    pub fn report_chart_script_error(
        &self,
        name: &str,
        error: Option<&ChartScriptError>,
    ) -> Result<()> {
        let path = self.chart_script_path(name)?;
        let errors = path.with_file_name(ERRORS_FILE);
        let existing = std::fs::read_to_string(&errors).unwrap_or_default();
        let next = quickfix(&existing, &path.display().to_string(), error);
        if next != existing {
            std::fs::write(&errors, next).map_err(io(&errors))?;
        }
        Ok(())
    }
}

/// Watches a scripts folder until dropped, reporting each script whose
/// source changed or that was deleted.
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
            .watch(folder, RecursiveMode::NonRecursive)
            .map_err(|e| ServiceError::Invalid(format!("watching {}: {e}", folder.display())))?;

        std::thread::Builder::new()
            .name("harrier-scripts".into())
            .spawn(move || {
                // Editors fire several events per save; report a source once.
                let mut last: HashMap<String, Option<String>> = HashMap::new();
                let mut pending: Vec<PathBuf> = Vec::new();
                loop {
                    match rx.recv_timeout(SETTLE) {
                        Ok(p) => pending.push(p),
                        Err(RecvTimeoutError::Timeout) => {
                            pending.sort();
                            pending.dedup();
                            for p in pending.drain(..) {
                                let Some(name) = script_name(&p) else {
                                    continue;
                                };
                                let source = std::fs::read_to_string(&p).ok();
                                if last.get(&name) == Some(&source) {
                                    continue;
                                }
                                last.insert(name.clone(), source.clone());
                                on_change(ChartScriptChange { name, source });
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

    #[test]
    fn names_and_slugs() {
        assert_eq!(
            script_name(Path::new("/c/power-gct.js")).as_deref(),
            Some("power-gct")
        );
        assert_eq!(script_name(Path::new("/c/.hidden.js")), None);
        assert_eq!(script_name(Path::new("/c/harrier.d.ts")), None);
        assert_eq!(script_name(Path::new("/c/notes.txt")), None);
        assert!(!valid_name("../x") && !valid_name("a/b") && !valid_name(""));
        assert_eq!(slug("Power vs GCT (Stryd)"), "power-vs-gct-stryd");
        assert_eq!(slug("!!"), "chart");
    }

    #[test]
    fn catalogs_streams_for_editors() {
        let uses = [
            StreamUse {
                key: harrier_core::Channel::Speed.into(),
                unit: None,
                activities: 12,
            },
            StreamUse {
                key: StreamKey::Field("Form Power".into()),
                unit: Some("Watts".into()),
                activities: 1,
            },
            StreamUse {
                key: StreamKey::Field("current_stress".into()),
                unit: Some(String::new()),
                activities: 3,
            },
        ];
        let ts = streams_types(&uses);
        assert!(
            ts.contains(
                "  /** Channel, in metres per second. In 12 activities. */\n  \"speed\": true;\n"
            ),
            "{ts}"
        );
        assert!(
            ts.contains(
                "  /** Field from the file, in Watts. In 1 activity. */\n  \"Form Power\": true;\n"
            ),
            "{ts}"
        );
        assert!(
            ts.contains("without a unit. In 3 activities. */\n  \"current_stress\": true;"),
            "{ts}"
        );
        assert!(ts.trim_end().ends_with('}'));
    }

    #[test]
    fn imported_streams_reach_the_catalog() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(&dir.path().join("lib")).unwrap();
        let folder = lib.prepare_charts_folder().unwrap();
        let ride = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../activities/20260201-110758-activity_21769983496.fit");
        lib.import_file(&ride, crate::DuplicatePolicy::Ask);
        lib.write_stream_catalog().unwrap();
        let ts = std::fs::read_to_string(folder.join(STREAMS_FILE)).unwrap();
        assert!(ts.contains("\"hr\": true;"), "{ts}");
        assert!(
            ts.contains("in Breaths/min. In 1 activity. */\n  \"enhanced_respiration_rate\""),
            "{ts}"
        );
    }

    #[test]
    fn template_quotes_the_name() {
        let t = template("Power \"vs\" GCT");
        assert!(t.contains(r#"name: "Power \"vs\" GCT","#), "{t}");
        assert!(t.starts_with("// Power \"vs\" GCT: a Harrier chart script."));
    }

    #[test]
    fn quickfix_keeps_one_line_per_script() {
        let e = |line| ChartScriptError {
            line,
            column: 5,
            message: "y is undefined\nat draw".into(),
        };
        let one = quickfix("", "/c/a.js", Some(&e(3)));
        assert_eq!(one, "/c/a.js:3:5: y is undefined\n");
        let two = quickfix(&one, "/c/b.js", Some(&e(9)));
        let moved = quickfix(&two, "/c/a.js", Some(&e(4)));
        assert_eq!(
            moved,
            "/c/b.js:9:5: y is undefined\n/c/a.js:4:5: y is undefined\n"
        );
        assert_eq!(
            quickfix(&moved, "/c/b.js", None),
            "/c/a.js:4:5: y is undefined\n"
        );
    }

    #[test]
    fn editor_commands() {
        let file = Path::new("/My Charts/it's.js");
        assert_eq!(
            editor_command("kitty nvim +{line} {file}", file, Some(12), "/bin/zsh"),
            vec![
                "/bin/zsh".to_string(),
                "-lc".into(),
                r"kitty nvim +12 '/My Charts/it'\''s.js'".into()
            ]
        );
        let default = editor_command("  ", file, None, "/bin/zsh");
        if cfg!(target_os = "macos") {
            assert_eq!(default[0], "osascript");
            assert!(
                default[2].contains(r#"exec ${VISUAL:-${EDITOR:-vi}} '/My Charts/it'\\''s.js'"#)
            );
        } else {
            assert_eq!(default, vec!["xdg-open", "/My Charts/it's.js"]);
        }
    }

    #[test]
    fn folder_scripts_and_settings() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(&dir.path().join("lib")).unwrap();
        assert_eq!(lib.charts_folder().unwrap(), dir.path().join("lib/charts"));
        assert!(lib.chart_scripts().unwrap().is_empty());
        assert!(lib.chart_open_on_create().unwrap());

        let mine = dir.path().join("dotfiles/charts");
        assert_eq!(lib.set_charts_folder(Some(&mine)).unwrap(), mine);
        for f in [
            "harrier.d.ts",
            "harrier-data.d.ts",
            STREAMS_FILE,
            "jsconfig.json",
        ] {
            assert!(mine.join(f).is_file(), "{f}");
        }
        let a = lib.create_chart_script("Power vs GCT").unwrap();
        let b = lib.create_chart_script("Power vs GCT").unwrap();
        assert_eq!(
            (a.name.as_str(), b.name.as_str()),
            ("power-vs-gct", "power-vs-gct-2")
        );
        assert_eq!(
            lib.chart_scripts()
                .unwrap()
                .iter()
                .map(|s| &s.name)
                .collect::<Vec<_>>(),
            vec!["power-vs-gct", "power-vs-gct-2"]
        );
        assert!(
            lib.chart_script_source("power-vs-gct")
                .unwrap()
                .contains("Power vs GCT")
        );
        assert!(lib.chart_script_source("../lib/harrier").is_err());

        let error = ChartScriptError {
            line: 2,
            column: 1,
            message: "oops".into(),
        };
        lib.report_chart_script_error("power-vs-gct", Some(&error))
            .unwrap();
        let errors = std::fs::read_to_string(mine.join(ERRORS_FILE)).unwrap();
        assert!(errors.ends_with("power-vs-gct.js:2:1: oops\n"), "{errors}");
        lib.report_chart_script_error("power-vs-gct", None).unwrap();
        assert_eq!(std::fs::read_to_string(mine.join(ERRORS_FILE)).unwrap(), "");

        lib.set_setting(OPEN_ON_CREATE_SETTING, &Value::Bool(false))
            .unwrap();
        assert!(!lib.chart_open_on_create().unwrap());
        lib.set_charts_folder(None).unwrap();
        assert_eq!(lib.charts_folder().unwrap(), dir.path().join("lib/charts"));
    }

    fn next(rx: &Receiver<ChartScriptChange>) -> ChartScriptChange {
        rx.recv_timeout(Duration::from_secs(10)).expect("a change")
    }

    #[test]
    fn watcher_reports_saves_and_deletes_once() {
        let dir = tempfile::tempdir().unwrap();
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
                name: "gct".into(),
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
        assert!(rx.recv_timeout(Duration::from_millis(400)).is_err());
    }
}
