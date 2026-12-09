use serde::{Deserialize, Serialize};
use specta::Type;

/// A 1 Hz data channel of an activity. Time is implicit: sample `i` is `i`
/// seconds after the activity start.
///
/// Units: distance and alt in m, lat and lon in degrees, hr in bpm, speed in
/// m/s, power in W, cadence in rpm (or spm for running), temp in °C, grade in
/// %, moving as 1.0 or 0.0.
///
/// The last three are derived: never stored, but worked out from stored
/// channels when asked for (see [`Channel::sources`]).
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
    /// Grade-adjusted speed (Minetti's cost of running on grade), m/s.
    #[serde(rename = "gap_speed")]
    GapSpeed,
    /// Power averaged over a rolling 30 s, the step before NP's fourth-power
    /// mean, W.
    #[serde(rename = "np_power")]
    NpPower,
    /// Power averaged with a 25 s exponential weighting (Skiba's xPower), W.
    Xpower,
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
    GapSpeed => "gap_speed",
    NpPower => "np_power",
    Xpower => "xpower",
});

/// Names a stream: a built-in channel, or a field kept from the file under
/// its own name (such as `stance_time` or a Connect IQ field like
/// `Form Power`). Serialises as the bare name, so a list of channel names
/// is also a list of stream keys.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, Type)]
#[serde(untagged)]
pub enum StreamKey {
    Channel(Channel),
    Field(String),
}

impl From<Channel> for StreamKey {
    fn from(c: Channel) -> Self {
        StreamKey::Channel(c)
    }
}

impl StreamKey {
    /// The channel a name denotes, or else a field of that name.
    pub fn parse(name: &str) -> Self {
        name.parse()
            .map_or_else(|_| StreamKey::Field(name.to_string()), StreamKey::Channel)
    }
}

/// A field stored for an activity, with the unit the file gave it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct FieldInfo {
    pub key: String,
    pub unit: String,
}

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
        Channel::GapSpeed,
        Channel::NpPower,
        Channel::Xpower,
    ];

    /// The stored channels a derived channel is worked out from, or `None`
    /// for a stored channel.
    pub fn sources(self) -> Option<&'static [Channel]> {
        match self {
            Channel::GapSpeed => Some(&[Channel::Speed, Channel::Grade]),
            Channel::NpPower | Channel::Xpower => Some(&[Channel::Power]),
            _ => None,
        }
    }

    pub fn unit(self) -> crate::Unit {
        use crate::Unit;
        match self {
            Channel::Distance | Channel::Alt => Unit::Metres,
            Channel::Lat | Channel::Lon => Unit::Degrees,
            Channel::Hr => Unit::Bpm,
            Channel::Speed | Channel::GapSpeed => Unit::MetresPerSecond,
            Channel::Power | Channel::NpPower | Channel::Xpower => Unit::Watts,
            Channel::Cadence => Unit::Rpm,
            Channel::Temp => Unit::Celsius,
            Channel::Grade => Unit::Percent,
            Channel::Moving => Unit::Count,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_keys_are_bare_names() {
        let keys: Vec<StreamKey> = serde_json::from_str(r#"["hr", "Form Power"]"#).unwrap();
        assert_eq!(
            keys,
            vec![
                StreamKey::Channel(Channel::Hr),
                StreamKey::Field("Form Power".into())
            ]
        );
        assert_eq!(
            serde_json::to_string(&keys).unwrap(),
            r#"["hr","Form Power"]"#
        );
        assert_eq!(StreamKey::parse("power"), Channel::Power.into());
        assert_eq!(StreamKey::parse("Power"), StreamKey::Field("Power".into()));
    }
}
