//! SQLite storage, migrations, repositories and the stream codec for Harrier.
//!
//! Repository functions take a `&Connection`, so they work the same inside a
//! transaction (`Transaction` derefs to `Connection`) and outside one.

pub mod activities;
pub mod athletes;
pub mod bike_link;
pub mod calendar;
pub mod codec;
pub mod cp;
pub mod edits;
pub mod equipment;
pub mod groups;
pub mod imports;
pub mod merges;
pub mod metrics;
mod migrations;
pub mod planned;
pub mod planner;
pub mod plans;
pub mod profile;
pub mod recordings;
pub mod remote;
pub mod segments;
pub mod streams;
pub mod strength;
pub mod swims;
pub mod workouts;

use std::path::Path;

pub use rusqlite::{self, Connection, Transaction};

/// Errors from the store.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    #[error("migration failed: {0}")]
    Migration(#[from] rusqlite_migration::Error),
    #[error("stream codec: {0}")]
    Codec(String),
    #[error(transparent)]
    Enum(#[from] harrier_core::ParseEnumError),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("{0} not found")]
    NotFound(String),
    #[error("{0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, StoreError>;

/// The id of the athlete created by the first migration.
pub const DEFAULT_ATHLETE: harrier_core::AthleteId = 1;

/// Opens (creating if needed) the database at `path` and migrates it.
pub fn open(path: &Path) -> Result<Connection> {
    let mut conn = Connection::open(path)?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    prepare(&mut conn)?;
    Ok(conn)
}

/// Opens a migrated in-memory database, for tests and tools.
pub fn open_in_memory() -> Result<Connection> {
    let mut conn = Connection::open_in_memory()?;
    prepare(&mut conn)?;
    Ok(conn)
}

fn prepare(conn: &mut Connection) -> Result<()> {
    conn.pragma_update(None, "foreign_keys", "ON")?;
    migrations::migrations().to_latest(conn)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn migrations_are_valid() {
        assert!(super::migrations::migrations().validate().is_ok());
    }

    #[test]
    fn opens_file_database_twice() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("h.db");
        drop(super::open(&path).unwrap());
        super::open(&path).unwrap();
    }
}
