//! Body-metric CSV import with saved column mappings.

use std::path::Path;

use chrono::Utc;
use harrier_import::body_csv::{self, BodyCsvMapping, CsvPreview, RowError};
use harrier_store::profile::{self as repo, Upsert};
use harrier_store::rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{Library, Result, ServiceError};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct BodyCsvPreview {
    pub preview: CsvPreview,
    /// The mapping used last time for files with these headers.
    pub saved: Option<BodyCsvMapping>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct BodyCsvResult {
    pub added: u32,
    pub skipped: u32,
    pub overwritten: u32,
    pub errors: Vec<RowError>,
}

fn read(path: &Path) -> Result<Vec<u8>> {
    std::fs::read(path).map_err(|e| ServiceError::Io(path.display().to_string(), e))
}

impl Library {
    pub fn body_csv_preview(&self, path: &Path) -> Result<BodyCsvPreview> {
        let preview = body_csv::preview(&read(path)?)?;
        let saved = self
            .conn()
            .query_row(
                "SELECT mapping_json FROM body_csv_mapping WHERE signature = ?1",
                [&preview.signature],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .and_then(|json| serde_json::from_str(&json).ok());
        Ok(BodyCsvPreview { preview, saved })
    }

    /// Imports every row; a value for a kind and date that already exists is
    /// overwritten when `overwrite`, else skipped. Saves the mapping.
    pub fn body_csv_import(
        &self,
        path: &Path,
        mapping: &BodyCsvMapping,
        overwrite: bool,
    ) -> Result<BodyCsvResult> {
        let bytes = read(path)?;
        let source = path
            .file_name()
            .map_or("csv".into(), |n| n.to_string_lossy().to_string());
        let (rows, errors) = body_csv::read(&bytes, mapping, &source)?;
        let mut result = BodyCsvResult {
            errors,
            ..Default::default()
        };
        let earliest_weight = rows
            .iter()
            .filter(|m| m.kind == "weight")
            .map(|m| m.date)
            .min();
        {
            let conn = self.conn();
            let tx = conn.unchecked_transaction()?;
            for m in &rows {
                match repo::upsert_body_metric(&tx, self.athlete(), m, overwrite)? {
                    Upsert::Added(_) => result.added += 1,
                    Upsert::Skipped(_) => result.skipped += 1,
                    Upsert::Overwritten(_) => result.overwritten += 1,
                }
            }
            let signature = body_csv::preview(&bytes)?.signature;
            tx.execute(
                "INSERT INTO body_csv_mapping (signature, mapping_json, updated_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT (signature) DO UPDATE SET mapping_json = excluded.mapping_json,
                   updated_at = excluded.updated_at",
                params![signature, serde_json::to_string(mapping).unwrap_or_default(), Utc::now().timestamp()],
            )?;
            tx.commit()?;
        }
        if earliest_weight.is_some() {
            self.profile_changed(earliest_weight)?;
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_and_remembers_the_mapping() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let path = dir.path().join("scale.csv");
        std::fs::write(
            &path,
            "Date,Weight (kg)\n2025-01-01,80\n2025-01-01,80.5\n2025-01-02,79.8\n",
        )
        .unwrap();

        let p = lib.body_csv_preview(&path).unwrap();
        assert!(p.saved.is_none());
        let r = lib.body_csv_import(&path, &p.preview.guess, false).unwrap();
        assert_eq!((r.added, r.skipped, r.overwritten), (2, 1, 0));
        assert_eq!(
            lib.body_csv_preview(&path).unwrap().saved,
            Some(p.preview.guess.clone())
        );

        let again = lib.body_csv_import(&path, &p.preview.guess, true).unwrap();
        assert_eq!((again.added, again.overwritten), (0, 3));
        assert_eq!(lib.body_metrics(&[], None, None).unwrap()[0].value, 80.5);
    }
}
