//! Page layouts: built-in pages shipped as JSON, user pages, user copies of
//! built-ins, and sharing as `.harrierpage` bundles.

use harrier_metrics::custom::CustomMetricDef;
use harrier_store::rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;

use crate::chart_scripts::{self, IMPORTS_FILE};
use crate::{Library, Result, ServiceError};

/// Current page schema version.
pub const PAGE_SCHEMA: u64 = 1;

/// Built-in pages, in display order.
const BUILTIN: &[(&str, &str)] = &[
    (
        "activity-summary",
        include_str!("../pages/activity-summary.json"),
    ),
    (
        "activity-plots",
        include_str!("../pages/activity-plots.json"),
    ),
    ("activity-laps", include_str!("../pages/activity-laps.json")),
    ("activity-sets", include_str!("../pages/activity-sets.json")),
    ("activity-map", include_str!("../pages/activity-map.json")),
    ("overview-load", include_str!("../pages/overview-load.json")),
    (
        "overview-strength",
        include_str!("../pages/overview-strength.json"),
    ),
    ("overview-body", include_str!("../pages/overview-body.json")),
    (
        "segment-efforts",
        include_str!("../pages/segment-efforts.json"),
    ),
];

pub const TABS: &[&str] = &["activities", "overview", "segments"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Page {
    pub id: String,
    pub tab: String,
    pub name: String,
    pub ord: i32,
    /// The page document: `{schema, tab, name, tiles: [...]}`.
    pub spec: Value,
    pub builtin: bool,
    /// For a user copy of a built-in page, the built-in's id.
    pub base_id: Option<String>,
}

/// A shareable page with the custom metrics it uses, the plugins it
/// needs and the chart scripts it shows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PageBundle {
    pub format: String,
    pub schema: u32,
    pub page: Value,
    pub custom_metrics: Vec<CustomMetricDef>,
    pub plugins: Vec<String>,
    /// Bundles from before scripts were carried have none.
    #[serde(default)]
    pub files: Vec<BundledFile>,
}

/// A file of the chart scripts folder a bundle carries: a chart a tile
/// shows, a module it imports, or `imports.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct BundledFile {
    /// Relative to the scripts folder, with `/` (see
    /// [`chart_scripts::module_path`]).
    pub path: String,
    pub source: String,
}

/// What importing a bundled file does to the scripts folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum FileChange {
    New,
    Same,
    /// Overwrites a different file of that path; for `imports.json`,
    /// adds or changes entries.
    Changes,
}

/// A bundled file, and what importing it would do.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct BundledFilePreview {
    pub path: String,
    pub source: String,
    pub change: FileChange,
}

/// What importing a bundle would add.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct BundlePreview {
    pub name: String,
    pub tab: String,
    pub tiles: u32,
    pub new_metrics: Vec<String>,
    pub replaced_metrics: Vec<String>,
    pub missing_plugins: Vec<String>,
    /// The JavaScript it would add to the chart scripts folder, to review.
    pub files: Vec<BundledFilePreview>,
}

/// Checks a page document's shape. Chart configs are checked by the UI
/// against each chart's schema.
pub fn validate_spec(spec: &Value) -> std::result::Result<(), String> {
    let obj = spec.as_object().ok_or("page must be an object")?;
    if obj.get("schema").and_then(Value::as_u64) != Some(PAGE_SCHEMA) {
        return Err(format!("page schema must be {PAGE_SCHEMA}"));
    }
    let tab = obj
        .get("tab")
        .and_then(Value::as_str)
        .ok_or("page needs a tab")?;
    if !TABS.contains(&tab) {
        return Err(format!("unknown tab {tab}"));
    }
    if obj
        .get("name")
        .and_then(Value::as_str)
        .is_none_or(|n| n.trim().is_empty())
    {
        return Err("page needs a name".into());
    }
    let tiles = obj
        .get("tiles")
        .and_then(Value::as_array)
        .ok_or("page needs tiles")?;
    for (i, t) in tiles.iter().enumerate() {
        let t = t.as_object().ok_or(format!("tile {i} must be an object"))?;
        if t.get("chart").and_then(Value::as_str).is_none() {
            return Err(format!("tile {i} needs a chart"));
        }
        for (k, min) in [("x", 0), ("y", 0), ("w", 1), ("h", 1)] {
            if t.get(k).and_then(Value::as_u64).is_none_or(|v| v < min) {
                return Err(format!("tile {i} needs {k} ≥ {min}"));
            }
        }
    }
    Ok(())
}

fn field(spec: &Value, key: &str) -> String {
    spec.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// String values anywhere in tile configs, to find custom metrics used.
fn config_strings(spec: &Value, out: &mut Vec<String>) {
    match spec {
        Value::String(s) => out.push(s.clone()),
        Value::Array(a) => a.iter().for_each(|v| config_strings(v, out)),
        Value::Object(o) => o.values().for_each(|v| config_strings(v, out)),
        _ => {}
    }
}

fn plugin_charts(spec: &Value) -> Vec<String> {
    let mut ids: Vec<String> = spec
        .get("tiles")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|t| t.get("chart").and_then(Value::as_str))
        .filter_map(|c| c.strip_prefix("plugin:").map(str::to_string))
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

/// The chart scripts tiles show, by name.
fn script_charts(spec: &Value) -> Vec<String> {
    let mut names: Vec<String> = spec
        .get("tiles")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|t| t.get("chart").and_then(Value::as_str))
        .filter_map(|c| c.strip_prefix("script:").map(str::to_string))
        .collect();
    names.sort();
    names.dedup();
    names
}

/// A bundled file's path, if it is a file of the scripts folder as
/// written, with nothing to tidy: so a bundle cannot reach outside it.
fn bundled_path(path: &str) -> Result<&str> {
    match chart_scripts::module_path(path) {
        Some(p) if p == path => Ok(path),
        _ => Err(ServiceError::Invalid(format!(
            "the bundle names a file outside the chart scripts folder: {path:?}"
        ))),
    }
}

/// An import map's entries: `{ "name": "./file.js" }`, or
/// `{ "imports": { ... } }`.
fn import_entries(text: &str) -> Result<serde_json::Map<String, Value>> {
    let bad = || ServiceError::Invalid(format!("{IMPORTS_FILE} is not an import map"));
    let json: Value = serde_json::from_str(text).map_err(|_| bad())?;
    let map = json.get("imports").unwrap_or(&json);
    let entries = map.as_object().ok_or_else(bad)?;
    Ok(entries
        .iter()
        .filter(|(_, v)| v.is_string())
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect())
}

/// `existing` import map with the bundle's entries added, a bundled entry
/// winning over one of the same name, in the shape `existing` has.
fn merged_imports(existing: Option<&str>, bundled: &str) -> Result<String> {
    let add = import_entries(bundled)?;
    let Some(existing) = existing else {
        return Ok(bundled.to_string());
    };
    let mut json: Value = serde_json::from_str(existing)
        .map_err(|_| ServiceError::Invalid(format!("your {IMPORTS_FILE} does not read")))?;
    let target = match json.get_mut("imports") {
        Some(inner) => inner,
        None => &mut json,
    };
    let map = target.as_object_mut().ok_or_else(|| {
        ServiceError::Invalid(format!("your {IMPORTS_FILE} is not an import map"))
    })?;
    map.extend(add);
    Ok(serde_json::to_string_pretty(&json).expect("JSON serialises") + "\n")
}

fn new_user_id() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    format!("user:{nanos:x}")
}

impl Library {
    /// Writes the built-in pages shipped with this build. They are every
    /// athlete's, kept under this handle's athlete.
    pub(crate) fn seed_builtin_pages(&self) -> Result<()> {
        let conn = self.conn();
        for (ord, (key, json)) in BUILTIN.iter().enumerate() {
            let spec: Value = serde_json::from_str(json)
                .map_err(|e| ServiceError::Invalid(format!("{key}: {e}")))?;
            conn.execute(
                "INSERT INTO page (id, athlete_id, tab, name, ord, spec_json, builtin) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1)
                 ON CONFLICT (id) DO UPDATE SET athlete_id = excluded.athlete_id, tab = excluded.tab,
                   name = excluded.name, ord = excluded.ord, spec_json = excluded.spec_json",
                params![format!("builtin:{key}"), self.athlete(), field(&spec, "tab"), field(&spec, "name"), ord as i32, json],
            )?;
        }
        Ok(())
    }

    fn page_rows(
        &self,
        sql: &str,
        args: impl harrier_store::rusqlite::Params,
    ) -> Result<Vec<Page>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt.query_map(args, |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i32>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, bool>(5)?,
                r.get::<_, Option<String>>(6)?,
            ))
        })?;
        rows.map(|row| {
            let (id, tab, name, ord, spec, builtin, base_id) = row?;
            Ok(Page {
                spec: serde_json::from_str(&spec)
                    .map_err(|e| ServiceError::Invalid(e.to_string()))?,
                id,
                tab,
                name,
                ord,
                builtin,
                base_id,
            })
        })
        .collect()
    }

    /// Pages of a tab in order: the built-in ones and the athlete's own; an
    /// athlete's copy of a built-in replaces it for them.
    pub fn pages(&self, tab: &str) -> Result<Vec<Page>> {
        self.page_rows(
            "SELECT id, tab, name, ord, spec_json, builtin, base_id FROM page p
             WHERE (athlete_id = ?1 OR builtin = 1) AND tab = ?2
               AND NOT (builtin = 1 AND EXISTS (
                 SELECT 1 FROM page c WHERE c.base_id = p.id AND c.athlete_id = ?1))
             ORDER BY ord, name",
            params![self.athlete(), tab],
        )
    }

    /// The id of this athlete's copy of built-in page `builtin`: the first
    /// athlete's as it always was, others' marked with their id.
    fn copy_id(&self, builtin: &str) -> String {
        let key = builtin.trim_start_matches("builtin:");
        match self.athlete() {
            harrier_store::DEFAULT_ATHLETE => format!("user:{key}"),
            athlete => format!("user:{key}@{athlete}"),
        }
    }

    pub fn page(&self, id: &str) -> Result<Page> {
        self.page_rows(
            "SELECT id, tab, name, ord, spec_json, builtin, base_id FROM page WHERE id = ?1",
            [id],
        )?
        .pop()
        .ok_or_else(|| ServiceError::Invalid(format!("no page {id}")))
    }

    /// Saves a page. Saving a built-in creates or updates its user copy; a
    /// page without an id is new.
    pub fn save_page(&self, id: Option<&str>, ord: Option<i32>, spec: &Value) -> Result<Page> {
        validate_spec(spec).map_err(ServiceError::Invalid)?;
        let existing = id.map(|i| self.page(i)).transpose()?;
        let (new_id, base_id, ord) = match &existing {
            Some(p) if p.builtin => (
                self.copy_id(&p.id),
                Some(p.id.clone()),
                ord.unwrap_or(p.ord),
            ),
            Some(p) => (p.id.clone(), p.base_id.clone(), ord.unwrap_or(p.ord)),
            None => (new_user_id(), None, ord.unwrap_or(1000)),
        };
        self.conn().execute(
            "INSERT INTO page (id, athlete_id, tab, name, ord, spec_json, builtin, base_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, ?7)
             ON CONFLICT (id) DO UPDATE SET tab = excluded.tab, name = excluded.name, ord = excluded.ord,
               spec_json = excluded.spec_json",
            params![new_id, self.athlete(), field(spec, "tab"), field(spec, "name"), ord, spec.to_string(), base_id],
        )?;
        self.page(&new_id)
    }

    /// Points every tile of the user's pages showing chart type `from` at
    /// `to`. Returns how many pages changed.
    pub fn replace_chart_in_pages(&self, from: &str, to: &str) -> Result<usize> {
        let pages = self.page_rows(
            "SELECT id, tab, name, ord, spec_json, builtin, base_id FROM page
             WHERE athlete_id = ?1 AND builtin = 0",
            [self.athlete()],
        )?;
        let mut changed = 0;
        for mut page in pages {
            let tiles = page.spec.get_mut("tiles").and_then(Value::as_array_mut);
            let mut hit = false;
            for tile in tiles.into_iter().flatten() {
                if tile.get("chart").and_then(Value::as_str) == Some(from) {
                    tile["chart"] = Value::String(to.to_string());
                    hit = true;
                }
            }
            if hit {
                self.conn().execute(
                    "UPDATE page SET spec_json = ?2 WHERE id = ?1",
                    params![page.id, page.spec.to_string()],
                )?;
                changed += 1;
            }
        }
        Ok(changed)
    }

    /// Deletes a user page; deleting a user copy resets its built-in.
    /// Built-in pages cannot be deleted.
    pub fn delete_page(&self, id: &str) -> Result<()> {
        if self.page(id)?.builtin {
            return Err(ServiceError::Invalid(
                "built-in pages cannot be deleted".into(),
            ));
        }
        self.conn()
            .execute("DELETE FROM page WHERE id = ?1", [id])?;
        Ok(())
    }

    /// The page as a bundle, with the chart scripts its tiles show and
    /// `modules`, the other files of the scripts folder they import (the
    /// UI works these out as it loads charts, see `scripts/modules.ts`).
    pub fn export_page(&self, id: &str, modules: &[String]) -> Result<PageBundle> {
        let page = self.page(id)?;
        let mut strings = Vec::new();
        config_strings(&page.spec, &mut strings);
        let custom_metrics = self
            .custom_metrics()?
            .into_iter()
            .filter(|m| strings.contains(&m.key))
            .collect();
        let mut paths: Vec<String> = script_charts(&page.spec)
            .iter()
            .map(|name| format!("{name}.js"))
            .chain(modules.iter().cloned())
            .collect();
        paths.sort();
        paths.dedup();
        let files = paths
            .into_iter()
            .map(|path| {
                bundled_path(&path)?;
                Ok(BundledFile {
                    source: self.chart_script_file(&path)?,
                    path,
                })
            })
            .collect::<Result<_>>()?;
        Ok(PageBundle {
            format: "harrier-page".into(),
            schema: 1,
            plugins: plugin_charts(&page.spec),
            page: page.spec,
            custom_metrics,
            files,
        })
    }

    /// What the scripts folder would hold for `file` once imported, and
    /// how that differs from what it holds now.
    fn imported_file(&self, file: &BundledFile) -> Result<(String, FileChange)> {
        let path = bundled_path(&file.path)?;
        let existing = self.chart_script_file(path).ok();
        let next = if path == IMPORTS_FILE {
            merged_imports(existing.as_deref(), &file.source)?
        } else {
            file.source.clone()
        };
        let change = match existing {
            None => FileChange::New,
            Some(e) if e == next => FileChange::Same,
            Some(_) => FileChange::Changes,
        };
        Ok((next, change))
    }

    pub fn preview_page_bundle(&self, bundle: &PageBundle) -> Result<BundlePreview> {
        if bundle.format != "harrier-page" || bundle.schema != 1 {
            return Err(ServiceError::Invalid("not a Harrier page bundle".into()));
        }
        validate_spec(&bundle.page).map_err(ServiceError::Invalid)?;
        let have = self.custom_metrics()?;
        let installed: Vec<String> = self.plugins()?.into_iter().map(|p| p.manifest.id).collect();
        let (replaced, new): (Vec<_>, Vec<_>) = bundle
            .custom_metrics
            .iter()
            .map(|m| m.key.clone())
            .partition(|k| have.iter().any(|h| &h.key == k));
        Ok(BundlePreview {
            name: field(&bundle.page, "name"),
            tab: field(&bundle.page, "tab"),
            tiles: bundle
                .page
                .get("tiles")
                .and_then(Value::as_array)
                .map_or(0, |t| t.len() as u32),
            new_metrics: new,
            replaced_metrics: replaced,
            missing_plugins: bundle
                .plugins
                .iter()
                .filter(|p| !installed.contains(p))
                .cloned()
                .collect(),
            files: bundle
                .files
                .iter()
                .map(|f| {
                    Ok(BundledFilePreview {
                        path: f.path.clone(),
                        source: f.source.clone(),
                        change: self.imported_file(f)?.1,
                    })
                })
                .collect::<Result<_>>()?,
        })
    }

    /// Installs a bundle's custom metrics and chart scripts and adds its
    /// page. A script overwrites a different file of its path, and its
    /// `imports.json` entries are added to the folder's.
    pub fn import_page_bundle(&self, bundle: &PageBundle) -> Result<Page> {
        self.preview_page_bundle(bundle)?;
        for m in &bundle.custom_metrics {
            self.save_custom_metric(m)?;
        }
        if !bundle.files.is_empty() {
            let folder = self.prepare_charts_folder()?;
            for f in &bundle.files {
                let (text, _) = self.imported_file(f)?;
                let path = folder.join(&f.path);
                let io = |e| ServiceError::Io(path.display().to_string(), e);
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent).map_err(io)?;
                }
                std::fs::write(&path, text).map_err(io)?;
            }
        }
        self.save_page(None, None, &bundle.page)
    }

    pub fn setting(&self, key: &str) -> Result<Option<Value>> {
        let json: Option<String> = self
            .conn()
            .query_row(
                "SELECT value_json FROM setting WHERE key = ?1",
                [key],
                |r| r.get(0),
            )
            .optional()?;
        Ok(json.and_then(|j| serde_json::from_str(&j).ok()))
    }

    pub fn set_setting(&self, key: &str, value: &Value) -> Result<()> {
        self.conn().execute(
            "INSERT INTO setting (key, value_json) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET value_json = excluded.value_json",
            params![key, value.to_string()],
        )?;
        Ok(())
    }

    /// A setting of this handle's athlete rather than of the library, such
    /// as their watched folders or Garmin Connect sync.
    pub fn athlete_setting(&self, key: &str) -> Result<Option<Value>> {
        let json: Option<String> = self
            .conn()
            .query_row(
                "SELECT value_json FROM athlete_setting WHERE athlete_id = ?1 AND key = ?2",
                params![self.athlete(), key],
                |r| r.get(0),
            )
            .optional()?;
        Ok(json.and_then(|j| serde_json::from_str(&j).ok()))
    }

    pub fn set_athlete_setting(&self, key: &str, value: &Value) -> Result<()> {
        self.conn().execute(
            "INSERT INTO athlete_setting (athlete_id, key, value_json) VALUES (?1, ?2, ?3)
             ON CONFLICT (athlete_id, key) DO UPDATE SET value_json = excluded.value_json",
            params![self.athlete(), key, value.to_string()],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use harrier_core::Unit;

    fn lib() -> (tempfile::TempDir, Library) {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        (dir, lib)
    }

    #[test]
    fn builtin_pages_are_valid_and_listed() {
        let (_d, lib) = lib();
        for (key, json) in BUILTIN {
            validate_spec(&serde_json::from_str(json).unwrap())
                .unwrap_or_else(|e| panic!("{key}: {e}"));
        }
        let names: Vec<String> = lib
            .pages("activities")
            .unwrap()
            .into_iter()
            .map(|p| p.name)
            .collect();
        assert_eq!(names, ["Summary", "Plots", "Laps", "Sets", "Map"]);
        assert_eq!(lib.pages("overview").unwrap().len(), 3);
        assert_eq!(lib.pages("segments").unwrap().len(), 1);

        // The map lists the laps itself, so its plots leave out their table.
        let map = lib.page("builtin:activity-map").unwrap();
        let series = &map.spec["tiles"][1];
        assert_eq!(series["chart"], "activity-series");
        assert_eq!(series["config"]["lap_table"], false);
    }

    #[test]
    fn editing_a_builtin_makes_a_copy_and_reset_restores_it() {
        let (_d, lib) = lib();
        let mut spec = lib.page("builtin:activity-plots").unwrap().spec;
        spec["name"] = "My plots".into();
        let copy = lib
            .save_page(Some("builtin:activity-plots"), None, &spec)
            .unwrap();
        assert_eq!(copy.base_id.as_deref(), Some("builtin:activity-plots"));
        let names: Vec<String> = lib
            .pages("activities")
            .unwrap()
            .into_iter()
            .map(|p| p.name)
            .collect();
        assert!(names.contains(&"My plots".to_string()) && !names.contains(&"Plots".to_string()));
        lib.delete_page(&copy.id).unwrap();
        assert!(
            lib.pages("activities")
                .unwrap()
                .iter()
                .any(|p| p.name == "Plots")
        );
        assert!(lib.delete_page("builtin:activity-plots").is_err());
        assert!(
            lib.save_page(
                None,
                None,
                &serde_json::json!({"schema": 1, "tab": "nope", "name": "x", "tiles": []})
            )
            .is_err()
        );
    }

    #[test]
    fn each_athlete_sees_the_built_in_pages_and_keeps_their_own_copies() {
        let (_d, me) = lib();
        let sam = me.for_athlete(me.create_athlete("Sam").unwrap().id);
        let names = |l: &Library| -> Vec<String> {
            l.pages("activities")
                .unwrap()
                .into_iter()
                .map(|p| p.name)
                .collect()
        };
        assert_eq!(names(&sam), names(&me));

        let mut spec = sam.page("builtin:activity-plots").unwrap().spec;
        spec["name"] = "Sam's plots".into();
        let theirs = sam
            .save_page(Some("builtin:activity-plots"), None, &spec)
            .unwrap();
        spec["name"] = "My plots".into();
        let mine = me
            .save_page(Some("builtin:activity-plots"), None, &spec)
            .unwrap();
        assert_ne!(theirs.id, mine.id);
        assert!(names(&sam).contains(&"Sam's plots".to_string()));
        assert!(!names(&sam).contains(&"My plots".to_string()));
        assert!(names(&me).contains(&"My plots".to_string()));

        let own = sam
            .save_page(None, None, &serde_json::json!({"schema": 1, "tab": "overview", "name": "Sam only", "tiles": []}))
            .unwrap();
        assert!(!me.pages("overview").unwrap().iter().any(|p| p.id == own.id));
    }

    #[test]
    fn bundles_carry_custom_metrics_and_plugins() {
        let (_d, lib) = lib();
        lib.save_custom_metric(&CustomMetricDef {
            key: "my_metric".into(),
            name: "Mine".into(),
            unit: Unit::Count,
            sports: vec![],
            script: "1.0".into(),
            version: 1,
        })
        .unwrap();
        let spec = serde_json::json!({"schema": 1, "tab": "overview", "name": "Shared", "tiles": [
            {"x": 0, "y": 0, "w": 6, "h": 4, "chart": "metric-trend", "config": {"metric": "my_metric"}},
            {"x": 6, "y": 0, "w": 6, "h": 4, "chart": "plugin:me.hrv-trend", "config": {}}
        ]});
        let page = lib.save_page(None, None, &spec).unwrap();
        let bundle = lib.export_page(&page.id, &[]).unwrap();
        assert_eq!(bundle.custom_metrics.len(), 1);
        assert!(bundle.files.is_empty());
        assert_eq!(bundle.plugins, vec!["me.hrv-trend".to_string()]);

        let (_d2, other) = self::lib();
        let preview = other.preview_page_bundle(&bundle).unwrap();
        assert_eq!(preview.new_metrics, vec!["my_metric".to_string()]);
        assert_eq!(preview.missing_plugins, vec!["me.hrv-trend".to_string()]);
        other.import_page_bundle(&bundle).unwrap();
        assert_eq!(other.custom_metrics().unwrap().len(), 1);
        assert!(
            other
                .pages("overview")
                .unwrap()
                .iter()
                .any(|p| p.name == "Shared")
        );
    }

    fn script_page(lib: &Library) -> Page {
        let spec = serde_json::json!({"schema": 1, "tab": "activities", "name": "Scripted", "tiles": [
            {"x": 0, "y": 0, "w": 6, "h": 4, "chart": "script:pace", "config": {}}
        ]});
        lib.save_page(None, None, &spec).unwrap()
    }

    #[test]
    fn bundles_carry_chart_scripts_and_their_modules() {
        let (_d, lib) = lib();
        let folder = lib.prepare_charts_folder().unwrap();
        std::fs::create_dir_all(folder.join("lib")).unwrap();
        std::fs::write(
            folder.join("pace.js"),
            "import { f } from \"./lib/fmt.js\";\n",
        )
        .unwrap();
        std::fs::write(folder.join("lib/fmt.js"), "export const f = 1;\n").unwrap();
        std::fs::write(
            folder.join(IMPORTS_FILE),
            r#"{"arquero": "./vendor/arquero.js"}"#,
        )
        .unwrap();
        let page = script_page(&lib);
        let bundle = lib
            .export_page(&page.id, &["lib/fmt.js".into(), IMPORTS_FILE.into()])
            .unwrap();
        let paths: Vec<&str> = bundle.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, [IMPORTS_FILE, "lib/fmt.js", "pace.js"]);
        assert!(lib.export_page(&page.id, &["../secret.js".into()]).is_err());

        // Another library sees the code before anything is written.
        let (_d2, other) = self::lib();
        let theirs = other.prepare_charts_folder().unwrap();
        std::fs::write(theirs.join("pace.js"), "// mine\n").unwrap();
        std::fs::write(
            theirs.join(IMPORTS_FILE),
            r#"{"imports": {"d3-extra": "./d3x.js"}}"#,
        )
        .unwrap();
        let preview = other.preview_page_bundle(&bundle).unwrap();
        let changes: Vec<(&str, FileChange)> = preview
            .files
            .iter()
            .map(|f| (f.path.as_str(), f.change))
            .collect();
        assert_eq!(
            changes,
            [
                (IMPORTS_FILE, FileChange::Changes),
                ("lib/fmt.js", FileChange::New),
                ("pace.js", FileChange::Changes),
            ]
        );
        assert_eq!(preview.files[2].source, bundle.files[2].source);
        assert_eq!(
            std::fs::read_to_string(theirs.join("pace.js")).unwrap(),
            "// mine\n"
        );

        other.import_page_bundle(&bundle).unwrap();
        let read = |p: &str| std::fs::read_to_string(theirs.join(p)).unwrap();
        assert_eq!(read("pace.js"), bundle.files[2].source);
        assert_eq!(read("lib/fmt.js"), "export const f = 1;\n");
        // Import map entries are added to theirs, in its shape.
        let map: Value = serde_json::from_str(&read(IMPORTS_FILE)).unwrap();
        assert_eq!(map["imports"]["d3-extra"], "./d3x.js");
        assert_eq!(map["imports"]["arquero"], "./vendor/arquero.js");
        let again = other.preview_page_bundle(&bundle).unwrap();
        assert!(again.files.iter().all(|f| f.change == FileChange::Same));
    }

    #[test]
    fn bundled_files_cannot_reach_outside_the_scripts_folder() {
        let (_d, lib) = lib();
        let page = script_page(&lib);
        // A chart whose script is gone is not exported without it.
        assert!(lib.export_page(&page.id, &[]).is_err());
        for bad in [
            "../evil.js",
            "/etc/evil.js",
            "./pace.js",
            ".hidden/x.js",
            "run.sh",
        ] {
            let bundle = PageBundle {
                format: "harrier-page".into(),
                schema: 1,
                page: page.spec.clone(),
                custom_metrics: vec![],
                plugins: vec![],
                files: vec![BundledFile {
                    path: bad.into(),
                    source: "alert(1)".into(),
                }],
            };
            assert!(lib.preview_page_bundle(&bundle).is_err(), "{bad}");
            assert!(lib.import_page_bundle(&bundle).is_err(), "{bad}");
        }
    }

    #[test]
    fn settings_round_trip() {
        let (_d, lib) = lib();
        assert_eq!(lib.setting("week_start").unwrap(), None);
        lib.set_setting("week_start", &"sun".into()).unwrap();
        assert_eq!(lib.setting("week_start").unwrap(), Some(Value::from("sun")));
    }
}
