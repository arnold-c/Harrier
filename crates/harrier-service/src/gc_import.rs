//! Full GoldenCheetah athlete-folder import:
//!
//! 1. Athlete preferences (name, sex, height, default weight — only filling unset fields).
//! 2. Body, HRV and nutrition measurements (`*measures.json` / `*measures.xml`).
//! 3. Dated thresholds (CP, W′, FTP, AeT, LTHR, RestHR, MaxHR, CV) and training
//!    zones (`*.zones`), carrying each range forward until the next date.
//! 4. Seasons and events (`seasons.xml`).
//! 5. Activities (`activities/*.json`), including notes, weight, RPE, validated
//!    Objective→zone, workout code, keywords, `PTEST` test intervals and
//!    GoldenCheetah's extra series.
//! 6. Metric & bounds recomputation using the imported historical profile.
//! 7. Segments (`routes.xml`), imported as unconfirmed suggestions with sport
//!    inferred from matching activities and initial efforts populated.

use std::path::Path;

use harrier_core::geo::haversine_m;
use harrier_import::gc_athlete::{self, GcAthleteImport};
use harrier_store::profile::{self as profile_repo, Upsert};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{DuplicatePolicy, ImportOutcome, ImportReport, Library, Result};

/// Summary of importing a GoldenCheetah athlete folder.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct GcImportSummary {
    pub body_metrics_added: u32,
    pub body_metrics_skipped: u32,
    pub thresholds_added: u32,
    pub zone_sets_added: u32,
    pub seasons_added: u32,
    pub events_added: u32,
    pub activities_imported: u32,
    pub activities_staged_duplicates: u32,
    /// Matched library activities within the tolerances: folded into them
    /// and put in the ignore list.
    pub activities_matched: u32,
    pub activities_skipped: u32,
    pub activities_failed: u32,
    pub segments_added: u32,
    pub segments_skipped: u32,
    pub segment_efforts_matched: u32,
    pub warnings: Vec<String>,
}

impl Library {
    /// Imports an entire GoldenCheetah athlete folder (config + activities +
    /// segments) in dependency order. Safe to re-run: existing records are
    /// skipped rather than duplicated.
    pub fn import_gc_athlete(
        &self,
        athlete_dir: &Path,
        policy: DuplicatePolicy,
        progress: &mut dyn FnMut(&str, usize, usize),
    ) -> Result<(GcImportSummary, Vec<ImportReport>)> {
        progress("Reading GoldenCheetah config", 0, 1);
        let parsed = gc_athlete::read_athlete_dir(athlete_dir)?;
        let mut summary = GcImportSummary {
            warnings: parsed.warnings.clone(),
            ..Default::default()
        };

        // 1. Athlete settings (fill unset fields only)
        self.apply_gc_profile_hints(&parsed)?;

        // 2. Body, HRV and nutrition measurements
        let earliest_weight = parsed
            .body_metrics
            .iter()
            .filter(|m| m.kind == "weight")
            .map(|m| m.date)
            .min();
        if !parsed.body_metrics.is_empty() {
            let conn = self.conn();
            let tx = conn.unchecked_transaction()?;
            for m in &parsed.body_metrics {
                match profile_repo::upsert_body_metric(&tx, self.athlete(), m, false)? {
                    Upsert::Added(_) => summary.body_metrics_added += 1,
                    Upsert::Skipped(_) | Upsert::Overwritten(_) => {
                        summary.body_metrics_skipped += 1
                    }
                }
            }
            tx.commit()?;
        }

        // 3. Thresholds & zone sets (deduplicated against existing entries)
        let mut earliest_profile = earliest_weight;
        let existing_thresholds = self.thresholds()?;
        for t in &parsed.thresholds {
            let exists = existing_thresholds.iter().any(|e| {
                e.sport == t.sport
                    && e.sub_sport == t.sub_sport
                    && e.kind == t.kind
                    && e.valid_from == t.valid_from
            });
            if !exists {
                profile_repo::upsert_threshold(&self.conn(), self.athlete(), t)?;
                summary.thresholds_added += 1;
                earliest_profile =
                    Some(earliest_profile.map_or(t.valid_from, |d| d.min(t.valid_from)));
            }
        }

        let existing_zones = self.zone_sets()?;
        for z in &parsed.zone_sets {
            let exists = existing_zones.iter().any(|e| {
                e.sport == z.sport
                    && e.sub_sport == z.sub_sport
                    && e.kind == z.kind
                    && e.valid_from == z.valid_from
            });
            if !exists {
                profile_repo::upsert_zone_set(&self.conn(), self.athlete(), z)?;
                summary.zone_sets_added += 1;
                earliest_profile =
                    Some(earliest_profile.map_or(z.valid_from, |d| d.min(z.valid_from)));
            }
        }
        if earliest_profile.is_some() {
            self.profile_changed(earliest_profile)?;
        }

        // 4. Seasons & events
        let existing_seasons = self.seasons()?;
        for s in &parsed.seasons {
            let exists = existing_seasons.iter().any(|e| {
                e.name.eq_ignore_ascii_case(&s.name)
                    && e.start_date == s.start_date
                    && e.end_date == s.end_date
            });
            if !exists {
                self.upsert_season(s)?;
                summary.seasons_added += 1;
            }
        }
        let existing_events = self.events(None, None)?;
        for ev in &parsed.events {
            let exists = existing_events
                .iter()
                .any(|e| e.date == ev.date && e.name.eq_ignore_ascii_case(&ev.name));
            if !exists {
                self.upsert_event(ev)?;
                summary.events_added += 1;
            }
        }
        progress("Reading GoldenCheetah config", 1, 1);

        // 5. Activities
        let total_files = parsed.activity_files.len();
        if total_files > 0 {
            progress("Importing activities", 0, total_files);
        }
        let mut reports = Vec::new();
        for (i, file) in parsed.activity_files.iter().enumerate() {
            let file_reports = self.import_gc_activity_file(file, policy);
            for r in &file_reports {
                match r.outcome {
                    ImportOutcome::Imported { .. }
                    | ImportOutcome::Replaced { .. }
                    | ImportOutcome::Merged { .. } => summary.activities_imported += 1,
                    ImportOutcome::Staged { .. } => summary.activities_staged_duplicates += 1,
                    ImportOutcome::Matched { .. } => summary.activities_matched += 1,
                    ImportOutcome::Failed { .. } => summary.activities_failed += 1,
                    _ => summary.activities_skipped += 1,
                }
            }
            reports.extend(file_reports);
            progress("Importing activities", i + 1, total_files);
        }

        // 6. Compute metrics & activity bounding boxes using imported thresholds/zones/weights
        progress("Computing metrics", 0, 0);
        self.recompute_stale(&mut |d, t| progress("Computing metrics", d, t))?;

        // 7. Import segments from routes.xml as unconfirmed suggestions with inferred sport
        let existing_segments = self.segments()?;
        let total_routes = parsed.routes.len();
        if total_routes > 0 {
            progress("Importing segments", 0, total_routes);
        }
        for (i, route) in parsed.routes.iter().enumerate() {
            let Some(&(first_lat, first_lon)) = route.points.first() else {
                continue;
            };
            let Some(&(last_lat, last_lon)) = route.points.last() else {
                continue;
            };
            let duplicate = existing_segments.iter().any(|s| {
                s.name.eq_ignore_ascii_case(&route.name)
                    && haversine_m(
                        s.geometry.start_gate.lat,
                        s.geometry.start_gate.lon,
                        first_lat,
                        first_lon,
                    ) < 50.0
                    && haversine_m(
                        s.geometry.end_gate.lat,
                        s.geometry.end_gate.lon,
                        last_lat,
                        last_lon,
                    ) < 50.0
            });
            if duplicate {
                summary.segments_skipped += 1;
            } else {
                match self.import_segment_polyline(&route.name, &route.points) {
                    Ok(info) => {
                        summary.segments_added += 1;
                        summary.segment_efforts_matched += info.effort_count;
                    }
                    Err(e) => summary
                        .warnings
                        .push(format!("segment {:?}: {e}", route.name)),
                }
            }
            progress("Importing segments", i + 1, total_routes);
        }

        progress("Finalising import", 0, 0);
        self.write_stream_catalog()?;
        progress("Finalising import", 1, 1);
        Ok((summary, reports))
    }

    fn apply_gc_profile_hints(&self, parsed: &GcAthleteImport) -> Result<()> {
        let h = &parsed.profile;
        let mut a = self.athlete_settings()?;
        let mut changed = false;
        if let Some(name) = &h.name
            && (a.name.trim().is_empty() || a.name == "Me" || a.name == "Athlete")
        {
            a.name = name.clone();
            changed = true;
        }
        if a.sex.is_none() && h.sex.is_some() {
            a.sex = h.sex.clone();
            changed = true;
        }
        if a.height_cm.is_none() && h.height_cm.is_some() {
            a.height_cm = h.height_cm;
            changed = true;
        }
        if a.default_weight_kg.is_none() && h.default_weight_kg.is_some() {
            a.default_weight_kg = h.default_weight_kg;
            changed = true;
        }
        if changed {
            self.update_athlete_settings(&a)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;
    use harrier_core::{Sport, ThresholdKind, ZoneBound, ZoneKind};
    use harrier_store::activities::ActivityFilter;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn imports_full_gc_athlete_folder_and_is_idempotent() {
        let gc_dir = tempfile::tempdir().unwrap();
        let config = gc_dir.path().join("config");
        let acts = gc_dir.path().join("activities");
        std::fs::create_dir_all(&config).unwrap();
        std::fs::create_dir_all(&acts).unwrap();

        std::fs::write(
            config.join("athlete-preferences.ini"),
            "[General]\nnickname=Athlete\nheight=1.80\nweight=72.0\nsex=0\n[cp]\nuseforftp=0\n",
        )
        .unwrap();
        std::fs::write(
            config.join("bodymeasures.json"),
            r#"{"measures":[{"weightkg":70.0,"fatkg":0,"fatpercent":20.0,"when":1481500800}]}"#,
        )
        .unwrap();
        std::fs::write(
            config.join("hrvmeasures.json"),
            r#"{"measures":[{"rmssd":50.0,"hr":60.0,"when":1667483100}]}"#,
        )
        .unwrap();
        std::fs::write(
            config.join("nutritionmeasures.json"),
            r#"{"measures":[{"energy":3200,"cho":250,"pro":180,"fat":110,"when":1481500800}]}"#,
        )
        .unwrap();
        std::fs::write(
            config.join("power.zones"),
            "DEFAULTS:\nZ1,Active Recovery,0%\nZ2,Endurance,55%\nZ3,Tempo,75%\n\n2018/05/01: CP=345\nAeT=293\nFTP=300\nW'=21000\n2020/09/01: CP=271\nW'=11720\n",
        )
        .unwrap();
        std::fs::write(
            config.join("run-hr.zones"),
            "DEFAULTS:\nZ1,Active Recovery,0%,0.9\nZ2,Endurance,68%,1.1\n\n1900/01/01: LT=182, RestHr=55, MaxHr=197, AeT=164\n2023/08/15: LT=180, RestHr=55, MaxHr=198, AeT=155\nZ1,Active Recovery,0,0.9\nZ2,Endurance,122,1.1\n",
        )
        .unwrap();
        std::fs::write(
            config.join("seasons.xml"),
            "<seasons><season><name>2024</name><type>0</type><startdate>2024-01-01</startdate><enddate>2024-12-31</enddate></season></seasons>",
        )
        .unwrap();

        // Build a synthetic GPS track moving east along lat=47.0 from lon=8.0
        let mut samples = Vec::new();
        let mut route_pts = String::new();
        for s in 0..120 {
            let lon = 8.0 + (s as f64) * 0.00012;
            samples.push(format!(
                r#"{{"SECS":{s},"KM":{:.5},"KPH":32.4,"WATTS":280,"HR":155,"ALT":{:.1},"LAT":47.0,"LON":{lon:.6}}}"#,
                (s as f64) * 0.009,
                100.0 + (s as f64) * 0.2
            ));
            if (20..=80).contains(&s) {
                route_pts.push_str(&format!(
                    "<point><lat>47.0</lat><lon>{lon:.6}</lon></point>"
                ));
            }
        }
        std::fs::write(
            config.join("routes.xml"),
            format!("<routes><route><name>East Climb</name><id>{{1}}</id><points>{route_pts}</points></route></routes>"),
        )
        .unwrap();
        std::fs::write(
            acts.join("2024_06_01_08_00_00.json"),
            format!(
                r#"{{"RIDE":{{"STARTTIME":"2024/06/01 08:00:00 UTC ","DEVICETYPE":"Garmin","TAGS":{{"Sport":"Bike","Workout Title":"Threshold Ride","Workout Code":"2x20m","Objective":"Z4 Threshold","Keywords":"Hills, FTP","Notes":"Felt strong","RPE":"8","Weight":"78.5"}},"INTERVALS":[{{"NAME":"Test","START":10,"STOP":70,"PTEST":"true"}}],"SAMPLES":[{}]}}}}"#,
                samples.join(",")
            ),
        )
        .unwrap();

        let lib_dir = tempfile::tempdir().unwrap();
        let lib = Library::open(lib_dir.path()).unwrap();
        let (summary, _) = lib
            .import_gc_athlete(gc_dir.path(), DuplicatePolicy::Skip, &mut |_, _, _| {})
            .unwrap();

        assert_eq!(summary.body_metrics_added, 8);
        assert_eq!(summary.activities_imported, 1);
        assert_eq!(summary.seasons_added, 1);
        assert_eq!(summary.segments_added, 1);
        assert_eq!(summary.segment_efforts_matched, 1);
        assert!(summary.warnings.is_empty(), "{:?}", summary.warnings);

        // Profile hints applied
        let athlete = lib.athlete_settings().unwrap();
        assert_eq!(athlete.name, "Athlete");
        assert_eq!(athlete.sex.as_deref(), Some("male"));
        assert!((athlete.height_cm.unwrap() - 180.0).abs() < 1e-6);
        assert_eq!(athlete.default_weight_kg, Some(72.0));

        // Dated thresholds & zones
        let profile = lib.profile().unwrap();
        assert_eq!(
            profile.threshold_value(ThresholdKind::Cp, Sport::Bike, None, d(2019, 1, 1)),
            Some(345.0)
        );
        assert_eq!(
            profile.threshold_value(ThresholdKind::Cp, Sport::Bike, None, d(2021, 1, 1)),
            Some(271.0)
        );
        let run_hr_zones = profile
            .zones(ZoneKind::Hr, Sport::Run, None, d(2024, 1, 1))
            .unwrap();
        assert_eq!(run_hr_zones.bounds[1], ZoneBound::Fixed { value: 122.0 });

        // Activity metadata + PTEST test interval
        let listed = lib.list_activities(&ActivityFilter::default()).unwrap();
        assert_eq!(listed.len(), 1);
        let a = &listed[0];
        assert_eq!(a.fields.weight_kg, Some(78.5));
        assert_eq!(a.fields.workout_zone, Some(4));
        assert_eq!(a.fields.workout_code.as_deref(), Some("2x20m"));
        assert_eq!(a.fields.keywords, vec!["Hills", "FTP"]);
        assert_eq!(a.fields.notes_md, "Felt strong");
        assert_eq!(a.fields.rpe, Some(8.0));
        assert!(a.fields.is_test);
        assert_eq!(lib.test_intervals(a.id).unwrap().len(), 1);

        // Segment is unconfirmed, inferred as Bike, and shows up in filter & activity efforts
        let segs = lib.segments().unwrap();
        assert_eq!(segs.len(), 1);
        assert_eq!(segs[0].sport, Sport::Bike);
        assert!(!segs[0].confirmed);
        assert_eq!(segs[0].effort_count, 1);
        assert!(segs[0].gain_m > 5.0, "gain estimated from matched ride");
        assert_eq!(lib.unconfirmed_segment_activities().unwrap(), vec![a.id]);
        let filtered = lib
            .list_activities(&ActivityFilter {
                unconfirmed_segments_only: true,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(filtered.len(), 1);
        let efforts = lib.activity_segment_efforts(a.id).unwrap();
        assert_eq!(efforts.len(), 1);
        assert!(!efforts[0].segment_confirmed);

        // Confirming clears the unconfirmed filter
        let confirmed = lib.confirm_segment(segs[0].id, Some(Sport::Bike)).unwrap();
        assert!(confirmed.confirmed);
        assert!(lib.unconfirmed_segment_activities().unwrap().is_empty());

        // Re-importing the same folder is idempotent
        let (again, _) = lib
            .import_gc_athlete(gc_dir.path(), DuplicatePolicy::Skip, &mut |_, _, _| {})
            .unwrap();
        assert_eq!(again.activities_imported, 0);
        assert_eq!(again.body_metrics_added, 0);
        assert_eq!(again.thresholds_added, 0);
        assert_eq!(again.zone_sets_added, 0);
        assert_eq!(again.seasons_added, 0);
        assert_eq!(again.segments_added, 0);
    }

    #[test]
    fn a_stacked_gc_export_brings_its_test_interval_and_extra_series() {
        let gc_dir = tempfile::tempdir().unwrap();
        let acts = gc_dir.path().join("activities");
        std::fs::create_dir_all(&acts).unwrap();
        let samples = (0..120)
            .map(|s| {
                format!(
                    r#"{{"SECS":{s},"KM":{:.5},"KPH":30.0,"WATTS":{},"HR":{}}}"#,
                    s as f64 * 0.0083,
                    240 + (s * 7) % 30,
                    130 + s % 25
                )
            })
            .collect::<Vec<_>>()
            .join(",");
        let device_file = gc_dir.path().join("device.json");
        std::fs::write(
            &device_file,
            format!(
                r#"{{"RIDE":{{"STARTTIME":"2024/07/10 08:00:00 UTC ","TAGS":{{"Sport":"Bike"}},"SAMPLES":[{samples}]}}}}"#
            ),
        )
        .unwrap();
        let form_power = (0..120)
            .map(|s| format!(r#"{{"SECS":{s},"KM":0,"VALUE":{}}}"#, 60 + s % 5))
            .collect::<Vec<_>>()
            .join(",");
        std::fs::write(
            acts.join("2024_07_10_08_00_00.json"),
            format!(
                r#"{{"RIDE":{{"STARTTIME":"2024/07/10 08:00:00 UTC ","TAGS":{{"Sport":"Bike"}},"INTERVALS":[{{"NAME":"1 min test","START":30,"STOP":90,"PTEST":"true"}}],"SAMPLES":[{samples}],"XDATA":[{{"NAME":"DEVELOPER","VALUE":"Form Power","UNIT":"Watts","SAMPLES":[{form_power}]}}]}}}}"#
            ),
        )
        .unwrap();

        let lib_dir = tempfile::tempdir().unwrap();
        let lib = Library::open(lib_dir.path()).unwrap();
        let first = lib.import_file(&device_file, DuplicatePolicy::Ask);
        assert!(
            matches!(first[0].outcome, ImportOutcome::Imported { .. }),
            "{first:?}"
        );
        let (summary, _) = lib
            .import_gc_athlete(gc_dir.path(), DuplicatePolicy::Ask, &mut |_, _, _| {})
            .unwrap();
        assert_eq!(summary.activities_matched, 1, "{summary:?}");

        let listed = lib.list_activities(&ActivityFilter::default()).unwrap();
        assert_eq!(listed.len(), 1);
        let a = &listed[0];
        assert!(a.fields.is_test);
        let tests = lib.test_intervals(a.id).unwrap();
        assert_eq!(tests.len(), 1);
        assert_eq!((tests[0].start_s, tests[0].end_s), (30.0, 90.0));
        let streams = lib.stored_streams(a.id).unwrap();
        let form = streams.field("Form Power").expect("the XDATA series");
        assert_eq!(form.unit, "Watts");
    }

    #[test]
    fn imports_real_athlete_gc_folder_when_present() {
        harrier_fixtures::require!("GC/Athlete");
        let gc_dir = harrier_fixtures::path("GC/Athlete");
        let lib_dir = tempfile::tempdir().unwrap();
        let lib = Library::open(lib_dir.path()).unwrap();
        let (summary, _) = lib
            .import_gc_athlete(&gc_dir, DuplicatePolicy::Skip, &mut |_, _, _| {})
            .unwrap();
        assert!(
            summary.warnings.is_empty(),
            "warnings: {:?}",
            summary.warnings
        );
        assert_eq!(summary.activities_imported, 3);
        assert_eq!(summary.seasons_added, 12);
        assert_eq!(summary.segments_added, 5);
        assert!(summary.body_metrics_added >= 4 + 32 + 8); // body + hrv + nutrition
        assert!(summary.thresholds_added >= 40);
        assert!(summary.zone_sets_added >= 9);

        // Check the profile hints arrive without pinning the real values.
        let athlete = lib.athlete_settings().unwrap();
        assert!(!athlete.name.is_empty());
        assert!(athlete.height_cm.is_some());
        assert!(athlete.default_weight_kg.is_some());

        // Check per-activity weights from the athlete's 3 JSON files
        let acts = lib.list_activities(&ActivityFilter::default()).unwrap();
        assert_eq!(acts.len(), 3);
        assert!(acts.iter().all(|a| a.fields.weight_kg.is_some()));
        // All 5 routes.xml segments imported as unconfirmed
        let segs = lib.segments().unwrap();
        assert_eq!(segs.len(), 5);
        assert!(segs.iter().all(|s| !s.confirmed));
    }

    #[test]
    fn duplicate_gc_merge_prefers_existing_edits_flags_conflicts_and_discards_duplicate() {
        use crate::merge::{MergeField, MergeFieldChoice, MergeMode};
        use harrier_store::activities::ActivityPatch;

        let gc_dir = tempfile::tempdir().unwrap();
        let acts = gc_dir.path().join("activities");
        std::fs::create_dir_all(&acts).unwrap();

        let make_samples = |hr_offset: i32| {
            (0..90)
                .map(|s| {
                    let hr = 130 + (s % 25) + hr_offset;
                    format!(
                        r#"{{"SECS":{s},"KM":{:.5},"KPH":30.0,"WATTS":250,"HR":{hr}}}"#,
                        s as f64 * 0.0083
                    )
                })
                .collect::<Vec<_>>()
                .join(",")
        };

        // Existing activity already in library (simulating a previously imported file)
        let existing_file = gc_dir.path().join("existing.json");
        std::fs::write(
            &existing_file,
            format!(
                r#"{{"RIDE":{{"STARTTIME":"2024/07/10 08:00:00 UTC ","DEVICETYPE":"Garmin","TAGS":{{"Sport":"Bike"}},"SAMPLES":[{}]}}}}"#,
                make_samples(0)
            ),
        )
        .unwrap();

        // GC copy of the same ride with rich metadata + conflicting values
        std::fs::write(
            acts.join("2024_07_10_08_00_01.json"),
            format!(
                r#"{{"RIDE":{{"STARTTIME":"2024/07/10 08:00:01 UTC ","DEVICETYPE":"Garmin","TAGS":{{"Sport":"Bike","Workout Title":"GC Title","Notes":"GC notes","RPE":"9","Weight":"78.2","Objective":"Z4 Threshold","Workout Code":"3x15m","Keywords":"Hills, Race"}},"SAMPLES":[{}]}}}}"#,
                make_samples(0)
            ),
        )
        .unwrap();

        let lib_dir = tempfile::tempdir().unwrap();
        let lib = Library::open(lib_dir.path()).unwrap();
        let first = lib.import_file(&existing_file, DuplicatePolicy::Ask);
        let ImportOutcome::Imported { id: existing_id } = first[0].outcome else {
            panic!("{first:?}");
        };

        // User edits title, notes, and RPE on the existing activity
        let edited = lib
            .update_activity(
                existing_id,
                &ActivityPatch {
                    name: Some("My Edited Ride".into()),
                    notes_md: Some("My Harrier notes".into()),
                    rpe: Some(Some(7.0)),
                    ..Default::default()
                },
            )
            .unwrap();
        assert!(edited.fields.edited_fields.contains(&"name".to_string()));
        assert!(edited.fields.edited_fields.contains(&"notes".to_string()));
        assert!(edited.fields.edited_fields.contains(&"rpe".to_string()));

        // Import GC folder with Ask -> duplicate is staged for merge review
        let (summary, _) = lib
            .import_gc_athlete(gc_dir.path(), DuplicatePolicy::Ask, &mut |_, _, _| {})
            .unwrap();
        assert_eq!(summary.activities_imported, 0);
        assert_eq!(summary.activities_staged_duplicates, 1);

        let staged = lib.staged().unwrap();
        assert_eq!(staged.len(), 1);
        let staged_id = staged[0].activity.id;
        assert_eq!(
            staged[0].likely_duplicate.as_ref().map(|a| a.id),
            Some(existing_id)
        );

        // Suggest merge: existing user edits take precedence and conflicts are flagged
        let setup = lib
            .suggest_merge(MergeMode::Combine, &[existing_id, staged_id])
            .unwrap();
        let field = |f: MergeField| setup.fields.iter().find(|p| p.field == f).unwrap();

        // Edited fields conflict with GC and recommend existing
        for f in [MergeField::Name, MergeField::Notes, MergeField::Rpe] {
            let p = field(f);
            assert!(p.conflict, "{f:?} should be flagged as conflict");
            assert!(p.values[0].edited, "{f:?} should show existing as edited");
            assert_eq!(
                p.recommended,
                MergeFieldChoice::Part {
                    activity: existing_id
                }
            );
        }
        // Unedited empty fields are filled cleanly from GC with no conflict
        for f in [
            MergeField::Weight,
            MergeField::WorkoutZone,
            MergeField::WorkoutCode,
            MergeField::Keywords,
        ] {
            let p = field(f);
            assert!(!p.conflict, "{f:?} should not conflict");
            assert_eq!(
                p.recommended,
                MergeFieldChoice::Part {
                    activity: staged_id
                }
            );
        }

        // User overrides Notes to Combine and RPE to GC, keeps everything else recommended
        let mut plan = setup.plan.clone();
        plan.field_choices
            .insert(MergeField::Notes, MergeFieldChoice::Combine);
        plan.field_choices.insert(
            MergeField::Rpe,
            MergeFieldChoice::Part {
                activity: staged_id,
            },
        );
        let preview_id = lib.preview_merge(&plan, None).unwrap();
        lib.commit_merge(
            preview_id,
            &[existing_id, staged_id],
            crate::merge::MergeSources::Hide,
        )
        .unwrap();

        // Only the single merged activity remains; duplicate discarded
        let all = lib.list_activities(&ActivityFilter::default()).unwrap();
        assert_eq!(all.len(), 1);
        assert!(lib.staged().unwrap().is_empty());
        let merged = &all[0].fields;
        assert_eq!(merged.name, "My Edited Ride");
        assert_eq!(merged.rpe, Some(9.0));
        assert_eq!(merged.weight_kg, Some(78.2));
        assert_eq!(merged.workout_zone, Some(4));
        assert_eq!(merged.workout_code.as_deref(), Some("3x15m"));
        assert_eq!(merged.keywords, vec!["Hills", "Race"]);
        assert!(merged.notes_md.contains("My Harrier notes"));
        assert!(merged.notes_md.contains("GC notes"));

        // Re-importing the GC folder ignores the already-merged GC file
        let (again, _) = lib
            .import_gc_athlete(gc_dir.path(), DuplicatePolicy::Ask, &mut |_, _, _| {})
            .unwrap();
        assert_eq!(again.activities_staged_duplicates, 0);
        assert_eq!(again.activities_imported, 0);
    }

    #[test]
    fn real_athlete_gc_files_fold_into_their_fit_recordings() {
        harrier_fixtures::require!("activities", "GC/Athlete");
        let fit_dir = harrier_fixtures::path("activities");
        let gc_dir = harrier_fixtures::path("GC/Athlete");
        let lib_dir = tempfile::tempdir().unwrap();
        let lib = Library::open(lib_dir.path()).unwrap();
        for f in crate::import::collect_files(&[&fit_dir]).unwrap() {
            lib.import_file(&f, DuplicatePolicy::Ask);
        }
        let (summary, _) = lib
            .import_gc_athlete(&gc_dir, DuplicatePolicy::Ask, &mut |_, _, _| {})
            .unwrap();
        assert_eq!(summary.activities_matched, 3, "{summary:?}");
        let listed = lib.list_activities(&ActivityFilter::default()).unwrap();
        assert_eq!(listed.len(), 3);
        // GoldenCheetah keeps the device's data, so the streams agree, even
        // for the rides whose start slipped by a time zone; its weight is
        // kept on the FIT activity, and the wrist heart rate it names where
        // the FIT reader cannot. Its other series are the FIT reader's own.
        let mut added = Vec::new();
        for a in &listed {
            let v = lib.merge_verdict(a.id).unwrap().expect("stacked");
            assert_eq!(v.measured.offset_s, 0, "{v:?}");
            assert!(!v.measured.streams.is_empty(), "{v:?}");
            assert!(v.measured.worst_pct().unwrap() < 0.5, "{v:?}");
            added.push(v.added);
        }
        added.sort();
        assert_eq!(
            added,
            [vec!["weight"], vec!["weight"], vec!["wrist_hr", "weight"]]
        );
    }

    #[test]
    fn real_athlete_fit_then_gc_import_detects_all_three_duplicates_and_aligns() {
        use crate::merge::{MergeField, MergeFieldChoice, MergeMode};
        use harrier_store::activities::ActivityPatch;

        harrier_fixtures::require!("activities", "GC/Athlete");
        let fit_dir = harrier_fixtures::path("activities");
        let gc_dir = harrier_fixtures::path("GC/Athlete");

        let lib_dir = tempfile::tempdir().unwrap();
        let lib = Library::open(lib_dir.path()).unwrap();

        // 1. Import the athlete's 3 real FIT files first
        let files = crate::import::collect_files(&[&fit_dir]).unwrap();
        for f in &files {
            let reps = lib.import_file(f, DuplicatePolicy::Ask);
            assert!(
                reps.iter()
                    .any(|r| matches!(r.outcome, ImportOutcome::Imported { .. })),
                "failed to import {}: {reps:?}",
                f.display()
            );
        }
        lib.recompute_stale(&mut |_, _| {}).unwrap();
        let fits = lib.list_activities(&ActivityFilter::default()).unwrap();
        assert_eq!(fits.len(), 3);

        // Edit notes on the bike ride so we verify edit precedence on real data
        let bike = fits.iter().find(|a| a.fields.sport == Sport::Bike).unwrap();
        lib.update_activity(
            bike.id,
            &ActivityPatch {
                notes_md: Some("Edited on FIT ride".into()),
                ..Default::default()
            },
        )
        .unwrap();

        // 2. Import GC athlete folder with Ask, folding nothing in -> all 3
        // GC JSONs detected as duplicates!
        lib.set_match_options(&crate::matching::MatchOptions {
            auto: false,
            ..Default::default()
        })
        .unwrap();
        let (summary, _) = lib
            .import_gc_athlete(&gc_dir, DuplicatePolicy::Ask, &mut |_, _, _| {})
            .unwrap();
        assert_eq!(summary.activities_imported, 0);
        assert_eq!(summary.activities_staged_duplicates, 3);

        let staged = lib.staged().unwrap();
        assert_eq!(staged.len(), 3);
        for s in &staged {
            let dup = s
                .likely_duplicate
                .as_ref()
                .expect("every GC file should match its FIT counterpart");
            let setup = lib
                .suggest_merge(MergeMode::Combine, &[dup.id, s.activity.id])
                .unwrap();
            // Even for the 6-hour-shifted travel rides, streams align tightly (not 6h stretched)
            let merged_len = setup
                .plan
                .parts
                .iter()
                .zip(&setup.lengths)
                .map(|(p, l)| p.offset_s + l)
                .max()
                .unwrap_or(0);
            assert!(
                merged_len < setup.lengths[0] + 600,
                "merged length {merged_len} too long vs FIT {}",
                setup.lengths[0]
            );
            // Weight from GC fills in automatically (FIT has none)
            let weight_prop = setup
                .fields
                .iter()
                .find(|p| p.field == MergeField::Weight)
                .unwrap();
            assert_eq!(
                weight_prop.recommended,
                MergeFieldChoice::Part {
                    activity: s.activity.id
                }
            );
            // FIT streams win over GC JSON streams
            if let Some(&hr_src) = setup.plan.sources.get("hr") {
                assert_eq!(hr_src, dup.id, "FIT HR stream should be preferred");
            }
            if dup.id == bike.id {
                let notes_prop = setup
                    .fields
                    .iter()
                    .find(|p| p.field == MergeField::Notes)
                    .unwrap();
                assert_eq!(
                    notes_prop.recommended,
                    MergeFieldChoice::Part { activity: bike.id }
                );
            }
        }
    }
}
