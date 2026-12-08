//! Every type that crosses IPC must be exportable by tauri-specta, which
//! rejects serde attributes that change the wire type without a specta
//! override. The Tauri crate only builds on macOS, so this runs the same
//! serde check on the types it uses, anywhere.

use specta::{Format as _, Types};

#[test]
fn ipc_types_pass_the_specta_serde_check() {
    use harrier_core::calendar::{DayNote, Event, Season};
    use harrier_core::strength::{Exercise, StrengthSet};
    use harrier_core::{Activity, Athlete, BodyMetric, Channel, Lap, Sport, Threshold, ZoneSet};

    let types = Types::default()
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
        .register::<harrier_service::DuplicatePolicy>()
        .register::<harrier_service::ImportReport>()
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
        .register::<harrier_geo::Route>()
        .register::<harrier_service::pages::Page>()
        .register::<harrier_service::pages::BundlePreview>()
        .register::<harrier_service::plugins::PluginManifest>()
        .register::<harrier_service::plugins::PluginRecord>()
        .register::<harrier_query::RangeStats>()
        .register::<harrier_query::RequestEnvelope>()
        .register::<harrier_query::ResultEnvelope>();

    if let Err(e) = specta_serde::Format.map_types(&types) {
        panic!("{e}");
    }
}
