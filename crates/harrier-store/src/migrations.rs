use rusqlite_migration::{M, Migrations};

/// Every schema change, in order. Never edit a migration once released; add a
/// new one.
pub fn migrations() -> Migrations<'static> {
    Migrations::new(vec![
        M::up(include_str!("migrations/001_activities.sql")),
        M::up(include_str!("migrations/002_profile.sql")),
        M::up(include_str!("migrations/003_metrics.sql")),
        M::up(include_str!("migrations/004_cp.sql")),
        M::up(include_str!("migrations/005_calendar.sql")),
        M::up(include_str!("migrations/006_strength.sql")),
        M::up(include_str!("migrations/007_body_csv.sql")),
        M::up(include_str!("migrations/008_custom_metrics.sql")),
        M::up(include_str!("migrations/009_segments.sql")),
        M::up(include_str!("migrations/010_pages_plugins.sql")),
        M::up(include_str!("migrations/011_workouts_places.sql")),
        M::up(include_str!("migrations/012_stream_fields.sql")),
        M::up(include_str!("migrations/013_auto_import.sql")),
        M::up(include_str!("migrations/014_athlete_height.sql")),
        M::up(include_str!("migrations/015_activity_weight.sql")),
        M::up(include_str!("migrations/016_zone_priority.sql")),
    ])
}
