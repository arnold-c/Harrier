//! Chart plugins: a folder with `manifest.json` and an ES module exporting a
//! `ChartType`. Installed into `<library>/plugins/<id>/`. Plugins run in a
//! sandboxed iframe in the UI and never get IPC access.

use std::path::{Path, PathBuf};

use harrier_store::rusqlite::params;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{Library, Result, ServiceError};

/// Plugin API version this build supports.
pub const PLUGIN_API: u32 = 1;

/// Data request kinds a plugin may declare.
pub const REQUEST_KINDS: &[&str] = &[
    "streams",
    "metric-series",
    "activities",
    "pmc",
    "mean-max",
    "cp-fit",
    "sets",
    "strength-progress",
    "body-metrics",
    "zones",
    "annotations",
    "laps",
    "route",
    "segment-efforts",
    "activity-efforts",
    "segment",
    "stream-info",
    "activity-zones",
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PluginManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub api_version: u32,
    /// "activity", "overview" or "both".
    pub scope: String,
    pub entry: String,
    #[serde(default)]
    pub requests: Vec<String>,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PluginRecord {
    pub manifest: PluginManifest,
    pub enabled: bool,
    pub path: String,
}

pub fn validate_manifest(m: &PluginManifest, folder: &Path) -> std::result::Result<(), String> {
    let id_ok = !m.id.is_empty()
        && m.id.split(['.', '-']).all(|p| {
            !p.is_empty()
                && p.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        });
    if !id_ok {
        return Err(format!(
            "plugin id {:?} must be lower-case words joined by . or -",
            m.id
        ));
    }
    if m.api_version != PLUGIN_API {
        return Err(format!(
            "plugin needs API {}, this app has {PLUGIN_API}",
            m.api_version
        ));
    }
    if !["activity", "overview", "both"].contains(&m.scope.as_str()) {
        return Err(format!("unknown scope {}", m.scope));
    }
    if m.entry.contains("..") || !m.entry.ends_with(".js") || !folder.join(&m.entry).is_file() {
        return Err(format!(
            "entry {} must be a .js file inside the plugin folder",
            m.entry
        ));
    }
    if let Some(bad) = m
        .requests
        .iter()
        .find(|r| !REQUEST_KINDS.contains(&r.as_str()))
    {
        return Err(format!("unknown data request kind {bad}"));
    }
    Ok(())
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

fn io(path: &Path) -> impl FnOnce(std::io::Error) -> ServiceError + '_ {
    move |e| ServiceError::Io(path.display().to_string(), e)
}

impl Library {
    fn plugin_dir(&self, id: &str) -> PathBuf {
        self.root().join("plugins").join(id)
    }

    pub fn plugins(&self) -> Result<Vec<PluginRecord>> {
        let conn = self.conn();
        let mut stmt =
            conn.prepare("SELECT manifest_json, enabled, path FROM plugin ORDER BY id")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, bool>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        rows.map(|row| {
            let (manifest, enabled, path) = row?;
            Ok(PluginRecord {
                manifest: serde_json::from_str(&manifest)
                    .map_err(|e| ServiceError::Invalid(e.to_string()))?,
                enabled,
                path,
            })
        })
        .collect()
    }

    /// Reads and checks a plugin folder's manifest without installing.
    pub fn read_plugin_manifest(&self, folder: &Path) -> Result<PluginManifest> {
        let path = folder.join("manifest.json");
        let text = std::fs::read_to_string(&path).map_err(io(&path))?;
        let m: PluginManifest = serde_json::from_str(&text)
            .map_err(|e| ServiceError::Invalid(format!("manifest: {e}")))?;
        validate_manifest(&m, folder).map_err(ServiceError::Invalid)?;
        Ok(m)
    }

    /// Copies a plugin folder into the library and enables it.
    pub fn install_plugin(&self, folder: &Path) -> Result<PluginRecord> {
        let m = self.read_plugin_manifest(folder)?;
        let dest = self.plugin_dir(&m.id);
        if dest.exists() {
            std::fs::remove_dir_all(&dest).map_err(io(&dest))?;
        }
        copy_dir(folder, &dest).map_err(io(&dest))?;
        self.conn().execute(
            "INSERT INTO plugin (id, version, manifest_json, enabled, path) VALUES (?1, ?2, ?3, 1, ?4)
             ON CONFLICT (id) DO UPDATE SET version = excluded.version, manifest_json = excluded.manifest_json,
               path = excluded.path",
            params![m.id, m.version, serde_json::to_string(&m).unwrap_or_default(), dest.display().to_string()],
        )?;
        Ok(PluginRecord {
            manifest: m,
            enabled: true,
            path: dest.display().to_string(),
        })
    }

    pub fn set_plugin_enabled(&self, id: &str, enabled: bool) -> Result<()> {
        self.conn().execute(
            "UPDATE plugin SET enabled = ?2 WHERE id = ?1",
            params![id, enabled],
        )?;
        Ok(())
    }

    pub fn uninstall_plugin(&self, id: &str) -> Result<()> {
        self.conn()
            .execute("DELETE FROM plugin WHERE id = ?1", [id])?;
        let dir = self.plugin_dir(id);
        if dir.exists() {
            std::fs::remove_dir_all(&dir).map_err(io(&dir))?;
        }
        Ok(())
    }

    /// The entry module's source, for an enabled plugin.
    pub fn plugin_source(&self, id: &str) -> Result<String> {
        let p = self
            .plugins()?
            .into_iter()
            .find(|p| p.manifest.id == id && p.enabled)
            .ok_or_else(|| {
                ServiceError::Invalid(format!("plugin {id} is not installed or not enabled"))
            })?;
        let path = Path::new(&p.path).join(&p.manifest.entry);
        std::fs::read_to_string(&path).map_err(io(&path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plugin_folder(dir: &Path, manifest: serde_json::Value) -> PathBuf {
        let folder = dir.join("src-plugin");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("manifest.json"), manifest.to_string()).unwrap();
        std::fs::write(folder.join("index.js"), "export default {};").unwrap();
        folder
    }

    #[test]
    fn installs_enables_and_uninstalls() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(&dir.path().join("lib")).unwrap();
        let folder = plugin_folder(
            dir.path(),
            serde_json::json!({"id": "me.hrv-trend", "name": "HR drift by week", "version": "0.1.0", "apiVersion": 1,
                "scope": "overview", "entry": "index.js", "requests": ["metric-series"]}),
        );
        let p = lib.install_plugin(&folder).unwrap();
        assert!(Path::new(&p.path).join("index.js").exists());
        assert_eq!(
            lib.plugin_source("me.hrv-trend").unwrap(),
            "export default {};"
        );
        lib.set_plugin_enabled("me.hrv-trend", false).unwrap();
        assert!(lib.plugin_source("me.hrv-trend").is_err());
        lib.uninstall_plugin("me.hrv-trend").unwrap();
        assert!(lib.plugins().unwrap().is_empty());
        assert!(!Path::new(&p.path).exists());
    }

    #[test]
    fn example_plugins_are_valid() {
        let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plugins");
        let folders: Vec<PathBuf> = std::fs::read_dir(&examples)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        assert!(folders.len() >= 2);
        for folder in folders {
            let text = std::fs::read_to_string(folder.join("manifest.json")).unwrap();
            let m: PluginManifest = serde_json::from_str(&text).unwrap();
            validate_manifest(&m, &folder).unwrap_or_else(|e| panic!("{folder:?}: {e}"));
        }
    }

    #[test]
    fn rejects_bad_manifests() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(&dir.path().join("lib")).unwrap();
        for bad in [
            serde_json::json!({"id": "Bad Id", "name": "x", "version": "1", "apiVersion": 1, "scope": "both", "entry": "index.js"}),
            serde_json::json!({"id": "a.b", "name": "x", "version": "1", "apiVersion": 2, "scope": "both", "entry": "index.js"}),
            serde_json::json!({"id": "a.b", "name": "x", "version": "1", "apiVersion": 1, "scope": "both", "entry": "../x.js"}),
            serde_json::json!({"id": "a.b", "name": "x", "version": "1", "apiVersion": 1, "scope": "both", "entry": "index.js", "requests": ["sql"]}),
        ] {
            let folder = plugin_folder(dir.path(), bad.clone());
            assert!(lib.install_plugin(&folder).is_err(), "{bad}");
        }
    }
}
