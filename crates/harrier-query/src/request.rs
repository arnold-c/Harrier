//! The data-request vocabulary every chart uses, built-in or plugin. Requests
//! are read-only. Documented in `schemas/data-request.schema.json`.

use chrono::NaiveDate;
use harrier_core::calendar::{DayNote, Event, EventKind, Season};
use harrier_core::strength::StrengthSet;
use harrier_core::{
    Activity, ActivityId, ActivityPart, Channel, FieldInfo, Lap, Sport, StreamKey, ZoneKind,
    ZoneSet,
};
use harrier_geo::Route;
use harrier_metrics::cp::CpFit;
use harrier_metrics::pmc::{Lens, LoadModel, PmcConstants, PmcPoint};
use harrier_service::edits::EditsView;
use harrier_service::load::{CpFitSpan, KalmanCpPoint, MeanMaxCurve};
use harrier_service::planner::{CapacitySeries, PlanVsActualDay};
use harrier_service::processing::StreamProcessing;
use harrier_service::segments::SegmentInfo;
use harrier_service::strength::{StrengthMeasure, StrengthPoint};
use harrier_store::activities::ActivityFilter;
use harrier_store::segments::SegmentEffort;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::BTreeMap;

/// Current request schema version.
pub const SCHEMA: u32 = 1;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum XAxis {
    #[default]
    Time,
    Distance,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PowerUnits {
    #[default]
    Watts,
    WattsPerKg,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Aggregation {
    /// One point per activity.
    #[default]
    None,
    Day,
    Week,
    Month,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Stat {
    #[default]
    Sum,
    Mean,
    Max,
    Min,
}

/// Where a mean-max curve comes from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum CurveScope {
    Activity {
        activity: ActivityId,
    },
    Range {
        from: Option<NaiveDate>,
        to: Option<NaiveDate>,
    },
    Season {
        season: i64,
    },
}

/// One request. `from`/`to` are inclusive local dates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum DataRequest {
    /// 1 Hz channels and fields, optionally windowed on the x axis and
    /// downsampled. `channels` takes channel names and field keys alike.
    Streams {
        activity: ActivityId,
        channels: Vec<StreamKey>,
        #[serde(default)]
        x_axis: XAxis,
        #[serde(default)]
        window: Option<[f64; 2]>,
        #[serde(default)]
        max_points: Option<u32>,
        #[serde(default)]
        units: PowerUnits,
        /// The processing rules as set (the default), none, or rules to
        /// preview.
        #[serde(default)]
        processing: StreamProcessing,
        /// The saved edits (the default), the draft, or none.
        #[serde(default)]
        edits: EditsView,
    },
    MetricSeries {
        metric: String,
        #[serde(default)]
        aggregation: Aggregation,
        #[serde(default)]
        stat: Stat,
        #[serde(default)]
        sports: Vec<Sport>,
        #[serde(default)]
        from: Option<NaiveDate>,
        #[serde(default)]
        to: Option<NaiveDate>,
    },
    Activities {
        #[serde(default)]
        filter: ActivityFilter,
        #[serde(default)]
        metrics: Vec<String>,
    },
    Pmc {
        /// "bike", "run", "lift", "combined", or a custom lens.
        lens: LensSpec,
        from: NaiveDate,
        to: NaiveDate,
        #[serde(default)]
        constants: Option<PmcConstants>,
        /// Scale for session-RPE in built-in lenses; default 1.
        #[serde(default)]
        lift_scale: Option<f64>,
        /// The load score built-in lenses sum; Coggan's by default.
        #[serde(default)]
        load_model: LoadModel,
        /// Add planned workouts still to do from today on as estimated load,
        /// marking those days projected.
        #[serde(default)]
        include_planned: bool,
    },
    MeanMax {
        channel: Channel,
        scope: CurveScope,
        #[serde(default)]
        sports: Vec<Sport>,
        #[serde(default)]
        units: PowerUnits,
    },
    CpFit {
        #[serde(default)]
        fit: Option<i64>,
        /// The active fit for this sport when `fit` is unset.
        #[serde(default)]
        sport: Option<Sport>,
        /// Optional start of viewed range when resolving the active CP.
        #[serde(default)]
        from: Option<NaiveDate>,
        /// Optional end/activity date at which to resolve the active CP.
        #[serde(default)]
        as_of: Option<NaiveDate>,
    },
    Sets {
        #[serde(default)]
        exercise: Option<String>,
        #[serde(default)]
        from: Option<NaiveDate>,
        #[serde(default)]
        to: Option<NaiveDate>,
        /// Only this activity's sets.
        #[serde(default)]
        activity: Option<ActivityId>,
    },
    StrengthProgress {
        exercise: String,
        measure: StrengthMeasure,
        #[serde(default)]
        from: Option<NaiveDate>,
        #[serde(default)]
        to: Option<NaiveDate>,
    },
    BodyMetrics {
        #[serde(default)]
        kinds: Vec<String>,
        #[serde(default)]
        from: Option<NaiveDate>,
        #[serde(default)]
        to: Option<NaiveDate>,
        /// Trailing average window in days; 0 or unset for none.
        #[serde(default)]
        smoothing_days: Option<u32>,
    },
    Zones {
        sport: Sport,
        zone_kind: ZoneKind,
        #[serde(default)]
        from: Option<NaiveDate>,
        #[serde(default)]
        to: Option<NaiveDate>,
    },
    Annotations {
        #[serde(default)]
        from: Option<NaiveDate>,
        #[serde(default)]
        to: Option<NaiveDate>,
        /// Day-note tags to include; empty includes notes with any tag.
        #[serde(default)]
        tags: Vec<String>,
        /// Event kinds to include; empty includes all.
        #[serde(default)]
        event_kinds: Vec<EventKind>,
    },
    Laps {
        activity: ActivityId,
    },
    Route {
        activity: ActivityId,
        #[serde(default)]
        tolerance_m: Option<f64>,
    },
    SegmentEfforts {
        segment: i64,
    },
    /// Segment efforts within one activity, in time order.
    ActivityEfforts {
        activity: ActivityId,
    },
    /// A segment's geometry and summary.
    Segment {
        segment: i64,
    },
    /// The channels and fields an activity has.
    StreamInfo {
        activity: ActivityId,
    },
    /// The zones an activity's time in zones uses: the first kind in the
    /// athlete's zone priority that it has data and zones for.
    ActivityZones {
        activity: ActivityId,
    },
    /// Capacity forecast: daily predicted mean and uncertainty range, with
    /// exact/bounded test observations, epochs, and goal markers overlaid.
    CapacityForecast {
        capacity: String,
        #[serde(default)]
        from: Option<NaiveDate>,
        #[serde(default)]
        to: Option<NaiveDate>,
        #[serde(default = "default_true")]
        include_planned: bool,
    },
    /// Planned against actual daily training load.
    Plan {
        from: NaiveDate,
        to: NaiveDate,
    },
    /// Rolling Kalman-smoothed CP / W′ / Pmax history derived from mean-max
    /// power curves over a trailing window (default 60 days).
    KalmanCp {
        sport: Sport,
        from: NaiveDate,
        to: NaiveDate,
        #[serde(default)]
        window_days: Option<u32>,
    },
    /// Step-wise active training zone bands and primary threshold over time.
    ZoneHistory {
        sport: Sport,
        zone_kind: ZoneKind,
        from: NaiveDate,
        to: NaiveDate,
    },
}

fn default_true() -> bool {
    true
}

/// A built-in lens by name, or a full definition.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(untagged)]
pub enum LensSpec {
    Named(String),
    Custom(Lens),
}

/// A request with its schema version and a caller-chosen id.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct RequestEnvelope {
    #[serde(default = "schema_default")]
    pub schema: u32,
    pub id: String,
    pub request: DataRequest,
}

fn schema_default() -> u32 {
    SCHEMA
}

/// One channel or field of a streams result: x and y share an index; `NaN`
/// y marks a gap.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Series {
    pub channel: StreamKey,
    /// A field's unit as the file gives it; channels have their documented
    /// units and no unit here.
    #[serde(default)]
    pub unit: Option<String>,
    pub x: Vec<f32>,
    pub y: Vec<f32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct MetricPoint {
    /// The activity date, or the first day of the period.
    pub date: NaiveDate,
    pub value: f64,
    pub count: u32,
    pub activity_id: Option<ActivityId>,
    pub sport: Option<Sport>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ActivityRow {
    pub activity: Activity,
    pub metrics: BTreeMap<String, f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct BodyPoint {
    pub date: NaiveDate,
    pub kind: String,
    pub value: f64,
    pub smoothed: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct SetRow {
    pub date: NaiveDate,
    pub set: StrengthSet,
}

/// The result for one request, tagged with the same kind.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum DataResult {
    Streams {
        x_axis: XAxis,
        series: Vec<Series>,
        length: u32,
    },
    MetricSeries {
        metric: String,
        points: Vec<MetricPoint>,
    },
    Activities {
        rows: Vec<ActivityRow>,
    },
    Pmc {
        lens: String,
        #[serde(default)]
        load_model: LoadModel,
        points: Vec<PmcPoint>,
    },
    MeanMax {
        curve: MeanMaxCurve,
    },
    CpFit {
        id: Option<i64>,
        fit: Option<CpFit>,
    },
    Sets {
        rows: Vec<SetRow>,
    },
    StrengthProgress {
        exercise: String,
        points: Vec<StrengthPoint>,
    },
    BodyMetrics {
        points: Vec<BodyPoint>,
    },
    /// `bound_values[i]` holds the lower bounds of `sets[i]`'s zones from
    /// the thresholds in effect on the request's `from` date (or the set's
    /// own date), or `null` when one it needs is missing.
    Zones {
        sets: Vec<ZoneSet>,
        bound_values: Vec<Option<Vec<f64>>>,
    },
    Annotations {
        events: Vec<Event>,
        notes: Vec<DayNote>,
        seasons: Vec<Season>,
    },
    Laps {
        laps: Vec<Lap>,
        /// For a group's combined activity, where each part (a triathlon's
        /// legs and transitions) lies; its laps are the parts' own.
        #[serde(default)]
        parts: Vec<ActivityPart>,
    },
    Route {
        route: Route,
    },
    SegmentEfforts {
        efforts: Vec<SegmentEffort>,
    },
    ActivityEfforts {
        efforts: Vec<SegmentEffort>,
    },
    Segment {
        segment: SegmentInfo,
    },
    StreamInfo {
        channels: Vec<Channel>,
        fields: Vec<FieldInfo>,
    },
    ActivityZones {
        zones: Option<PreferredZones>,
    },
    CapacityForecast {
        series: CapacitySeries,
    },
    Plan {
        days: Vec<PlanVsActualDay>,
    },
    KalmanCp {
        sport: Sport,
        window_days: u32,
        points: Vec<KalmanCpPoint>,
        #[serde(default)]
        fits: Vec<CpFitSpan>,
    },
    ZoneHistory {
        sport: Sport,
        zone_kind: ZoneKind,
        segments: Vec<ZoneHistorySegment>,
    },
    Error {
        message: String,
    },
}

/// One piecewise-constant span of active training zones and primary threshold.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ZoneHistorySegment {
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub zone_names: Vec<String>,
    /// Lower bound of each zone in native units (W, bpm, or m/s).
    pub bounds: Vec<f64>,
    pub threshold_value: Option<f64>,
    pub threshold_label: Option<String>,
}

/// An activity's zones: their kind, the set in effect and its lower bounds
/// on the activity's date.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PreferredZones {
    pub kind: ZoneKind,
    pub set: ZoneSet,
    pub bound_values: Vec<f64>,
}

/// A result with the id of its request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ResultEnvelope {
    pub id: String,
    pub result: DataResult,
}
