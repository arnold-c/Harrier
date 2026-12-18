//! Page layouts: built-in pages shipped as JSON, user pages, user copies of
//! built-ins, and sharing as `.harrierpage` bundles.

use harrier_metrics::custom::CustomMetricDef;
use harrier_store::rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;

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

/// A shareable page with the custom metrics it uses and the plugins it
/// needs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PageBundle {
    pub format: String,
    pub schema: u32,
    pub page: Value,
    pub custom_metrics: Vec<CustomMetricDef>,
    pub plugins: Vec<String>,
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

fn new_user_id() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    format!("user:{nanos:x}")
}

impl Library {
    /// Writes the built-in pages shipped with this build.
    pub(crate) fn seed_builtin_pages(&self) -> Result<()> {
        let conn = self.conn();
        for (ord, (key, json)) in BUILTIN.iter().enumerate() {
            let spec: Value = serde_json::from_str(json)
                .map_err(|e| ServiceError::Invalid(format!("{key}: {e}")))?;
            conn.execute(
                "INSERT INTO page (id, athlete_id, tab, name, ord, spec_json, builtin) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1)
                 ON CONFLICT (id) DO UPDATE SET tab = excluded.tab, name = excluded.name, ord = excluded.ord,
                   spec_json = excluded.spec_json",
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

    /// Pages of a tab in order; a user copy replaces its built-in.
    pub fn pages(&self, tab: &str) -> Result<Vec<Page>> {
        self.page_rows(
            "SELECT id, tab, name, ord, spec_json, builtin, base_id FROM page p
             WHERE athlete_id = ?1 AND tab = ?2
               AND NOT (builtin = 1 AND EXISTS (SELECT 1 FROM page c WHERE c.base_id = p.id))
             ORDER BY ord, name",
            params![self.athlete(), tab],
        )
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
                format!("user:{}", p.id.trim_start_matches("builtin:")),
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

    pub fn export_page(&self, id: &str) -> Result<PageBundle> {
        let page = self.page(id)?;
        let mut strings = Vec::new();
        config_strings(&page.spec, &mut strings);
        let custom_metrics = self
            .custom_metrics()?
            .into_iter()
            .filter(|m| strings.contains(&m.key))
            .collect();
        Ok(PageBundle {
            format: "harrier-page".into(),
            schema: 1,
            plugins: plugin_charts(&page.spec),
            page: page.spec,
            custom_metrics,
        })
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
        })
    }

    /// Installs a bundle's custom metrics and adds its page.
    pub fn import_page_bundle(&self, bundle: &PageBundle) -> Result<Page> {
        self.preview_page_bundle(bundle)?;
        for m in &bundle.custom_metrics {
            self.save_custom_metric(m)?;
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
        let bundle = lib.export_page(&page.id).unwrap();
        assert_eq!(bundle.custom_metrics.len(), 1);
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

    #[test]
    fn settings_round_trip() {
        let (_d, lib) = lib();
        assert_eq!(lib.setting("week_start").unwrap(), None);
        lib.set_setting("week_start", &"sun".into()).unwrap();
        assert_eq!(lib.setting("week_start").unwrap(), Some(Value::from("sun")));
    }
}
