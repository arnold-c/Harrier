//! Every type that crosses IPC must export through tauri-specta. The Tauri
//! crate only builds on macOS, so this test repeats its TypeScript export
//! path on the same types anywhere: the reserved-name check, unified serde
//! handling, bigints as numbers, and the specta-typescript exporter.

use std::borrow::Cow;

use specta::datatype::DataType;
use specta::{Format, FormatError, Types};
use specta_typescript::Typescript;
use specta_util::Remapper;

/// Names the tauri-specta TypeScript runtime declares itself.
const RESERVED: &[&str] = &[
    "Channel",
    "__TAURI_EVENT",
    "__TAURI_INVOKE",
    "typedError",
    "makeEvent",
    "mapChannel",
    "EventEmit",
    "EventEmitTo",
    "InvokeOptions",
    "InvokeArgs",
];

/// tauri-specta's format with `disable_serde_phases`, lossless floats and
/// `dangerously_cast_bigints_to_number`, as the app configures it.
struct TauriSpecta(Remapper);

/// Floats exported as `number`, not `number | null`: values crossing IPC
/// as JSON are finite (gaps travel in the binary envelope).
fn semantic() -> specta_typescript::semantic::Configuration {
    specta_typescript::semantic::Configuration::empty().enable_lossless_floats()
}

impl Format for TauriSpecta {
    fn map_types(&'_ self, types: &Types) -> Result<Cow<'_, Types>, FormatError> {
        let t = specta_serde::Format.map_types(types)?;
        let t = semantic().apply_types(&t).into_owned();
        Ok(Cow::Owned(self.0.remap_types(t)))
    }

    fn map_type(&'_ self, types: &Types, dt: &DataType) -> Result<Cow<'_, DataType>, FormatError> {
        let d = specta_serde::Format.map_type(types, dt)?;
        Ok(Cow::Owned(self.0.remap_dt(d.into_owned())))
    }
}

fn ipc_types() -> Types {
    use harrier_core::calendar::{DayNote, Event, Season};
    use harrier_core::strength::{Exercise, StrengthSet};
    use harrier_core::{Activity, Athlete, BodyMetric, Channel, Lap, Sport, Threshold, ZoneSet};

    Types::default()
        .register::<Activity>()
        .register::<Lap>()
        .register::<Channel>()
        .register::<Sport>()
        .register::<Athlete>()
        .register::<BodyMetric>()
        .register::<Threshold>()
        .register::<ZoneSet>()
        .register::<Season>()
        .register::<Event>()
        .register::<DayNote>()
        .register::<Exercise>()
        .register::<StrengthSet>()
        .register::<harrier_store::activities::ActivityFilter>()
        .register::<harrier_store::activities::ActivityPatch>()
        .register::<harrier_store::calendar::SearchHit>()
        .register::<harrier_store::cp::TestInterval>()
        .register::<harrier_store::segments::SegmentEffort>()
        .register::<harrier_store::segments::ActivitySearchEntry>()
        .register::<harrier_service::DuplicatePolicy>()
        .register::<harrier_service::auto_import::AutoImport>()
        .register::<harrier_service::food_tracker::FoodTracker>()
        .register::<harrier_service::food_tracker::FoodTrackerUser>()
        .register::<harrier_service::garmin::GarminSync>()
        .register::<harrier_service::garmin::GarminStatus>()
        .register::<harrier_service::auto_import::StagedActivity>()
        .register::<harrier_store::imports::IgnoredFile>()
        .register::<harrier_service::matching::MatchOptions>()
        .register::<harrier_import::NormaliseOptions>()
        .register::<harrier_metrics::processing::ProcessingOptions>()
        .register::<harrier_metrics::anomalies::Anomaly>()
        .register::<harrier_service::processing::StreamProcessing>()
        .register::<harrier_service::processing::StreamView>()
        .register::<harrier_service::edits::EditOp>()
        .register::<harrier_service::edits::EditSummary>()
        .register::<harrier_service::edits::PoolSwimView>()
        .register::<harrier_service::sources::CopyCleanup>()
        .register::<harrier_service::merge::MergeMode>()
        .register::<harrier_service::merge::MergePlan>()
        .register::<harrier_service::merge::MergeSetup>()
        .register::<harrier_service::groups::GroupView>()
        .register::<harrier_service::ImportReport>()
        .register::<harrier_service::gc_import::GcImportSummary>()
        .register::<harrier_service::jobs::JobProgress>()
        .register::<harrier_service::calendar::ManualActivity>()
        .register::<harrier_service::calendar::CalendarView>()
        .register::<harrier_service::body_csv::BodyCsvPreview>()
        .register::<harrier_service::body_csv::BodyCsvResult>()
        .register::<harrier_import::body_csv::BodyCsvMapping>()
        .register::<harrier_service::load::CpFitRequest>()
        .register::<harrier_service::load::SavedCpFit>()
        .register::<harrier_metrics::cp::Effort>()
        .register::<harrier_metrics::zones::ZoneTemplate>()
        .register::<harrier_metrics::MetricInfo>()
        .register::<harrier_metrics::custom::CustomMetricDef>()
        .register::<harrier_metrics::custom::Diagnostics>()
        .register::<harrier_service::segments::SegmentInfo>()
        .register::<harrier_service::segments::RouteCandidate>()
        .register::<harrier_geo::Route>()
        .register::<harrier_service::pages::Page>()
        .register::<harrier_service::pages::BundlePreview>()
        .register::<harrier_service::plugins::PluginManifest>()
        .register::<harrier_service::plugins::PluginRecord>()
        .register::<harrier_service::chart_scripts::ChartScript>()
        .register::<harrier_service::chart_scripts::ChartScriptChange>()
        .register::<harrier_service::chart_scripts::ChartScriptError>()
        .register::<harrier_service::chart_scripts::RenamedChartScript>()
        .register::<harrier_query::RangeStats>()
        .register::<harrier_query::RequestEnvelope>()
        .register::<harrier_query::ResultEnvelope>()
        .register::<harrier_service::planner::TodayPlan>()
        .register::<harrier_service::planner::RefitSummary>()
        .register::<harrier_service::planner::CapacitySeries>()
        .register::<harrier_service::planner::PlanVsActualDay>()
        .register::<harrier_service::planner::AvailabilityState>()
        .register::<harrier_store::planner::CapacityRecord>()
        .register::<harrier_store::planner::GoalRow>()
        .register::<harrier_store::planner::PlanRunRow>()
        .register::<harrier_store::planner::PlannerSettings>()
        .register::<harrier_store::planner::ForecastModelRow>()
        .register::<harrier_model::backtest::BacktestReport>()
        .register::<harrier_model::library::SessionTemplate>()
        .register::<harrier_model::plan::TestScheduleRule>()
        .register::<harrier_model::epochs::EpochStatus>()
        .register::<harrier_workout::LibraryWorkout>()
        .register::<harrier_service::workouts::ParsedSteps>()
        .register::<harrier_service::workouts::WorkoutPreview>()
        .register::<harrier_service::planned::PlannedView>()
        .register::<harrier_service::planned::EditScope>()
        .register::<harrier_workout::PlannedWorkout>()
        .register::<harrier_service::compliance::Compliance>()
        .register::<harrier_workout::PlanTemplate>()
        .register::<harrier_workout::plan::TrainingPlan>()
        .register::<harrier_service::plans::PlanView>()
        .register::<harrier_service::plans::ParsedPhases>()
        .register::<harrier_service::checks::PlanCheck>()
        .register::<harrier_service::checks::Reschedule>()
        .register::<harrier_service::ics::CalendarFeedStatus>()
        .register::<harrier_service::export::LiftingApp>()
        .register::<harrier_service::export::LiftingExport>()
        .register::<harrier_core::Equipment>()
        .register::<harrier_core::EquipmentRule>()
        .register::<harrier_store::equipment::EquipmentInput>()
        .register::<harrier_store::equipment::RuleInput>()
        .register::<harrier_service::equipment::EquipmentRuleValues>()
        .register::<harrier_service::bike_link::BikeLinkOptions>()
        .register::<harrier_service::bike_link::BikeLinkStatus>()
        .register::<harrier_service::bike_link::BikeConflict>()
        .register::<harrier_service::bike_link::Keep>()
}

#[test]
fn ipc_type_names_do_not_clash_with_the_tauri_specta_runtime() {
    // tauri-specta checks names after the serde format has applied renames.
    let format = TauriSpecta(Remapper::new().dangerous_bigints_as_number());
    let types = ipc_types();
    let mapped = format.map_types(&types).unwrap_or_else(|e| panic!("{e}"));
    let clashes: Vec<String> = mapped
        .into_unsorted_iter()
        .filter(|ndt| RESERVED.contains(&ndt.name.as_ref()))
        .map(|ndt| format!("{} ({})", ndt.name, ndt.location))
        .collect();
    assert!(clashes.is_empty(), "rename for TypeScript: {clashes:?}");
}

/// The data types chart scripts see, written into the scripts folder as
/// `harrier-data.d.ts`. A stale copy is rewritten and fails the test once,
/// like a snapshot.
#[test]
fn chart_script_data_types_are_current() {
    let types = Types::default()
        .register::<harrier_query::RequestEnvelope>()
        .register::<harrier_query::ResultEnvelope>();
    let format = TauriSpecta(Remapper::new().dangerous_bigints_as_number());
    let ts = Typescript::default()
        .export(&types, format)
        .unwrap_or_else(|e| panic!("{e}"));
    let text = format!("// Generated by crates/harrier-query/tests/ipc_types.rs.\n{ts}");
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../harrier-service/src/chart_scripts/harrier-data.d.ts");
    if std::fs::read_to_string(&path).ok().as_deref() != Some(text.as_str()) {
        std::fs::write(&path, &text).unwrap();
        panic!(
            "{} was stale and has been rewritten; review it",
            path.display()
        );
    }
}

#[test]
fn ipc_types_export_to_typescript() {
    let format = TauriSpecta(Remapper::new().dangerous_bigints_as_number());
    let ts = Typescript::default()
        .export(&ipc_types(), format)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(ts.contains("ActivityPatch"));
    // For comparing with ui/src/api/bindings.ts by eye.
    let out = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("ipc-types.ts");
    std::fs::write(out, ts).unwrap();
}
