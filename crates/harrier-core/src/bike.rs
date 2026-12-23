//! Bikes, the rides they claim by dated rules, and the duplicate rule
//! shared with bike maintenance (docs/adr/0002-bike-maintenance-link.md).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{Activity, AthleteId, Sport, string_enum};

pub type BikeId = i64;

/// Bikes this many days apart, or closer, with the same name are taken to
/// be the same bike.
pub const DUPLICATE_BIKE_DAYS: i64 = 31;

/// A bike the rider keeps.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Bike {
    pub id: BikeId,
    pub athlete_id: AthleteId,
    /// What the bike maintenance link names the bike by.
    pub link_id: String,
    pub name: String,
    /// A FIT sub-sport name, such as `road` or `mountain`; may be empty.
    pub bike_type: String,
    pub purchased_at: Option<DateTime<Utc>>,
    pub retired_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    /// When its name, type, purchase or retirement last changed.
    pub updated_at: DateTime<Utc>,
    /// Came from bike maintenance and waits to be accepted, merged or
    /// dismissed.
    pub review: bool,
}

impl Bike {
    /// When the bike started: its purchase, else its creation.
    pub fn start(&self) -> DateTime<Utc> {
        self.purchased_at.unwrap_or(self.created_at)
    }

    /// Whether the bike was ridden at `at`: bought by then (inclusive) and
    /// not yet retired (exclusive).
    pub fn active_at(&self, at: DateTime<Utc>) -> bool {
        self.purchased_at.is_none_or(|bought| at >= bought)
            && self.retired_at.is_none_or(|retired| at < retired)
    }

    /// Whether a bike named `name` starting at `start` would duplicate
    /// this one: the same name, ignoring case and surrounding spaces,
    /// starting within [`DUPLICATE_BIKE_DAYS`].
    pub fn duplicated_by(&self, name: &str, start: DateTime<Utc>) -> bool {
        self.name.trim().to_lowercase() == name.trim().to_lowercase()
            && (self.start() - start).num_days().abs() <= DUPLICATE_BIKE_DAYS
    }
}

/// What a bike rule matches an activity by.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Type,
)]
#[serde(rename_all = "snake_case")]
pub enum RuleKind {
    /// The recording device, as the activity names it.
    Device,
    SubSport,
}

string_enum!(RuleKind, "bike rule kind", {
    Device => "device",
    SubSport => "sub_sport",
});

/// A bike claims bike rides recorded by a device or of a sub-sport from
/// `valid_from` (inclusive) until `valid_until` (exclusive), each open when
/// `None`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct BikeRule {
    pub id: i64,
    pub bike_id: BikeId,
    pub kind: RuleKind,
    pub value: String,
    pub valid_from: Option<DateTime<Utc>>,
    pub valid_until: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

impl BikeRule {
    /// Whether the rule claims `activity`: a bike ride in its dates with the
    /// device or sub-sport it names (ignoring case).
    pub fn claims(&self, activity: &Activity) -> bool {
        let a = &activity.fields;
        let at = a.start_utc;
        let dated = self.valid_from.is_none_or(|from| at >= from)
            && self.valid_until.is_none_or(|until| at < until);
        let value = match self.kind {
            RuleKind::Device => a.device.as_deref(),
            RuleKind::SubSport => a.sub_sport.as_deref(),
        }
        .unwrap_or_default()
        .trim();
        a.sport == Sport::Bike
            && dated
            && !value.is_empty()
            && value.eq_ignore_ascii_case(self.value.trim())
    }
}

/// What set an activity's bike, recorded with when, so the link can tell
/// which change is newer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum BikeSetBy {
    User,
    Rule,
    /// Taken from bike maintenance through the link.
    Link,
}

string_enum!(BikeSetBy, "bike set by", {
    User => "user",
    Rule => "rule",
    Link => "link",
});

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activity::tests_support::bike_ride;

    fn at(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }

    fn bike(name: &str, purchased_at: Option<&str>) -> Bike {
        Bike {
            id: 1,
            athlete_id: 1,
            link_id: "l".into(),
            name: name.into(),
            bike_type: String::new(),
            purchased_at: purchased_at.map(at),
            retired_at: None,
            created_at: at("2026-01-01T00:00:00Z"),
            updated_at: at("2026-01-01T00:00:00Z"),
            review: false,
        }
    }

    #[test]
    fn duplicates_share_a_name_and_start_within_a_month() {
        let druid = bike("Druid", Some("2025-03-01T00:00:00Z"));
        assert!(druid.duplicated_by(" druid ", at("2025-03-25T00:00:00Z")));
        assert!(!druid.duplicated_by("Druid", at("2025-04-10T00:00:00Z")));
        assert!(!druid.duplicated_by("Druid V2", at("2025-03-01T00:00:00Z")));
        // Without a purchase, a bike starts when it was created.
        assert!(bike("Trainer", None).duplicated_by("trainer", at("2026-01-15T00:00:00Z")));
    }

    #[test]
    fn rules_claim_bike_rides_in_their_dates() {
        let rule = BikeRule {
            id: 1,
            bike_id: 1,
            kind: RuleKind::SubSport,
            value: "indoor_cycling".into(),
            valid_from: Some(at("2025-11-01T00:00:00Z")),
            valid_until: Some(at("2026-03-01T00:00:00Z")),
            created_at: at("2025-11-01T00:00:00Z"),
        };
        let mut ride = bike_ride(at("2025-12-10T07:00:00Z"));
        ride.fields.sub_sport = Some("Indoor_Cycling".into());
        assert!(rule.claims(&ride));
        ride.fields.start_utc = at("2026-03-01T07:00:00Z");
        assert!(!rule.claims(&ride));
        ride.fields.start_utc = at("2025-12-10T07:00:00Z");
        ride.fields.sport = Sport::Run;
        assert!(!rule.claims(&ride), "only bike rides");

        let device = BikeRule {
            kind: RuleKind::Device,
            value: "Edge 840".into(),
            valid_from: None,
            valid_until: None,
            ..rule
        };
        let mut edge = bike_ride(at("2020-01-01T00:00:00Z"));
        edge.fields.device = Some("edge 840".into());
        assert!(device.claims(&edge));
    }
}
