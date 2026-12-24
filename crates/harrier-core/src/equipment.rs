//! Equipment for a sport, such as bikes, shoes, skis and boots; the
//! activities it claims by dated rules; and the duplicate rule shared with
//! bike maintenance (docs/adr/0003-equipment.md,
//! docs/adr/0002-bike-maintenance-link.md).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{Activity, AthleteId, Sport, string_enum};

pub type EquipmentId = i64;

/// Equipment this many days apart, or closer, with the same name is taken
/// to be the same item.
pub const DUPLICATE_EQUIPMENT_DAYS: i64 = 31;

/// The category of bikes: an activity's bike is the item in its `bike`
/// slot, and only bikes travel over the bike maintenance link.
pub const BIKE_CATEGORY: &str = "bike";

/// A category as stored: trimmed and lowercase, such as `bike` or `skis`.
pub fn tidy_category(category: &str) -> String {
    category.trim().to_lowercase()
}

/// An item of equipment the athlete keeps, such as a bike.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Equipment {
    pub id: EquipmentId,
    pub athlete_id: AthleteId,
    /// What the bike maintenance link names the item by.
    pub link_id: String,
    pub name: String,
    /// The built-in sport whose activities use it; own sports use their
    /// built-in sport's equipment.
    pub sport: Sport,
    /// What kind of item it is, such as `bike`, `shoes`, `skis` or
    /// `boots`: an activity has at most one item of each category.
    pub category: String,
    /// A FIT sub-sport name, such as `road` or `mountain`; may be empty.
    pub equipment_type: String,
    pub purchased_at: Option<DateTime<Utc>>,
    pub retired_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    /// When its name, type, purchase or retirement last changed.
    pub updated_at: DateTime<Utc>,
    /// Came from bike maintenance and waits to be accepted, merged or
    /// dismissed.
    pub review: bool,
}

impl Equipment {
    /// When the item started: its purchase, else its creation.
    pub fn start(&self) -> DateTime<Utc> {
        self.purchased_at.unwrap_or(self.created_at)
    }

    /// Whether the item was in use at `at`: bought by then (inclusive) and
    /// not yet retired (exclusive).
    pub fn active_at(&self, at: DateTime<Utc>) -> bool {
        self.purchased_at.is_none_or(|bought| at >= bought)
            && self.retired_at.is_none_or(|retired| at < retired)
    }

    /// Whether an item named `name` starting at `start` would duplicate
    /// this one: the same name, ignoring case and surrounding spaces,
    /// starting within [`DUPLICATE_EQUIPMENT_DAYS`].
    pub fn duplicated_by(&self, name: &str, start: DateTime<Utc>) -> bool {
        self.name.trim().to_lowercase() == name.trim().to_lowercase()
            && (self.start() - start).num_days().abs() <= DUPLICATE_EQUIPMENT_DAYS
    }

    /// Whether the item is a bike, which the bike maintenance link keeps
    /// in step.
    pub fn is_bike(&self) -> bool {
        self.sport == Sport::Bike && self.category == BIKE_CATEGORY
    }

    /// Whether the item can be used on `activity`: one of its sport, in
    /// use that day.
    pub fn fits(&self, activity: &Activity) -> bool {
        self.sport == activity.fields.sport && self.active_at(activity.fields.start_utc)
    }
}

/// What an equipment rule matches an activity by.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Type,
)]
#[serde(rename_all = "snake_case")]
pub enum RuleKind {
    /// The recording device, as the activity names it.
    Device,
    SubSport,
}

string_enum!(RuleKind, "equipment rule kind", {
    Device => "device",
    SubSport => "sub_sport",
});

/// An item claims activities of its sport recorded by a device or of a
/// sub-sport from `valid_from` (inclusive) until `valid_until`
/// (exclusive), each open when `None`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct EquipmentRule {
    pub id: i64,
    pub equipment_id: EquipmentId,
    pub kind: RuleKind,
    pub value: String,
    pub valid_from: Option<DateTime<Utc>>,
    pub valid_until: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

impl EquipmentRule {
    /// Whether the rule matches `activity`: in its dates, with the device
    /// or sub-sport it names (ignoring case). Its item's sport is checked
    /// with [`Equipment::fits`].
    pub fn matches(&self, activity: &Activity) -> bool {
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
        dated && !value.is_empty() && value.eq_ignore_ascii_case(self.value.trim())
    }
}

/// What set an activity's equipment, recorded with when, so the link can
/// tell which change is newer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum EquipmentSetBy {
    User,
    Rule,
    /// Taken from bike maintenance through the link.
    Link,
}

string_enum!(EquipmentSetBy, "equipment set by", {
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

    fn bike(name: &str, purchased_at: Option<&str>) -> Equipment {
        Equipment {
            id: 1,
            athlete_id: 1,
            link_id: "l".into(),
            name: name.into(),
            sport: Sport::Bike,
            category: BIKE_CATEGORY.into(),
            equipment_type: String::new(),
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
        // Without a purchase, an item starts when it was created.
        assert!(bike("Trainer", None).duplicated_by("trainer", at("2026-01-15T00:00:00Z")));
    }

    #[test]
    fn items_fit_activities_of_their_sport_while_in_use() {
        let druid = bike("Druid", Some("2025-03-01T00:00:00Z"));
        let mut ride = bike_ride(at("2025-12-10T07:00:00Z"));
        assert!(druid.fits(&ride) && druid.is_bike());
        ride.fields.start_utc = at("2025-01-10T07:00:00Z");
        assert!(!druid.fits(&ride), "not bought yet");
        ride.fields.start_utc = at("2025-12-10T07:00:00Z");
        ride.fields.sport = Sport::Run;
        assert!(!druid.fits(&ride), "only bike rides");
        let shoes = Equipment {
            sport: Sport::Run,
            category: "shoes".into(),
            ..druid
        };
        assert!(shoes.fits(&ride) && !shoes.is_bike());
        assert_eq!(tidy_category(" Ski Boots "), "ski boots");
    }

    #[test]
    fn rules_match_activities_in_their_dates() {
        let rule = EquipmentRule {
            id: 1,
            equipment_id: 1,
            kind: RuleKind::SubSport,
            value: "indoor_cycling".into(),
            valid_from: Some(at("2025-11-01T00:00:00Z")),
            valid_until: Some(at("2026-03-01T00:00:00Z")),
            created_at: at("2025-11-01T00:00:00Z"),
        };
        let mut ride = bike_ride(at("2025-12-10T07:00:00Z"));
        ride.fields.sub_sport = Some("Indoor_Cycling".into());
        assert!(rule.matches(&ride));
        ride.fields.start_utc = at("2026-03-01T07:00:00Z");
        assert!(!rule.matches(&ride));

        let device = EquipmentRule {
            kind: RuleKind::Device,
            value: "Edge 840".into(),
            valid_from: None,
            valid_until: None,
            ..rule
        };
        let mut edge = bike_ride(at("2020-01-01T00:00:00Z"));
        edge.fields.device = Some("edge 840".into());
        assert!(device.matches(&edge));
    }
}
