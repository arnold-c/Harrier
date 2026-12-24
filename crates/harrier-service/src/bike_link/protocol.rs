//! The bike maintenance link's protocol: what Harrier and bike maintenance
//! send each other, how a received bike choice is reconciled with
//! Harrier's, and the two-direction summary both apps show. Bike
//! maintenance's `docs/adr/0002-harrier-link.md` is the reference; it has
//! its own copy of these types (`src/link.rs`).

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use specta::Type;

/// This app's name in the protocol.
pub const APP: &str = "harrier";
/// The other app's.
pub const PEER: &str = "bikemaintenance";

/// One app's side of the link.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct LinkSettings {
    /// Offer this app's changes to the other.
    pub send: bool,
    /// Take the other app's changes.
    pub receive: bool,
    /// Send changes at once (0), or gathered every so many minutes.
    pub batch_minutes: u32,
    /// While receiving, ask before applying a change: it waits for review
    /// as a proposal instead of being written.
    #[serde(default)]
    pub review: bool,
}

impl Default for LinkSettings {
    fn default() -> Self {
        Self {
            send: true,
            receive: true,
            batch_minutes: 0,
            review: false,
        }
    }
}

impl LinkSettings {
    /// Whether received changes wait for review rather than apply.
    pub fn asks_first(&self) -> bool {
        self.receive && self.review
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Hello {
    pub app: String,
    pub settings: LinkSettings,
    /// Where an activity opens in Harrier, with `{id}` for its id.
    #[serde(default)]
    pub activity_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HelloReply {
    pub app: String,
    pub settings: LinkSettings,
}

/// A bike as the link sends it, named by its link id.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinkBike {
    pub link_id: String,
    pub name: String,
    #[serde(rename = "type", default)]
    pub bike_type: String,
    #[serde(default)]
    pub purchased_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub retired_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl LinkBike {
    pub fn start(&self) -> DateTime<Utc> {
        self.purchased_at.unwrap_or(self.created_at)
    }
}

/// How each app can find an activity: by its own id once matched, else by
/// its file (SHA-256 of the bytes and session index), else by time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActivityKey {
    #[serde(default)]
    pub harrier_id: Option<String>,
    #[serde(default)]
    pub bikemaintenance_id: Option<String>,
    #[serde(default)]
    pub file_hash: Option<String>,
    #[serde(default)]
    pub index: u32,
    pub started_at: DateTime<Utc>,
    /// Moving time.
    #[serde(default)]
    pub duration_s: f64,
    #[serde(default)]
    pub distance_m: Option<f64>,
}

/// Harrier's summary of an activity, for bike maintenance's reviews.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub name: String,
    pub started_at: DateTime<Utc>,
    #[serde(default)]
    pub distance_m: Option<f64>,
    #[serde(default)]
    pub moving_s: f64,
    #[serde(default)]
    pub avg_speed_mps: Option<f64>,
    #[serde(default)]
    pub avg_hr: Option<f64>,
    #[serde(default)]
    pub avg_power: Option<f64>,
    #[serde(default)]
    pub sub_sport: Option<String>,
    #[serde(default)]
    pub device: Option<String>,
}

/// An activity's bike as the sender has it, with the bike both apps last
/// agreed on (`base`, when known).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Assignment {
    pub activity: ActivityKey,
    pub bike: Option<String>,
    #[serde(default)]
    pub base_known: bool,
    #[serde(default)]
    pub base: Option<String>,
    pub set_at: DateTime<Utc>,
    #[serde(default)]
    pub set_by: String,
    #[serde(default)]
    pub summary: Option<Summary>,
}

/// What became of a received activity's bike.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum Outcome {
    Applied,
    Agreed,
    /// The receiver has another bike, chosen independently.
    Conflict {
        bike: Option<String>,
        set_at: Option<DateTime<Utc>>,
        #[serde(default)]
        set_by: String,
    },
    /// The receiver asks first: the change waits for review there, and the
    /// sender holds the activity until the receiver decides.
    Proposed,
    Unmatched,
    UnknownBike,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AssignmentResult {
    pub activity: ActivityKey,
    /// The bike that was sent.
    pub sent: Option<String>,
    #[serde(flatten)]
    pub outcome: Outcome,
    #[serde(default)]
    pub summary: Option<Summary>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum BikeOutcome {
    Created,
    Updated,
    Linked { former_link_id: String },
    Dismissed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BikeResult {
    pub link_id: String,
    pub updated_at: DateTime<Utc>,
    #[serde(flatten)]
    pub outcome: BikeOutcome,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Changes {
    #[serde(default)]
    pub bikes: Vec<LinkBike>,
    #[serde(default)]
    pub assignments: Vec<Assignment>,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.bikes.is_empty() && self.assignments.is_empty()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Results {
    #[serde(default)]
    pub bikes: Vec<BikeResult>,
    #[serde(default)]
    pub assignments: Vec<AssignmentResult>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Pull {
    #[serde(flatten)]
    pub changes: Changes,
    #[serde(default)]
    pub next_batch_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Apply,
    Agree,
    Conflict,
}

/// Reconciles a received bike (`incoming`, sent with `base`) with this
/// app's (`local`). `decided` says whether anything ever set the local
/// bike.
pub fn decide(
    local: Option<&str>,
    decided: bool,
    incoming: Option<&str>,
    base_known: bool,
    base: Option<&str>,
) -> Decision {
    if local == incoming {
        Decision::Agree
    } else if (base_known && base == local) || (local.is_none() && !decided) {
        Decision::Apply
    } else {
        Decision::Conflict
    }
}

/// Changes flow one way when the sender sends and the receiver receives.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Direction {
    /// `harrier` or `bikemaintenance`.
    pub from: String,
    pub to: String,
    /// `None` until the other app has reported its settings.
    pub sends: Option<bool>,
    pub receives: Option<bool>,
    /// Whether the receiver asks before applying changes.
    pub asks: Option<bool>,
    pub batch_minutes: Option<u32>,
    pub flows: bool,
    /// Which setting stops it, such as `bikemaintenance does not receive`.
    pub stopped_by: Vec<String>,
}

fn direction(
    from: &str,
    to: &str,
    sender: Option<&LinkSettings>,
    receiver: Option<&LinkSettings>,
) -> Direction {
    let mut stopped_by = Vec::new();
    match sender.map(|s| s.send) {
        Some(false) => stopped_by.push(format!("{from} does not send")),
        None => stopped_by.push(format!("{from} has not connected")),
        Some(true) => {}
    }
    match receiver.map(|r| r.receive) {
        Some(false) => stopped_by.push(format!("{to} does not receive")),
        None => stopped_by.push(format!("{to} has not connected")),
        Some(true) => {}
    }
    stopped_by.dedup();
    Direction {
        from: from.into(),
        to: to.into(),
        sends: sender.map(|s| s.send),
        receives: receiver.map(|r| r.receive),
        asks: receiver.map(LinkSettings::asks_first),
        batch_minutes: sender.map(|s| s.batch_minutes),
        flows: stopped_by.is_empty(),
        stopped_by,
    }
}

/// Both directions, this app's first.
pub fn directions(own: &LinkSettings, peer: Option<&LinkSettings>) -> [Direction; 2] {
    [
        direction(APP, PEER, Some(own), peer),
        direction(PEER, APP, peer, Some(own)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn received_bikes_apply_over_the_agreed_bike_and_conflict_with_other_choices() {
        use Decision::*;
        assert_eq!(decide(Some("a"), true, Some("a"), true, Some("b")), Agree);
        assert_eq!(decide(Some("a"), true, Some("b"), true, Some("a")), Apply);
        assert_eq!(decide(None, false, Some("b"), false, None), Apply);
        assert_eq!(
            decide(Some("c"), true, Some("b"), true, Some("a")),
            Conflict
        );
        assert_eq!(decide(None, true, Some("b"), false, None), Conflict);
    }

    #[test]
    fn directions_say_which_setting_stops_them() {
        let own = LinkSettings::default();
        let peer = LinkSettings {
            send: false,
            receive: true,
            batch_minutes: 0,
            review: true,
        };
        let [out, back] = directions(&own, Some(&peer));
        assert!(out.flows);
        assert_eq!(out.asks, Some(true));
        assert_eq!(back.stopped_by, ["bikemaintenance does not send"]);
        let [out, _] = directions(&own, None);
        assert_eq!(out.stopped_by, ["bikemaintenance has not connected"]);
    }

    /// The JSON bike maintenance's tests read (`tests/link.rs` there), so
    /// the two copies of the protocol stay compatible.
    pub const PUSH_JSON: &str = r#"{"bikes":[{"link_id":"h-1","name":"Druid","type":"mountain","purchased_at":"2025-03-01T00:00:00Z","retired_at":null,"created_at":"2025-03-01T00:00:00Z","updated_at":"2026-01-01T00:00:00Z"}],"assignments":[{"activity":{"harrier_id":"7","bikemaintenance_id":null,"file_hash":"abc","index":0,"started_at":"2026-01-10T09:00:00Z","duration_s":3500.0,"distance_m":30100.0},"bike":"h-1","base_known":false,"base":null,"set_at":"2026-02-01T11:00:00Z","set_by":"user","summary":{"name":"Morning Ride","started_at":"2026-01-10T09:00:00Z","distance_m":30100.0,"moving_s":3500.0,"avg_speed_mps":8.6,"avg_hr":141.0,"avg_power":210.0,"sub_sport":"mountain","device":"Edge 840"}}]}"#;

    #[test]
    fn changes_travel_as_bike_maintenance_reads_them() {
        let at = |s: &str| s.parse::<DateTime<Utc>>().unwrap();
        let changes = Changes {
            bikes: vec![LinkBike {
                link_id: "h-1".into(),
                name: "Druid".into(),
                bike_type: "mountain".into(),
                purchased_at: Some(at("2025-03-01T00:00:00Z")),
                retired_at: None,
                created_at: at("2025-03-01T00:00:00Z"),
                updated_at: at("2026-01-01T00:00:00Z"),
            }],
            assignments: vec![Assignment {
                activity: ActivityKey {
                    harrier_id: Some("7".into()),
                    bikemaintenance_id: None,
                    file_hash: Some("abc".into()),
                    index: 0,
                    started_at: at("2026-01-10T09:00:00Z"),
                    duration_s: 3500.0,
                    distance_m: Some(30100.0),
                },
                bike: Some("h-1".into()),
                base_known: false,
                base: None,
                set_at: at("2026-02-01T11:00:00Z"),
                set_by: "user".into(),
                summary: Some(Summary {
                    name: "Morning Ride".into(),
                    started_at: at("2026-01-10T09:00:00Z"),
                    distance_m: Some(30100.0),
                    moving_s: 3500.0,
                    avg_speed_mps: Some(8.6),
                    avg_hr: Some(141.0),
                    avg_power: Some(210.0),
                    sub_sport: Some("mountain".into()),
                    device: Some("Edge 840".into()),
                }),
            }],
        };
        assert_eq!(serde_json::to_string(&changes).unwrap(), PUSH_JSON);
        // And bike maintenance's answers read back.
        let results: Results = serde_json::from_str(
            r#"{"bikes":[{"link_id":"h-1","updated_at":"2026-01-01T00:00:00Z","outcome":"linked","former_link_id":"b-1"}],
                "assignments":[{"activity":{"harrier_id":"7","started_at":"2026-01-10T09:00:00Z"},"sent":"h-1",
                  "outcome":"conflict","bike":"b-2","set_at":null,"set_by":"user","summary":null}]}"#,
        )
        .unwrap();
        assert_eq!(
            results.bikes[0].outcome,
            BikeOutcome::Linked {
                former_link_id: "b-1".into()
            }
        );
        assert!(
            matches!(&results.assignments[0].outcome, Outcome::Conflict { bike: Some(b), .. } if b == "b-2")
        );
    }
}
