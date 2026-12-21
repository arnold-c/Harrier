//! The parts of the Personal API's answers the client reads.

use chrono::{DateTime, NaiveDateTime, Utc};
use serde::Deserialize;

/// An activity in the activity list (a `SummarizedActivityDTO`).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivitySummary {
    pub activity_id: u64,
    #[serde(default)]
    pub activity_name: Option<String>,
    /// The start in UTC, as `2024-09-20 08:12:32`.
    #[serde(default, rename = "startTimeGMT")]
    pub start_time_gmt: Option<String>,
    #[serde(default)]
    pub activity_type: Option<ActivityType>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityType {
    pub type_key: String,
}

impl ActivitySummary {
    /// The start, if the list gave one.
    pub fn start_utc(&self) -> Option<DateTime<Utc>> {
        let s = self.start_time_gmt.as_deref()?;
        [
            "%Y-%m-%d %H:%M:%S",
            "%Y-%m-%dT%H:%M:%S%.f",
            "%Y-%m-%d %H:%M:%S%.f",
        ]
        .iter()
        .find_map(|f| NaiveDateTime::parse_from_str(s, f).ok())
        .map(|t| t.and_utc())
    }
}

/// The key's owner, from their profile settings, for showing whose
/// account is connected.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    #[serde(default)]
    pub display_name: Option<String>,
}

impl Profile {
    /// The display name, if there is one.
    pub fn name(&self) -> Option<&str> {
        self.display_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_activity_list() {
        let list: Vec<ActivitySummary> = serde_json::from_str(
            r#"[{"activityId": 17083981009, "activityName": "Morning Ride",
                 "startTimeGMT": "2024-09-20 08:12:32", "startTimeLocal": "2024-09-20 09:12:32",
                 "activityType": {"typeId": 2, "typeKey": "cycling"}, "distance": 1234.5},
                {"activityId": 2}]"#,
        )
        .unwrap();
        assert_eq!(list[0].activity_id, 17083981009);
        assert_eq!(list[0].activity_type.as_ref().unwrap().type_key, "cycling");
        assert_eq!(
            list[0].start_utc().unwrap().to_rfc3339(),
            "2024-09-20T08:12:32+00:00"
        );
        assert_eq!(list[1].start_utc(), None);
    }

    #[test]
    fn names_the_user() {
        let p: Profile =
            serde_json::from_str(r#"{"displayName": "abc123", "timeZone": "UTC"}"#).unwrap();
        assert_eq!(p.name(), Some("abc123"));
        let blank: Profile = serde_json::from_str(r#"{"displayName": " "}"#).unwrap();
        assert_eq!(blank.name(), None);
        assert_eq!(Profile::default().name(), None);
    }
}
