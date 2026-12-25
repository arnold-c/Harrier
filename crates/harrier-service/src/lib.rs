//! Application services shared by the Harrier CLI and desktop app.
//!
//! A [`Library`] is one data folder: the SQLite database plus the store of
//! original files. Every operation the UI or CLI performs goes through it.

pub mod athletes;
pub mod auto_import;
pub mod backup;
pub mod bike_link;
pub mod body_csv;
pub mod calendar;
pub mod chart_scripts;
pub mod checks;
pub mod compliance;
pub mod cron;
mod custom;
pub mod duplicates;
pub mod edits;
pub mod equipment;
pub mod export;
pub mod folder_roots;
pub mod food_tracker;
pub mod forecast;
pub mod garmin;
pub mod gc_import;
pub mod groups;
pub mod ics;
pub mod import;
pub mod jobs;
mod library;
pub mod load;
pub mod matching;
pub mod merge;
pub mod metrics;
pub mod one_planner;
pub mod originals;
pub mod pages;
pub mod places;
pub mod plan_import;
pub mod planned;
pub mod planner;
pub mod plans;
pub mod plugins;
pub mod processing;
mod profile;
pub mod races;
mod recordings;
mod reread;
pub mod schedule;
pub mod segments;
mod sets;
pub mod sources;
pub mod strength;
pub mod watch;
pub mod workouts;

pub use import::{DuplicatePolicy, ImportOutcome, ImportReport};
pub use library::{
    BUNDLE_ID, DATABASE_FILE, Library, adopt_file, app_dir, default_library_dir, library_override,
};
pub use recordings::IgnoreList;

/// Errors from service operations.
#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    #[error(transparent)]
    Store(#[from] harrier_store::StoreError),
    #[error(transparent)]
    Import(#[from] harrier_import::ImportError),
    #[error(transparent)]
    Model(#[from] harrier_model::ModelError),
    #[error(transparent)]
    Garmin(#[from] harrier_garmin::Error),
    #[error(transparent)]
    Sqlite(#[from] harrier_store::rusqlite::Error),
    #[error("{0}: {1}")]
    Io(String, std::io::Error),
    #[error("{0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, ServiceError>;
