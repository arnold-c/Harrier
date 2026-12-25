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
        M::up(include_str!("migrations/034_opengym_exercise_names.sql")),
        M::up(include_str!("migrations/035_activity_groups.sql")),
        M::up(include_str!("migrations/036_activity_parts.sql")),
        M::up(include_str!("migrations/037_custom_sports.sql")),
        M::up(include_str!("migrations/038_remote_activities.sql")),
        M::up(include_str!("migrations/039_bikes.sql")),
        M::up(include_str!("migrations/040_merge_records.sql")),
        M::up(include_str!("migrations/041_merge_verdict.sql")),
        M::up(include_str!("migrations/042_ignored_activity.sql")),
        M::up(include_str!("migrations/043_decided_pairs.sql")),
        M::up(include_str!("migrations/044_activity_recordings.sql")),
        M::up(include_str!("migrations/045_ignored_recordings.sql")),
        M::up(include_str!("migrations/046_stream_edits.sql")),
        M::up(include_str!("migrations/047_pool_swims.sql")),
        M::up(include_str!("migrations/048_bike_link_review.sql")),
        M::up(include_str!("migrations/049_equipment.sql")),
        M::up(include_str!("migrations/050_equipment_slots.sql")),
        M::up(include_str!("migrations/051_athletes.sql")),
        M::up(include_str!("migrations/052_athlete_settings.sql")),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    #[test]
    fn bikes_become_equipment_in_activities_bike_slots() {
        let mut conn = Connection::open_in_memory().unwrap();
        let m = migrations();
        m.to_version(&mut conn, 48).unwrap();
        conn.execute_batch("PRAGMA foreign_keys = OFF").unwrap();
        let start = "2026-01-01T00:00:00Z".parse().unwrap();
        let ride = |hash: &str| {
            let mut a = crate::activities::tests::sample(start, harrier_core::Sport::Bike);
            a.file_hash = Some(hash.into());
            crate::activities::insert(&conn, &a).unwrap()
        };
        let (ridden, plain) = (ride("a"), ride("b"));
        conn.execute(
            "INSERT INTO bike (athlete_id, link_id, name, created_at, updated_at)
             VALUES (1, 'l', 'Druid', 0, 0)",
            [],
        )
        .unwrap();
        conn.execute(
            "UPDATE activity SET bike_id = 1, bike_set_at = 5, bike_set_by = 'rule' WHERE id = ?1",
            [ridden],
        )
        .unwrap();
        m.to_latest(&mut conn).unwrap();
        assert!(crate::equipment::get(&conn, 1).unwrap().is_bike());
        let slot = crate::equipment::bike_slot(&conn, ridden).unwrap();
        assert_eq!(slot.equipment_id, Some(1));
        assert_eq!(slot.set_by, Some(harrier_core::EquipmentSetBy::Rule));
        assert_eq!(slot.set_at.map(|t| t.timestamp()), Some(5));
        assert_eq!(
            crate::equipment::bike_slot(&conn, plain).unwrap().set_at,
            None
        );
        let left: Option<i64> = conn
            .query_row(
                "SELECT bike_id FROM activity WHERE id = ?1",
                [ridden],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(left, None, "the old column is cleared");
    }

    #[test]
    fn integration_settings_become_the_athletes() {
        let mut conn = Connection::open_in_memory().unwrap();
        let m = migrations();
        m.to_version(&mut conn, 51).unwrap();
        for (key, value) in [
            ("garmin", r#"{"enabled":true}"#),
            ("week_start", r#""sun""#),
        ] {
            conn.execute(
                "INSERT INTO setting (key, value_json) VALUES (?1, ?2)",
                [key, value],
            )
            .unwrap();
        }
        m.to_latest(&mut conn).unwrap();
        let athletes: Vec<(i64, String)> = conn
            .prepare("SELECT athlete_id, key FROM athlete_setting")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(athletes, [(1, "garmin".to_string())]);
        let shared: Vec<String> = conn
            .prepare("SELECT key FROM setting")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(shared, ["week_start"]);
    }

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
    fn opengym_lifts_join_the_built_in_ones() {
        let mut conn = Connection::open_in_memory().unwrap();
        let m = migrations();
        m.to_version(&mut conn, 33).unwrap();
        // Sets imported before, under openGym's name (with no activity row
        // behind them).
        conn.execute_batch("PRAGMA foreign_keys = OFF").unwrap();
        let id = crate::strength::resolve_exercise(&conn, "Barbell Full Squat").unwrap();
        conn.execute(
            "INSERT INTO strength_set (activity_id, exercise_id, set_idx, reps, load_kg, rir)
             VALUES (1, ?1, 0, 8, 61.2, 4)",
            [id],
        )
        .unwrap();
        m.to_latest(&mut conn).unwrap();
        let key: String = conn
            .query_row(
                "SELECT e.key FROM strength_set s JOIN exercise e ON e.id = s.exercise_id",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(key, "back-squat");
        let gone: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM exercise WHERE key = 'barbell-full-squat'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(gone, 0);
        // And new imports under those names land on the built-in lifts.
        let squat = crate::strength::resolve_exercise(&conn, "Barbell Full Squat").unwrap();
        let back: i64 = conn
            .query_row(
                "SELECT id FROM exercise WHERE key = 'back-squat'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(squat, back);
        let press =
            crate::strength::resolve_exercise(&conn, "Barbell Standing Military Press").unwrap();
        let ohp: i64 = conn
            .query_row(
                "SELECT id FROM exercise WHERE key = 'overhead-press'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(press, ohp);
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
