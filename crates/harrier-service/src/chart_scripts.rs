//! Chart scripts: plain JavaScript files in a folder of the user's choosing
//! (`charts/` in the library by default). Each `.js` file at the top of the
//! folder is a chart type `script:<name>`; files in subfolders are modules
//! charts import (`./lib/pace.js`), and `imports.json` maps package names
//! to files in the folder. The folder is watched, so saving any of them in
//! any editor redraws the charts using it. What a script exports is
//! described in `chart_scripts/harrier.d.ts`, which is written into the
//! folder with the data types and a catalog of the library's streams
//! (`harrier-streams.d.ts`), so editors' language servers can check
//! scripts and complete stream names.

mod editor;
mod watch;

use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;

use harrier_core::StreamKey;
use harrier_store::streams::StreamUse;

pub use editor::editor_command;
pub use watch::{SETTLE, ScriptWatcher};

use crate::{Library, Result, ServiceError};

/// Setting: the scripts folder; unset means `charts/` in the library.
pub const FOLDER_SETTING: &str = "charts_folder";
/// Setting: the command that opens a script; empty means `$VISUAL` or
/// `$EDITOR` in a Terminal window.
pub const EDITOR_SETTING: &str = "chart_editor_command";
/// Setting: whether a new script opens in the editor (else the UI says
/// where it is); on unless set to false.
pub const OPEN_ON_CREATE_SETTING: &str = "chart_open_on_create";
/// Setting: what renaming a chart does, `"copy"` (the default) or
/// `"move"`.
pub const RENAME_SETTING: &str = "chart_rename";

/// Errors in `file:line:column: message` form, for an editor's quickfix
/// list (`:cfile` in Vim).
pub const ERRORS_FILE: &str = ".harrier-errors";
/// Maps package names to files in the folder, like an import map.
pub const IMPORTS_FILE: &str = "imports.json";
/// Name of the generated catalog of the library's streams.
pub const STREAMS_FILE: &str = "harrier-streams.d.ts";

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
  "include": ["**/*.js", "**/*.mjs", "*.d.ts"],
  "exclude": ["node_modules"]
}
"#;
/// The `jsconfig.json` earlier versions wrote, replaced when found as is.
const OLD_JSCONFIG: &str = r#"{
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

/// A file of the scripts folder changed: its new contents, or none once
/// deleted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ChartScriptChange {
    /// Relative to the folder, with `/`: `pace.js`, `lib/pace.js`,
    /// `imports.json`.
    pub path: String,
    /// The chart's name, when the file is a chart.
    pub name: Option<String>,
    pub source: Option<String>,
}

/// Where a chart failed: a place in the chart or in a file it imports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ChartScriptError {
    /// Relative to the folder, with `/`.
    pub file: String,
    pub line: u32,
    pub column: u32,
    pub message: String,
}

/// What renaming a chart did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct RenamedChartScript {
    /// The script under its new name.
    pub script: ChartScript,
    /// True when the old file is gone and pages use the new one; false
    /// for a copy.
    pub moved: bool,
    /// Whether the script's `name: "..."` now holds the new name.
    pub named: bool,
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

/// A file a chart may read: a relative path with `/`, inside the folder,
/// through no hidden folder, ending in `.js`, `.mjs` or `.json`. Returns
/// it with `.` segments dropped.
pub fn module_path(path: &str) -> Option<String> {
    let parts: Vec<&str> = path
        .split('/')
        .filter(|p| *p != "." && !p.is_empty())
        .collect();
    let ok = !path.starts_with('/')
        && !parts.is_empty()
        && parts
            .iter()
            .all(|p| *p != ".." && !p.starts_with('.') && !p.contains('\\'))
        && [".js", ".mjs", ".json"].iter().any(|e| path.ends_with(e));
    ok.then(|| parts.join("/"))
}

/// The path of a changed file relative to `folder`, if the watcher should
/// report it: a module path outside `node_modules`.
pub fn watched_path(folder: &Path, file: &Path) -> Option<String> {
    let rel = file.strip_prefix(folder).ok()?;
    let parts: Vec<&str> = rel
        .components()
        .map(|c| match c {
            Component::Normal(s) => s.to_str(),
            _ => None,
        })
        .collect::<Option<_>>()?;
    if parts.contains(&"node_modules") {
        return None;
    }
    module_path(&parts.join("/"))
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

fn one_line(title: &str) -> String {
    title.replace(['\n', '\r'], " ")
}

fn js_string(s: &str) -> String {
    serde_json::to_string(s).expect("strings serialise")
}

/// A new script's source.
pub fn template(title: &str) -> String {
    TEMPLATE
        .replace("{{title}}", &one_line(title))
        .replace("{{name}}", &js_string(&one_line(title)))
}

/// The source with the string of its first `name: "..."` line replaced by
/// `title`, or `None` when there is no such line.
pub fn set_script_name(source: &str, title: &str) -> Option<String> {
    let mut offset = 0;
    for line in source.split_inclusive('\n') {
        let indent = line.len() - line.trim_start().len();
        if let Some(rest) = line.trim_start().strip_prefix("name:") {
            let gap = rest.len() - rest.trim_start().len();
            let literal = rest.trim_start();
            let quote = literal
                .chars()
                .next()
                .filter(|q| matches!(q, '"' | '\'' | '`'))?;
            let mut escaped = false;
            let end = literal.char_indices().skip(1).find_map(|(i, c)| {
                let closes = c == quote && !escaped;
                escaped = c == '\\' && !escaped;
                closes.then_some(i)
            })?;
            let start = offset + indent + "name:".len() + gap;
            let mut out = source.to_string();
            out.replace_range(start..start + end + 1, &js_string(&one_line(title)));
            return Some(out);
        }
        offset += line.len();
    }
    None
}

/// `existing` quickfix lines with those of chart `chart` replaced by
/// `error`, located at `file` (an absolute path). Each line names its
/// chart at the end, as errors in shared modules belong to the chart that
/// ran them.
pub fn quickfix(existing: &str, chart: &str, error: Option<(&str, &ChartScriptError)>) -> String {
    let tag = format!(" [{chart}]");
    let mut lines: Vec<String> = existing
        .lines()
        .filter(|l| !l.ends_with(&tag))
        .map(str::to_string)
        .collect();
    if let Some((file, e)) = error {
        let message = e.message.lines().next().unwrap_or_default();
        lines.push(format!("{file}:{}:{}: {message}{tag}", e.line, e.column));
    }
    lines.iter().map(|l| format!("{l}\n")).collect()
}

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
        out.push_str(&format!("  /** {doc} */\n  {}: true;\n", js_string(&name)));
    }
    out.push_str("}\n");
    out
}

/// Writes the type files, and a `jsconfig.json` unless the user has their
/// own, so language servers check scripts.
pub fn write_types(folder: &Path) -> Result<()> {
    let write = |name: &str, text: &str| {
        let p = folder.join(name);
        std::fs::write(&p, text).map_err(io(&p))
    };
    write("harrier.d.ts", TYPES)?;
    write("harrier-data.d.ts", DATA_TYPES)?;
    let jsconfig = std::fs::read_to_string(folder.join("jsconfig.json")).ok();
    if jsconfig.is_none() || jsconfig.as_deref() == Some(OLD_JSCONFIG) {
        write("jsconfig.json", JSCONFIG)?;
    }
    Ok(())
}

fn io(path: &Path) -> impl FnOnce(std::io::Error) -> ServiceError + '_ {
    move |e| ServiceError::Io(path.display().to_string(), e)
}

/// The first of `base`, `base-2`, `base-3`, ... that is `keep` or free.
fn free_name(folder: &Path, base: &str, keep: Option<&str>) -> String {
    (1..)
        .map(|i| {
            if i == 1 {
                base.to_string()
            } else {
                format!("{base}-{i}")
            }
        })
        .find(|n| Some(n.as_str()) == keep || !folder.join(format!("{n}.js")).exists())
        .expect("some name is free")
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

    /// The charts in the folder, by name.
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

    /// A file of the folder by relative path (see [`module_path`]).
    fn chart_file_path(&self, path: &str) -> Result<PathBuf> {
        let rel = module_path(path)
            .ok_or_else(|| ServiceError::Invalid(format!("not a chart script file: {path:?}")))?;
        Ok(self.charts_folder()?.join(rel))
    }

    pub fn chart_script_source(&self, name: &str) -> Result<String> {
        let path = self.chart_script_path(name)?;
        std::fs::read_to_string(&path).map_err(io(&path))
    }

    /// A chart, module or import map, by its path relative to the folder.
    pub fn chart_script_file(&self, path: &str) -> Result<String> {
        let file = self.chart_file_path(path)?;
        std::fs::read_to_string(&file).map_err(io(&file))
    }

    /// Writes a new script from the template, named after `title`, with
    /// `-2`, `-3`, ... added if the name is taken.
    pub fn create_chart_script(&self, title: &str) -> Result<ChartScript> {
        let folder = self.prepare_charts_folder()?;
        let name = free_name(&folder, &slug(title), None);
        let path = folder.join(format!("{name}.js"));
        std::fs::write(&path, template(title)).map_err(io(&path))?;
        Ok(ChartScript {
            name,
            path: path.display().to_string(),
        })
    }

    /// Whether renaming moves the file rather than copying it.
    pub fn chart_rename_moves(&self) -> Result<bool> {
        Ok(matches!(self.setting(RENAME_SETTING)?, Some(Value::String(s)) if s == "move"))
    }

    /// Renames a chart to `title`: a file named after it, whose
    /// `name: "..."` says it. By default the old file stays (a copy for
    /// the tile being renamed); with the rename setting at "move", the old
    /// file goes and every page using it uses the new one.
    pub fn rename_chart_script(&self, name: &str, title: &str) -> Result<RenamedChartScript> {
        let old = self.chart_script_path(name)?;
        let source = std::fs::read_to_string(&old).map_err(io(&old))?;
        let moved = self.chart_rename_moves()?;
        let folder = self.charts_folder()?;
        let new_name = free_name(&folder, &slug(title), moved.then_some(name));
        let renamed = set_script_name(&source, title);
        let named = renamed.is_some();
        let path = folder.join(format!("{new_name}.js"));
        std::fs::write(&path, renamed.unwrap_or(source)).map_err(io(&path))?;
        if moved && new_name != name {
            std::fs::remove_file(&old).map_err(io(&old))?;
            self.replace_chart_in_pages(&format!("script:{name}"), &format!("script:{new_name}"))?;
        }
        Ok(RenamedChartScript {
            script: ChartScript {
                name: new_name,
                path: path.display().to_string(),
            },
            moved,
            named,
        })
    }

    /// Whether new scripts open in the editor.
    pub fn chart_open_on_create(&self) -> Result<bool> {
        Ok(!matches!(
            self.setting(OPEN_ON_CREATE_SETTING)?,
            Some(Value::Bool(false))
        ))
    }

    /// Opens a file of the folder, by relative path, in the user's editor
    /// (see [`editor_command`]).
    pub fn open_chart_script(&self, path: &str, line: Option<u32>) -> Result<()> {
        let file = self.chart_file_path(path)?;
        let template = match self.setting(EDITOR_SETTING)? {
            Some(Value::String(s)) => s,
            _ => String::new(),
        };
        editor::open(&template, &file, line)
    }

    /// Records a chart's error, or clears it, in the quickfix file.
    pub fn report_chart_script_error(
        &self,
        name: &str,
        error: Option<&ChartScriptError>,
    ) -> Result<()> {
        let chart = self.chart_script_path(name)?;
        let errors = chart.with_file_name(ERRORS_FILE);
        let at = match error {
            Some(e) => Some((self.chart_file_path(&e.file)?.display().to_string(), e)),
            None => None,
        };
        let existing = std::fs::read_to_string(&errors).unwrap_or_default();
        let next = quickfix(
            &existing,
            &format!("{name}.js"),
            at.as_ref().map(|(f, e)| (f.as_str(), *e)),
        );
        if next != existing {
            std::fs::write(&errors, next).map_err(io(&errors))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_slugs_and_paths() {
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

        assert_eq!(module_path("./lib/pace.js").as_deref(), Some("lib/pace.js"));
        assert_eq!(
            module_path("vendor/arquero.mjs").as_deref(),
            Some("vendor/arquero.mjs")
        );
        assert_eq!(module_path("imports.json").as_deref(), Some("imports.json"));
        for bad in [
            "../x.js",
            "/etc/x.js",
            "lib/../../x.js",
            ".git/x.js",
            "lib/x.ts",
            "a\\b.js",
        ] {
            assert_eq!(module_path(bad), None, "{bad}");
        }
        let folder = Path::new("/c");
        assert_eq!(
            watched_path(folder, Path::new("/c/lib/pace.js")).as_deref(),
            Some("lib/pace.js")
        );
        assert_eq!(
            watched_path(folder, Path::new("/c/node_modules/x/index.js")),
            None
        );
        assert_eq!(watched_path(folder, Path::new("/c/.harrier-errors")), None);
        assert_eq!(watched_path(folder, Path::new("/elsewhere/x.js")), None);
    }

    #[test]
    fn sets_the_name_in_a_script() {
        let source = "export default {\n  name: \"Old \\\"one\\\"\",\n  scope: \"activity\",\n};\n";
        assert_eq!(
            set_script_name(source, "Pace vs HR").unwrap(),
            "export default {\n  name: \"Pace vs HR\",\n  scope: \"activity\",\n};\n"
        );
        assert_eq!(
            set_script_name("const x = 1;\n  name:   'single',\n", "New").unwrap(),
            "const x = 1;\n  name:   \"New\",\n"
        );
        assert_eq!(
            set_script_name("export default { name: title };\n", "New"),
            None
        );
        assert_eq!(set_script_name("no name here\n", "New"), None);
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
        harrier_fixtures::require!("activities");
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(&dir.path().join("lib")).unwrap();
        let folder = lib.prepare_charts_folder().unwrap();
        let ride = harrier_fixtures::path("activities/20260201-110758-activity_21769983496.fit");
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
        assert_eq!(
            set_script_name(&t, "Renamed")
                .unwrap()
                .matches("name: \"Renamed\"")
                .count(),
            1
        );
    }

    #[test]
    fn quickfix_keeps_one_line_per_chart() {
        let e = |file: &str, line| ChartScriptError {
            file: file.into(),
            line,
            column: 5,
            message: "y is undefined\nat draw".into(),
        };
        let one = quickfix("", "a.js", Some(("/c/a.js", &e("a.js", 3))));
        assert_eq!(one, "/c/a.js:3:5: y is undefined [a.js]\n");
        // An error in a shared module, run by chart b.
        let two = quickfix(&one, "b.js", Some(("/c/lib/m.js", &e("lib/m.js", 9))));
        let moved = quickfix(&two, "a.js", Some(("/c/a.js", &e("a.js", 4))));
        assert_eq!(
            moved,
            "/c/lib/m.js:9:5: y is undefined [b.js]\n/c/a.js:4:5: y is undefined [a.js]\n"
        );
        assert_eq!(
            quickfix(&moved, "b.js", None),
            "/c/a.js:4:5: y is undefined [a.js]\n"
        );
    }

    #[test]
    fn folder_scripts_files_and_settings() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(&dir.path().join("lib")).unwrap();
        assert_eq!(lib.charts_folder().unwrap(), dir.path().join("lib/charts"));
        assert!(lib.chart_scripts().unwrap().is_empty());
        assert!(lib.chart_open_on_create().unwrap());

        let mine = dir.path().join("dotfiles/charts");
        std::fs::create_dir_all(&mine).unwrap();
        std::fs::write(mine.join("jsconfig.json"), OLD_JSCONFIG).unwrap();
        assert_eq!(lib.set_charts_folder(Some(&mine)).unwrap(), mine);
        for f in [
            "harrier.d.ts",
            "harrier-data.d.ts",
            STREAMS_FILE,
            "jsconfig.json",
        ] {
            assert!(mine.join(f).is_file(), "{f}");
        }
        assert_eq!(
            std::fs::read_to_string(mine.join("jsconfig.json")).unwrap(),
            JSCONFIG
        );
        let a = lib.create_chart_script("Power vs GCT").unwrap();
        let b = lib.create_chart_script("Power vs GCT").unwrap();
        assert_eq!(
            (a.name.as_str(), b.name.as_str()),
            ("power-vs-gct", "power-vs-gct-2")
        );
        // Modules in subfolders are files, not charts.
        std::fs::create_dir_all(mine.join("lib")).unwrap();
        std::fs::write(mine.join("lib/pace.js"), "export const k = 3.6;").unwrap();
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
        assert_eq!(
            lib.chart_script_file("./lib/pace.js").unwrap(),
            "export const k = 3.6;"
        );
        assert!(lib.chart_script_source("../lib/harrier").is_err());
        assert!(lib.chart_script_file("../lib/harrier.db").is_err());

        let error = ChartScriptError {
            file: "lib/pace.js".into(),
            line: 2,
            column: 1,
            message: "oops".into(),
        };
        lib.report_chart_script_error("power-vs-gct", Some(&error))
            .unwrap();
        let errors = std::fs::read_to_string(mine.join(ERRORS_FILE)).unwrap();
        assert!(
            errors.ends_with("lib/pace.js:2:1: oops [power-vs-gct.js]\n"),
            "{errors}"
        );
        lib.report_chart_script_error("power-vs-gct", None).unwrap();
        assert_eq!(std::fs::read_to_string(mine.join(ERRORS_FILE)).unwrap(), "");

        lib.set_setting(OPEN_ON_CREATE_SETTING, &Value::Bool(false))
            .unwrap();
        assert!(!lib.chart_open_on_create().unwrap());
        lib.set_charts_folder(None).unwrap();
        assert_eq!(lib.charts_folder().unwrap(), dir.path().join("lib/charts"));
    }

    fn page_with(lib: &Library, chart: &str) -> String {
        let spec = serde_json::json!({"schema": 1, "tab": "activities", "name": "Mine",
            "tiles": [{"id": "t1", "x": 0, "y": 0, "w": 6, "h": 4, "chart": chart, "config": {}}]});
        lib.save_page(None, None, &spec).unwrap().id
    }

    fn chart_of(lib: &Library, page: &str) -> String {
        lib.page(page).unwrap().spec["tiles"][0]["chart"]
            .as_str()
            .unwrap()
            .to_string()
    }

    #[test]
    fn renaming_copies_by_default_and_moves_when_set() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(&dir.path().join("lib")).unwrap();
        let folder = lib.prepare_charts_folder().unwrap();
        lib.create_chart_script("My chart").unwrap();
        let page = page_with(&lib, "script:my-chart");

        let copy = lib.rename_chart_script("my-chart", "Pace vs HR").unwrap();
        assert_eq!(
            (copy.script.name.as_str(), copy.moved, copy.named),
            ("pace-vs-hr", false, true)
        );
        assert!(folder.join("my-chart.js").is_file());
        assert!(
            lib.chart_script_source("pace-vs-hr")
                .unwrap()
                .contains("name: \"Pace vs HR\",")
        );
        assert_eq!(chart_of(&lib, &page), "script:my-chart");
        // Copying under the same name still makes a new file.
        assert_eq!(
            lib.rename_chart_script("pace-vs-hr", "Pace vs HR")
                .unwrap()
                .script
                .name,
            "pace-vs-hr-2"
        );

        lib.set_setting(RENAME_SETTING, &Value::String("move".into()))
            .unwrap();
        let moved = lib.rename_chart_script("my-chart", "Easy runs").unwrap();
        assert_eq!(
            (moved.script.name.as_str(), moved.moved),
            ("easy-runs", true)
        );
        assert!(!folder.join("my-chart.js").exists());
        assert_eq!(chart_of(&lib, &page), "script:easy-runs");
        // Moving to the same file name only changes the name inside.
        let same = lib.rename_chart_script("easy-runs", "Easy  runs").unwrap();
        assert_eq!(same.script.name, "easy-runs");
        assert!(
            lib.chart_script_source("easy-runs")
                .unwrap()
                .contains("\"Easy  runs\"")
        );
    }
}
