use serde::{Deserialize, Serialize};
use specta::Type;

/// The unit a channel or metric value is stored in. Always SI-based; the UI
/// converts for display.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    Seconds,
    Metres,
    MetresPerSecond,
    Degrees,
    Bpm,
    Watts,
    WattsPerKg,
    Rpm,
    Celsius,
    Percent,
    Kilograms,
    Kilojoules,
    KilojoulesPerKg,
    Joules,
    Count,
    Ratio,
    Score,
}

crate::string_enum!(Unit, "unit", {
    Seconds => "seconds",
    Metres => "metres",
    MetresPerSecond => "metres_per_second",
    Degrees => "degrees",
    Bpm => "bpm",
    Watts => "watts",
    WattsPerKg => "watts_per_kg",
    Rpm => "rpm",
    Celsius => "celsius",
    Percent => "percent",
    Kilograms => "kilograms",
    Kilojoules => "kilojoules",
    KilojoulesPerKg => "kilojoules_per_kg",
    Joules => "joules",
    Count => "count",
    Ratio => "ratio",
    Score => "score",
});

/// Pounds to kilograms.
pub const KG_PER_LB: f64 = 0.453_592_37;
