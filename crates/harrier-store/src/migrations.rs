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
        M::up(include_str!("migrations/017_zone_rules.sql")),
        M::up(include_str!("migrations/018_adaptive_planner.sql")),
        M::up(include_str!("migrations/019_cp_fit_saved.sql")),
        M::up(include_str!("migrations/020_season_sort_order.sql")),
        M::up(include_str!("migrations/021_gc_import.sql")),
        M::up(include_str!("migrations/022_activity_edits.sql")),
        M::up(include_str!(
            "migrations/023_segments_routes_and_search.sql"
        )),
        M::up(include_str!("migrations/024_import_match.sql")),
        M::up(include_str!("migrations/025_library_duplicates.sql")),
        M::up(include_str!("migrations/026_workouts.sql")),
        M::up(include_str!("migrations/027_planned_workouts.sql")),
        M::up(include_str!("migrations/028_planned_matching.sql")),
        M::up(include_str!("migrations/029_plans.sql")),
        M::up(include_str!("migrations/030_races_variants.sql")),
        M::up(include_str!("migrations/031_template_replaces.sql")),
        M::up(include_str!("migrations/032_hidden_templates.sql")),
        M::up(include_str!("migrations/033_plan_start_any_day.sql")),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    #[test]
    fn zone_percentages_become_rules_of_their_anchor() {
        let mut conn = Connection::open_in_memory().unwrap();
        let m = migrations();
        m.to_version(&mut conn, 16).unwrap();
        conn.execute(
            "INSERT INTO zone_set (athlete_id, kind, anchor, bounds_json, names_json, valid_from)
             VALUES (1, 'hr', 'lthr', '[0,81,90.5]', '[\"a\",\"b\",\"c\"]', '2025-01-01')",
            [],
        )
        .unwrap();
        m.to_latest(&mut conn).unwrap();
        let sets = crate::profile::zone_sets(&conn, 1).unwrap();
        let b = serde_json::to_value(&sets[0].bounds).unwrap();
        assert_eq!(
            b,
            serde_json::json!([
                {"percent": 0.0, "of": "lthr"},
                {"percent": 81.0, "of": "lthr"},
                {"percent": 90.5, "of": "lthr"},
            ])
        );
    }

    #[test]
    fn plans_made_before_start_on_their_mondays() {
        let mut conn = Connection::open_in_memory().unwrap();
        let m = migrations();
        m.to_version(&mut conn, 32).unwrap();
        for start in ["2026-03-02", "2026-03-04", "2026-03-08", "2026-03-09"] {
            conn.execute(
                "INSERT INTO training_plan (athlete_id, name, spec_json, start_date, created_at)
                 VALUES (1, 'p', '{}', ?1, 0)",
                [start],
            )
            .unwrap();
        }
        m.to_latest(&mut conn).unwrap();
        let mut stmt = conn
            .prepare("SELECT start_date FROM training_plan ORDER BY id")
            .unwrap();
        let starts: Vec<String> = stmt
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(
            starts,
            ["2026-03-02", "2026-03-02", "2026-03-02", "2026-03-09"]
        );
    }
}
