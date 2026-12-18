//! Activity groups: one session done in parts, such as a triathlon's legs
//! and transitions or a biathlon's laps and shooting bouts. Each part with
//! a recording stays an activity of its own; the group lists the parts in
//! order and may time a part that has no recording.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::ActivityId;

pub type GroupId = i64;

/// What a part of a group is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum MemberRole {
    /// A leg, lap or stage: the sport itself.
    Leg,
    /// Time between two legs, such as changing from swim to bike.
    Transition,
}

crate::string_enum!(MemberRole, "member role", {
    Leg => "leg",
    Transition => "transition",
});

/// One part of a group: a recorded activity, or a timed part with none.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct GroupMember {
    pub role: MemberRole,
    /// A name for the part, such as "Prone 1"; the activity's name if none.
    pub label: Option<String>,
    pub activity_id: Option<ActivityId>,
    /// How long a part with no activity took, in seconds.
    pub duration_s: Option<f64>,
}

impl GroupMember {
    /// A recorded part.
    pub fn recorded(role: MemberRole, activity_id: ActivityId) -> Self {
        Self {
            role,
            label: None,
            activity_id: Some(activity_id),
            duration_s: None,
        }
    }

    /// A part with no recording that took `duration_s`.
    pub fn timed(role: MemberRole, duration_s: f64) -> Self {
        Self {
            role,
            label: None,
            activity_id: None,
            duration_s: Some(duration_s),
        }
    }
}

/// Where a part of a group lies in the group's combined activity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ActivityPart {
    pub idx: u32,
    /// Seconds from the combined activity's start.
    pub start_s: f64,
    pub end_s: f64,
    pub name: String,
    pub role: MemberRole,
    /// The part's activity and its sport; `None` for a part with no
    /// recording.
    pub activity_id: Option<ActivityId>,
    pub sport: Option<crate::Sport>,
}

/// Activities done as one session, in order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ActivityGroup {
    pub id: Option<GroupId>,
    pub name: String,
    /// Such as `triathlon`, `duathlon` or `biathlon`.
    pub kind: String,
    pub notes_md: String,
    pub members: Vec<GroupMember>,
    /// The activity built from the parts for the group's own page; not in
    /// the library.
    pub combined_id: Option<ActivityId>,
}
