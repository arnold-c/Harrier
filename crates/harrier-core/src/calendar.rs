//! Seasons, events and day notes.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{ActivityId, Sport};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum SeasonKind {
    Season,
    Block,
    Phase,
}

crate::string_enum!(SeasonKind, "season kind", {
    Season => "season",
    Block => "block",
    Phase => "phase",
});

/// A named date range. Blocks and phases can nest inside a season.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Season {
    pub id: Option<i64>,
    pub name: String,
    pub kind: SeasonKind,
    pub start_date: NaiveDate,
    pub end_date: NaiveDate,
    pub parent_id: Option<i64>,
    /// CSS colour.
    pub colour: String,
    /// Display order among siblings.
    #[serde(default)]
    pub sort_order: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum EventKind {
    Race,
    Target,
    Test,
    Illness,
    Travel,
    Other,
}

crate::string_enum!(EventKind, "event kind", {
    Race => "race",
    Target => "target",
    Test => "test",
    Illness => "illness",
    Travel => "travel",
    Other => "other",
});

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum Priority {
    A,
    B,
    C,
}

crate::string_enum!(Priority, "priority", { A => "A", B => "B", C => "C" });

/// A dated marker drawn on every time-axis chart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Event {
    pub id: Option<i64>,
    pub date: NaiveDate,
    pub name: String,
    pub kind: EventKind,
    pub priority: Option<Priority>,
    pub sport: Option<Sport>,
    /// Set once a race or test has happened.
    pub activity_id: Option<ActivityId>,
    /// Set once a race done in parts, such as a triathlon, has happened.
    #[serde(default)]
    pub group_id: Option<crate::GroupId>,
    pub notes: String,
}

/// Free text for a day, with tags such as `sick`, `travel`, `poor-sleep`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct DayNote {
    pub date: NaiveDate,
    pub text: String,
    pub tags: Vec<String>,
}
