//! Domain types, units, ids, streams and errors for Harrier.
//!
//! Everything is stored in SI units and UTC. Streams are resampled to 1 Hz on
//! import, so sample `i` of every channel is `i` seconds after the start.

pub mod activity;
pub mod calendar;
pub mod channel;
pub mod equipment;
pub mod geo;
pub mod group;
pub mod profile;
pub mod raw;
pub mod routine;
pub mod sport;
pub mod streams;
pub mod strength;
pub mod swim;
pub mod units;

pub use activity::{Activity, ActivityId, AthleteId, Lap, NewActivity};
pub use channel::{Channel, FieldInfo, StreamKey};
pub use equipment::{
    BIKE_CATEGORY, Equipment, EquipmentId, EquipmentRule, EquipmentSetBy, RuleKind,
};
pub use group::{ActivityGroup, ActivityPart, GroupId, GroupMember, MemberRole};
pub use profile::{
    Athlete, BodyMetric, DerivedRef, Profile, Threshold, ThresholdKind, ZoneBound, ZoneKind,
    ZonePriority, ZoneRef, ZoneSet, zone_index,
};
pub use raw::{RawActivity, RawField, RawLap, RawPart, RawSample, RawSet, RawTotals, SourceFormat};
pub use sport::Sport;
pub use streams::Streams;
pub use swim::{PoolReading, PoolSwim, SwimLength};
pub use units::Unit;

/// Error raised when a string does not name a known enum variant.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unknown {kind}: {value}")]
pub struct ParseEnumError {
    pub kind: &'static str,
    pub value: String,
}

/// Implements `as_str`, `Display` and `FromStr` for a fieldless enum from a
/// single table of `Variant => "name"` pairs, so the names live in one place.
#[macro_export]
macro_rules! string_enum {
    ($ty:ident, $kind:literal, { $($variant:ident => $name:literal),+ $(,)? }) => {
        impl $ty {
            pub const ALL: &'static [$ty] = &[$($ty::$variant),+];

            pub fn as_str(self) -> &'static str {
                match self { $($ty::$variant => $name),+ }
            }
        }

        impl ::std::fmt::Display for $ty {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl ::std::str::FromStr for $ty {
            type Err = $crate::ParseEnumError;
            fn from_str(s: &str) -> Result<Self, Self::Err> {
                match s {
                    $($name => Ok($ty::$variant),)+
                    _ => Err($crate::ParseEnumError { kind: $kind, value: s.to_string() }),
                }
            }
        }
    };
}
