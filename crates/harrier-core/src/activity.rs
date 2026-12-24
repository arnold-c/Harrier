use chrono::{DateTime, FixedOffset, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{SourceFormat, Sport};

pub type ActivityId = i64;
pub type AthleteId = i64;

/// The fields of an activity summary row that an importer or the user
/// supplies. The store adds the id.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct NewActivity {
    pub athlete_id: AthleteId,
    pub start_utc: DateTime<Utc>,
    pub tz_offset_s: i32,
    pub sport: Sport,
    pub sub_sport: Option<String>,
    /// The user's own sport the activity is, by its key in the sports
    /// settings (such as "kayak"); `sport` is the built-in sport it counts
    /// as for metrics, thresholds and zones. `None` for a built-in sport.
    #[serde(default)]
    pub custom_sport: Option<String>,
    pub name: String,
    pub duration_s: f64,
    pub moving_s: f64,
    pub distance_m: Option<f64>,
    pub ascent_m: Option<f64>,
    pub device: Option<String>,
    pub format: SourceFormat,
    pub file_hash: Option<String>,
    pub source_path: Option<String>,
    pub rpe: Option<f64>,
    /// Body weight for this activity, in place of the latest weight entry
    /// on or before its date.
    pub weight_kg: Option<f64>,
    /// The training zone the session targeted, 1 to 7.
    pub workout_zone: Option<u8>,
    /// The session plan in one line, such as "5x10min Z4 efforts".
    pub workout_code: Option<String>,
    /// User keywords / tags attached to the activity (e.g. "Hills", "Race").
    #[serde(default)]
    pub keywords: Vec<String>,
    /// Places the route passes, where it starts first, such as
    /// "Toronto, Ontario, CA". Empty without GPS.
    pub places: Vec<String>,
    pub notes_md: String,
    /// Entered without a file.
    pub manual: bool,
    /// Marked as a test effort for CP fitting.
    pub is_test: bool,
    /// Names of fields explicitly edited by the user in Harrier (e.g. "name",
    /// "notes_md", "rpe"), used so existing edits take precedence on merge.
    #[serde(default)]
    pub edited_fields: Vec<String>,
}

/// A stored activity summary row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Activity {
    pub id: ActivityId,
    /// The equipment used, at most one item of each category, set by the
    /// athlete, an equipment rule or the bike maintenance link.
    #[serde(default)]
    pub equipment_ids: Vec<crate::equipment::EquipmentId>,
    /// Merged into another activity and hidden while that merge stands,
    /// so it can be undone.
    #[serde(default)]
    pub hidden: bool,
    #[serde(flatten)]
    pub fields: NewActivity,
}

impl Activity {
    /// The local calendar date the activity started on.
    pub fn local_date(&self) -> NaiveDate {
        local_date(self.fields.start_utc, self.fields.tz_offset_s)
    }
}

#[cfg(test)]
pub(crate) mod tests_support {
    use super::*;

    /// A bike ride of an hour starting at `start`, with nothing else set.
    pub fn bike_ride(start: DateTime<Utc>) -> Activity {
        Activity {
            id: 1,
            equipment_ids: Vec::new(),
            hidden: false,
            fields: NewActivity {
                athlete_id: 1,
                start_utc: start,
                tz_offset_s: 0,
                sport: crate::Sport::Bike,
                sub_sport: None,
                custom_sport: None,
                name: "Ride".into(),
                duration_s: 3600.0,
                moving_s: 3600.0,
                distance_m: None,
                ascent_m: None,
                device: None,
                format: crate::SourceFormat::Fit,
                file_hash: None,
                source_path: None,
                rpe: None,
                weight_kg: None,
                workout_zone: None,
                workout_code: None,
                keywords: Vec::new(),
                places: Vec::new(),
                notes_md: String::new(),
                manual: false,
                is_test: false,
                edited_fields: Vec::new(),
            },
        }
    }
}

/// The local date of a UTC instant given an offset in seconds.
pub fn local_date(utc: DateTime<Utc>, tz_offset_s: i32) -> NaiveDate {
    let offset = FixedOffset::east_opt(tz_offset_s).unwrap_or(FixedOffset::east_opt(0).unwrap());
    utc.with_timezone(&offset).date_naive()
}

/// A lap of a stored activity, in seconds after its start.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Lap {
    pub idx: u32,
    pub start_s: f64,
    pub end_s: f64,
    pub trigger: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn local_date_applies_offset() {
        let utc = Utc.with_ymd_and_hms(2025, 1, 1, 23, 30, 0).unwrap();
        assert_eq!(
            local_date(utc, 3600),
            NaiveDate::from_ymd_opt(2025, 1, 2).unwrap()
        );
        assert_eq!(
            local_date(utc, -3600),
            NaiveDate::from_ymd_opt(2025, 1, 1).unwrap()
        );
    }
}
