use serde::{Deserialize, Serialize};
use specta::Type;

/// A 1 Hz data channel of an activity. Time is implicit: sample `i` is `i`
/// seconds after the activity start.
///
/// Units: distance and alt in m, lat and lon in degrees, hr in bpm, speed in
/// m/s, power in W, cadence in rpm (or spm for running), temp in °C, grade in
/// %, moving as 1.0 or 0.0.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, Type,
)]
#[serde(rename_all = "lowercase")]
// `Channel` is reserved by the tauri-specta runtime in TypeScript. The
// container name does not appear in JSON, so this only renames the type.
#[serde(rename = "StreamChannel")]
pub enum Channel {
    Distance,
    Lat,
    Lon,
    Alt,
    Hr,
    Speed,
    Power,
    Cadence,
    Temp,
    Grade,
    Moving,
}

crate::string_enum!(Channel, "channel", {
    Distance => "distance",
    Lat => "lat",
    Lon => "lon",
    Alt => "alt",
    Hr => "hr",
    Speed => "speed",
    Power => "power",
    Cadence => "cadence",
    Temp => "temp",
    Grade => "grade",
    Moving => "moving",
});

impl Channel {
    /// Channels that hold a physiological or mechanical signal worth plotting.
    pub const PLOTTABLE: &'static [Channel] = &[
        Channel::Hr,
        Channel::Speed,
        Channel::Power,
        Channel::Alt,
        Channel::Cadence,
        Channel::Temp,
        Channel::Grade,
    ];

    pub fn unit(self) -> crate::Unit {
        use crate::Unit;
        match self {
            Channel::Distance | Channel::Alt => Unit::Metres,
            Channel::Lat | Channel::Lon => Unit::Degrees,
            Channel::Hr => Unit::Bpm,
            Channel::Speed => Unit::MetresPerSecond,
            Channel::Power => Unit::Watts,
            Channel::Cadence => Unit::Rpm,
            Channel::Temp => Unit::Celsius,
            Channel::Grade => Unit::Percent,
            Channel::Moving => Unit::Count,
        }
    }
}
