//! The link against a stand-in bike maintenance server that follows the
//! protocol: it records what Harrier pushes and acknowledges, and offers
//! what each test queues.

use std::sync::Mutex;

use chrono::{DateTime, Utc};
use harrier_core::{ActivityId, NewActivity, SourceFormat, Sport};
use harrier_store::activities;
use harrier_store::equipment::EquipmentInput;

use super::protocol::{
    ActivityKey, Assignment, AssignmentResult, BikeOutcome, BikeResult, Changes, HelloReply,
    LinkBike, LinkSettings, Outcome, Pull, Results,
};
use super::*;

#[derive(Default)]
struct FakeBikeMaintenance {
    settings: Mutex<LinkSettings>,
    hellos: Mutex<Vec<protocol::Hello>>,
    pushed: Mutex<Vec<Changes>>,
    /// How it answers each pushed assignment; applied by default.
    answer: Mutex<Option<Outcome>>,
    queued: Mutex<Changes>,
    acks: Mutex<Vec<Results>>,
}

impl FakeBikeMaintenance {
    fn new() -> Self {
        Self {
            settings: Mutex::new(LinkSettings::default()),
            ..Self::default()
        }
    }

    fn pushed(&self) -> Vec<Changes> {
        std::mem::take(&mut self.pushed.lock().unwrap())
    }

    fn acks(&self) -> Vec<Results> {
        std::mem::take(&mut self.acks.lock().unwrap())
    }
}

impl LinkTransport for FakeBikeMaintenance {
    fn call(
        &self,
        method: Method,
        url: &str,
        token: &str,
        body: Option<Vec<u8>>,
    ) -> std::result::Result<(u16, Vec<u8>), String> {
        if token != "secret" {
            return Ok((401, br#"{"error":"wrong token"}"#.to_vec()));
        }
        let json = |v: &dyn erased::Json| Ok((200, v.bytes()));
        let path = url.trim_start_matches("https://bm.example");
        let settings = *self.settings.lock().unwrap();
        match (method, path) {
            (Method::Post, "/api/link/hello") => {
                self.hellos
                    .lock()
                    .unwrap()
                    .push(serde_json::from_slice(&body.unwrap()).unwrap());
                json(&HelloReply {
                    app: "bikemaintenance".into(),
                    settings,
                })
            }
            (Method::Post, "/api/link/push") => {
                if !settings.receive {
                    return Ok((
                        403,
                        br#"{"error":"bike maintenance does not receive"}"#.to_vec(),
                    ));
                }
                let changes: Changes = serde_json::from_slice(&body.unwrap()).unwrap();
                let answer = self
                    .answer
                    .lock()
                    .unwrap()
                    .clone()
                    .unwrap_or(Outcome::Applied);
                let results = Results {
                    bikes: changes
                        .bikes
                        .iter()
                        .map(|b| BikeResult {
                            link_id: b.link_id.clone(),
                            updated_at: b.updated_at,
                            outcome: BikeOutcome::Created,
                        })
                        .collect(),
                    assignments: changes
                        .assignments
                        .iter()
                        .map(|a| AssignmentResult {
                            activity: ActivityKey {
                                bikemaintenance_id: Some(format!(
                                    "bm-{}",
                                    a.activity.harrier_id.as_deref().unwrap()
                                )),
                                ..a.activity.clone()
                            },
                            sent: a.bike.clone(),
                            outcome: answer.clone(),
                            summary: None,
                        })
                        .collect(),
                };
                self.pushed.lock().unwrap().push(changes);
                json(&results)
            }
            (Method::Get, "/api/link/pull") => {
                let changes = if settings.send {
                    std::mem::take(&mut *self.queued.lock().unwrap())
                } else {
                    Changes::default()
                };
                json(&Pull {
                    changes,
                    next_batch_at: None,
                })
            }
            (Method::Post, "/api/link/ack") => {
                self.acks
                    .lock()
                    .unwrap()
                    .push(serde_json::from_slice(&body.unwrap()).unwrap());
                Ok((204, Vec::new()))
            }
            _ => Ok((404, Vec::new())),
        }
    }
}

mod erased {
    pub trait Json {
        fn bytes(&self) -> Vec<u8>;
    }
    impl<T: serde::Serialize> Json for T {
        fn bytes(&self) -> Vec<u8> {
            serde_json::to_vec(self).unwrap()
        }
    }
}

fn at(s: &str) -> DateTime<Utc> {
    s.parse().unwrap()
}

fn linked() -> (tempfile::TempDir, Library) {
    let dir = tempfile::tempdir().unwrap();
    let lib = Library::open(dir.path()).unwrap();
    lib.set_bike_link_options(&BikeLinkOptions {
        enabled: true,
        url: "https://bm.example/".into(),
        token: "secret".into(),
        settings: LinkSettings::default(),
    })
    .unwrap();
    (dir, lib)
}

fn ride(lib: &Library, hash: &str, start: &str) -> ActivityId {
    let a = NewActivity {
        athlete_id: lib.athlete(),
        start_utc: at(start),
        tz_offset_s: 0,
        sport: Sport::Bike,
        sub_sport: Some("mountain".into()),
        custom_sport: None,
        name: "Morning Ride".into(),
        duration_s: 3700.0,
        moving_s: 3600.0,
        distance_m: Some(30_000.0),
        ascent_m: None,
        device: Some("Edge 840".into()),
        format: SourceFormat::Fit,
        file_hash: Some(hash.into()),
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
    };
    activities::insert(&lib.conn(), &a).unwrap()
}

/// The activity's bike.
fn bike_of(lib: &Library, id: harrier_core::ActivityId) -> Option<harrier_core::EquipmentId> {
    harrier_store::equipment::bike_slot(&lib.conn(), id)
        .unwrap()
        .equipment_id
}

fn bike(lib: &Library, name: &str) -> harrier_core::Equipment {
    lib.create_equipment(&EquipmentInput {
        name: name.into(),
        equipment_type: "mountain".into(),
        purchased_at: Some(at("2024-01-01T00:00:00Z")),
        ..EquipmentInput::default()
    })
    .unwrap()
}

fn bm_bike(link_id: &str, name: &str) -> LinkBike {
    LinkBike {
        link_id: link_id.into(),
        name: name.into(),
        bike_type: "road".into(),
        purchased_at: Some(at("2024-06-01T00:00:00Z")),
        retired_at: None,
        created_at: at("2024-06-01T00:00:00Z"),
        updated_at: at("2026-01-01T00:00:00Z"),
    }
}

fn bm_assignment(
    hash: &str,
    start: &str,
    bike: Option<&str>,
    base: Option<Option<&str>>,
) -> Assignment {
    Assignment {
        activity: ActivityKey {
            harrier_id: None,
            bikemaintenance_id: Some(format!("bm-{hash}")),
            file_hash: Some(hash.into()),
            index: 0,
            started_at: at(start),
            duration_s: 3550.0,
            distance_m: Some(30_000.0),
        },
        bike: bike.map(str::to_string),
        base_known: base.is_some(),
        base: base.flatten().map(str::to_string),
        set_at: at("2026-02-01T10:00:00Z"),
        set_by: "user".into(),
        summary: None,
    }
}

#[test]
fn syncing_needs_the_link_set_up_and_the_right_token() {
    let dir = tempfile::tempdir().unwrap();
    let lib = Library::open(dir.path()).unwrap();
    let bm = FakeBikeMaintenance::new();
    assert!(lib.sync_bike_link(&bm).is_err());
    lib.set_bike_link_options(&BikeLinkOptions {
        enabled: true,
        url: "https://bm.example".into(),
        token: "wrong".into(),
        ..BikeLinkOptions::default()
    })
    .unwrap();
    let error = lib.sync_bike_link(&bm).unwrap_err().to_string();
    assert!(error.contains("token"), "{error}");
    assert_eq!(lib.bike_link_status().unwrap().last_error, Some(error));
    assert!(
        lib.set_bike_link_options(&BikeLinkOptions {
            url: "bm.example".into(),
            ..BikeLinkOptions::default()
        })
        .is_err()
    );
}

#[test]
fn a_blank_token_keeps_the_kept_one_and_status_never_shows_it() {
    let (_dir, lib) = linked();
    let mut options = lib.bike_link_options().unwrap();
    options.token = String::new();
    options.settings.batch_minutes = 30;
    lib.set_bike_link_options(&options).unwrap();
    assert_eq!(lib.bike_link_options().unwrap().token, "secret");
    let status = lib.bike_link_status().unwrap();
    assert!(status.token_set);
    assert_eq!(status.options.token, "");
    assert_eq!(status.options.url, "https://bm.example");
    assert_eq!(
        status.directions[0].stopped_by,
        ["bikemaintenance has not connected"]
    );
}

#[test]
fn harriers_bikes_and_choices_are_pushed_once_with_their_base() {
    let (_dir, lib) = linked();
    // Served by harrier-server, whose address bike maintenance links to.
    lib.set_served_at("https://harrier.example/");
    let bm = FakeBikeMaintenance::new();
    let druid = bike(&lib, "Druid");
    let id = ride(&lib, "hash-1", "2026-01-10T09:00:00Z");
    lib.set_activity_equipment(&[id], harrier_core::BIKE_CATEGORY, Some(druid.id))
        .unwrap();

    lib.sync_bike_link(&bm).unwrap();
    let hello = bm.hellos.lock().unwrap().pop().unwrap();
    assert_eq!(
        hello.activity_url.as_deref(),
        Some("https://harrier.example/?activity={id}")
    );
    assert_eq!(
        lib.bike_link_status().unwrap().harrier_url.as_deref(),
        Some("https://harrier.example")
    );
    let pushed = bm.pushed();
    assert_eq!(pushed.len(), 1);
    assert_eq!(pushed[0].bikes[0].link_id, druid.link_id);
    let sent = &pushed[0].assignments[0];
    assert_eq!(sent.bike.as_deref(), Some(druid.link_id.as_str()));
    assert!(!sent.base_known);
    assert_eq!(sent.activity.file_hash.as_deref(), Some("hash-1"));
    assert_eq!(sent.activity.duration_s, 3600.0, "moving time");
    assert_eq!(
        sent.summary.as_ref().unwrap().device.as_deref(),
        Some("Edge 840")
    );

    // Acknowledged: nothing to send until something changes.
    lib.sync_bike_link(&bm).unwrap();
    assert!(bm.pushed().is_empty());
    let paddy = bike(&lib, "Paddy");
    lib.set_activity_equipment(&[id], harrier_core::BIKE_CATEGORY, Some(paddy.id))
        .unwrap();
    lib.sync_bike_link(&bm).unwrap();
    let pushed = bm.pushed();
    let sent = &pushed[0].assignments[0];
    assert_eq!(
        (sent.base_known, sent.base.as_deref()),
        (true, Some(druid.link_id.as_str()))
    );
    assert_eq!(
        sent.activity.bikemaintenance_id.as_deref(),
        Some(format!("bm-{id}").as_str())
    );
}

#[test]
fn nothing_is_pushed_when_either_side_says_no() {
    let (_dir, lib) = linked();
    let bm = FakeBikeMaintenance::new();
    bike(&lib, "Druid");
    *bm.settings.lock().unwrap() = LinkSettings {
        receive: false,
        ..LinkSettings::default()
    };
    lib.sync_bike_link(&bm).unwrap();
    assert!(bm.pushed().is_empty());
    let status = lib.bike_link_status().unwrap();
    assert!(!status.directions[0].flows);
    assert_eq!(
        status.directions[0].stopped_by,
        ["bikemaintenance does not receive"]
    );

    *bm.settings.lock().unwrap() = LinkSettings::default();
    let mut options = lib.bike_link_options().unwrap();
    options.settings.send = false;
    lib.set_bike_link_options(&options).unwrap();
    lib.sync_bike_link(&bm).unwrap();
    assert!(bm.pushed().is_empty());
    assert!(!lib.bike_link_sends_at_once());
}

#[test]
fn batches_wait_for_their_interval() {
    let (_dir, lib) = linked();
    let bm = FakeBikeMaintenance::new();
    let mut options = lib.bike_link_options().unwrap();
    options.settings.batch_minutes = 60;
    lib.set_bike_link_options(&options).unwrap();
    bike(&lib, "Druid");
    lib.sync_bike_link(&bm).unwrap();
    assert_eq!(bm.pushed().len(), 1);
    bike(&lib, "Paddy");
    lib.sync_bike_link(&bm).unwrap();
    assert!(bm.pushed().is_empty(), "the next batch is not due");
    let mut state = lib.link_state().unwrap();
    state.last_push = Some(Utc::now() - chrono::Duration::minutes(61));
    lib.set_link_state(&state).unwrap();
    lib.sync_bike_link(&bm).unwrap();
    assert_eq!(bm.pushed()[0].bikes.len(), 1);
}

#[test]
fn bike_maintenances_bikes_and_choices_arrive_and_are_answered() {
    let (_dir, lib) = linked();
    let bm = FakeBikeMaintenance::new();
    let id = ride(&lib, "hash-1", "2026-01-10T09:00:00Z");
    *bm.queued.lock().unwrap() = Changes {
        bikes: vec![bm_bike("b-1", "Boardman")],
        assignments: vec![bm_assignment(
            "hash-1",
            "2026-01-10T09:00:00Z",
            Some("b-1"),
            None,
        )],
    };
    let report = lib.sync_bike_link(&bm).unwrap();
    assert_eq!(report.pulled, 2);
    let boardman = lib.equipment().unwrap().pop().unwrap();
    assert!(
        boardman.review,
        "bikes from bike maintenance wait for review"
    );
    assert_eq!(bike_of(&lib, id), Some(boardman.id));
    let ack = bm.acks().pop().unwrap();
    assert_eq!(ack.bikes[0].outcome, BikeOutcome::Created);
    assert_eq!(ack.assignments[0].outcome, Outcome::Applied);
    let summary = ack.assignments[0].summary.as_ref().unwrap();
    assert_eq!(summary.name, "Morning Ride");
    // Taken from bike maintenance, so not sent back.
    lib.sync_bike_link(&bm).unwrap();
    assert!(bm.pushed().is_empty());
    assert_eq!(lib.bike_link_status().unwrap().counts.bikes_to_review, 1);
    lib.accept_equipment(boardman.id).unwrap();
    assert!(!lib.equipment().unwrap()[0].review);
}

#[test]
fn a_bike_maintenance_bike_like_an_unlinked_one_here_is_linked_to_it() {
    let (_dir, lib) = linked();
    let mut options = lib.bike_link_options().unwrap();
    options.settings.send = false;
    lib.set_bike_link_options(&options).unwrap();
    let bm = FakeBikeMaintenance::new();
    let local = lib
        .create_equipment(&EquipmentInput {
            name: "boardman".into(),
            purchased_at: Some(at("2024-06-10T00:00:00Z")),
            ..EquipmentInput::default()
        })
        .unwrap();
    *bm.queued.lock().unwrap() = Changes {
        bikes: vec![bm_bike("b-1", "Boardman")],
        assignments: vec![],
    };
    lib.sync_bike_link(&bm).unwrap();
    let bikes = lib.equipment().unwrap();
    assert_eq!(bikes.len(), 1);
    assert_eq!(bikes[0].id, local.id);
    assert_eq!(bikes[0].link_id, "b-1");
    assert!(!bikes[0].review);
    assert_eq!(
        bm.acks().pop().unwrap().bikes[0].outcome,
        BikeOutcome::Linked {
            former_link_id: local.link_id
        }
    );
}

#[test]
fn different_choices_conflict_until_resolved_here() {
    let (_dir, lib) = linked();
    let bm = FakeBikeMaintenance::new();
    let druid = bike(&lib, "Druid");
    let id = ride(&lib, "hash-1", "2026-01-10T09:00:00Z");
    lib.set_activity_equipment(&[id], harrier_core::BIKE_CATEGORY, Some(druid.id))
        .unwrap();
    let mut options = lib.bike_link_options().unwrap();
    options.settings.send = false;
    lib.set_bike_link_options(&options).unwrap();
    *bm.queued.lock().unwrap() = Changes {
        bikes: vec![bm_bike("b-1", "Boardman")],
        assignments: vec![bm_assignment(
            "hash-1",
            "2026-01-10T09:00:30Z",
            Some("b-1"),
            None,
        )],
    };
    let report = lib.sync_bike_link(&bm).unwrap();
    assert_eq!(report.conflicts, 1);
    assert_eq!(bike_of(&lib, id), Some(druid.id), "nothing overwritten");
    let ack = bm.acks().pop().unwrap();
    match &ack.assignments[0].outcome {
        Outcome::Conflict { bike, set_by, .. } => {
            assert_eq!(bike.as_deref(), Some(druid.link_id.as_str()));
            assert_eq!(set_by, "user");
        }
        other => panic!("{other:?}"),
    }
    let conflicts = lib.bike_conflicts().unwrap();
    assert_eq!(conflicts.len(), 1);
    let boardman = lib
        .equipment()
        .unwrap()
        .into_iter()
        .find(|b| b.review)
        .unwrap();
    assert_eq!(conflicts[0].bikemaintenance_bike_id, Some(boardman.id));

    // Keeping bike maintenance's bike, confirmed to it on the next push.
    lib.resolve_bike_conflict(id, Keep::Bikemaintenance)
        .unwrap();
    assert_eq!(bike_of(&lib, id), Some(boardman.id));
    assert!(lib.bike_conflicts().unwrap().is_empty());
    options.settings.send = true;
    lib.set_bike_link_options(&options).unwrap();
    lib.sync_bike_link(&bm).unwrap();
    let pushed = bm.pushed();
    let sent = pushed[0]
        .assignments
        .iter()
        .find(|a| a.activity.harrier_id == Some(id.to_string()))
        .unwrap();
    assert_eq!(
        (sent.bike.as_deref(), sent.base.as_deref()),
        (Some("b-1"), Some("b-1"))
    );
}

#[test]
fn conflicts_bike_maintenance_finds_in_a_push_are_listed_here_too() {
    let (_dir, lib) = linked();
    let bm = FakeBikeMaintenance::new();
    let druid = bike(&lib, "Druid");
    let id = ride(&lib, "hash-1", "2026-01-10T09:00:00Z");
    lib.set_activity_equipment(&[id], harrier_core::BIKE_CATEGORY, Some(druid.id))
        .unwrap();
    *bm.answer.lock().unwrap() = Some(Outcome::Conflict {
        bike: Some("b-9".into()),
        set_at: Some(at("2026-01-20T00:00:00Z")),
        set_by: "rule".into(),
    });
    lib.sync_bike_link(&bm).unwrap();
    assert_eq!(bm.pushed().len(), 1);
    let conflicts = lib.bike_conflicts().unwrap();
    assert_eq!(conflicts[0].bikemaintenance_set_by, "rule");
    assert!(conflicts[0].bikemaintenance_has_bike);
    assert_eq!(conflicts[0].bikemaintenance_bike_id, None, "not here yet");
    assert!(
        lib.resolve_bike_conflict(id, Keep::Bikemaintenance)
            .is_err()
    );
    // Keeping Harrier's bike sends it over bike maintenance's.
    *bm.answer.lock().unwrap() = None;
    lib.resolve_bike_conflict(id, Keep::Harrier).unwrap();
    lib.sync_bike_link(&bm).unwrap();
    let pushed = bm.pushed();
    let sent = &pushed[0].assignments[0];
    assert_eq!(
        (sent.bike.as_deref(), sent.base.as_deref()),
        (Some(druid.link_id.as_str()), Some("b-9"))
    );
}

#[test]
fn unmatched_rides_wait_an_hour() {
    let (_dir, lib) = linked();
    let bm = FakeBikeMaintenance::new();
    let druid = bike(&lib, "Druid");
    let id = ride(&lib, "hash-1", "2026-01-10T09:00:00Z");
    lib.set_activity_equipment(&[id], harrier_core::BIKE_CATEGORY, Some(druid.id))
        .unwrap();
    *bm.answer.lock().unwrap() = Some(Outcome::Unmatched);
    lib.sync_bike_link(&bm).unwrap();
    assert_eq!(bm.pushed().len(), 1);
    lib.sync_bike_link(&bm).unwrap();
    assert!(bm.pushed().is_empty());
    lib.conn()
        .execute(
            "UPDATE bike_link_activity SET unmatched_at = unmatched_at - 3700 WHERE activity_id = ?1",
            [id],
        )
        .unwrap();
    lib.sync_bike_link(&bm).unwrap();
    assert_eq!(bm.pushed().len(), 1);
}

fn ask_first(lib: &Library) {
    let mut options = lib.bike_link_options().unwrap();
    options.settings.review = true;
    lib.set_bike_link_options(&options).unwrap();
}

#[test]
fn asking_first_turns_bike_maintenances_changes_into_proposals() {
    let (_dir, lib) = linked();
    ask_first(&lib);
    let bm = FakeBikeMaintenance::new();
    let id = ride(&lib, "hash-1", "2026-01-10T09:00:00Z");
    *bm.queued.lock().unwrap() = Changes {
        bikes: vec![bm_bike("b-1", "Boardman")],
        assignments: vec![bm_assignment(
            "hash-1",
            "2026-01-10T09:00:00Z",
            Some("b-1"),
            None,
        )],
    };
    lib.sync_bike_link(&bm).unwrap();
    assert_eq!(bike_of(&lib, id), None, "nothing written yet");
    let ack = bm.acks().pop().unwrap();
    assert_eq!(ack.assignments[0].outcome, Outcome::Proposed);
    let review = lib.bike_conflicts().unwrap();
    assert_eq!(review[0].kind, ReviewKind::Proposal);
    let status = lib.bike_link_status().unwrap();
    assert_eq!((status.counts.proposals, status.counts.conflicts), (1, 0));
    assert_eq!(status.directions[1].asks, Some(true));

    // Accepting takes bike maintenance's bike and confirms it.
    assert_eq!(
        lib.resolve_bike_proposals(Keep::Bikemaintenance).unwrap(),
        1
    );
    let boardman = lib.equipment().unwrap().pop().unwrap();
    assert_eq!(bike_of(&lib, id), Some(boardman.id));
    lib.sync_bike_link(&bm).unwrap();
    let pushed = bm.pushed();
    let sent = &pushed[0].assignments[0];
    assert_eq!(
        (sent.bike.as_deref(), sent.base.as_deref()),
        (Some("b-1"), Some("b-1"))
    );
}

#[test]
fn declining_a_proposal_leaves_both_apps_as_they_are() {
    let (_dir, lib) = linked();
    ask_first(&lib);
    let bm = FakeBikeMaintenance::new();
    let id = ride(&lib, "hash-1", "2026-01-10T09:00:00Z");
    *bm.queued.lock().unwrap() = Changes {
        bikes: vec![bm_bike("b-1", "Boardman")],
        assignments: vec![bm_assignment(
            "hash-1",
            "2026-01-10T09:00:00Z",
            Some("b-1"),
            None,
        )],
    };
    lib.sync_bike_link(&bm).unwrap();
    bm.pushed();
    lib.resolve_bike_conflict(id, Keep::Harrier).unwrap();
    assert_eq!(bike_of(&lib, id), None);
    assert!(lib.bike_conflicts().unwrap().is_empty());
    lib.sync_bike_link(&bm).unwrap();
    assert!(bm.pushed().iter().all(|c| c.assignments.is_empty()));
}

#[test]
fn activities_bike_maintenance_is_deciding_on_are_held_until_they_change() {
    let (_dir, lib) = linked();
    let bm = FakeBikeMaintenance::new();
    let druid = bike(&lib, "Druid");
    let id = ride(&lib, "hash-1", "2026-01-10T09:00:00Z");
    lib.set_activity_equipment(&[id], harrier_core::BIKE_CATEGORY, Some(druid.id))
        .unwrap();
    *bm.answer.lock().unwrap() = Some(Outcome::Proposed);
    lib.sync_bike_link(&bm).unwrap();
    assert_eq!(bm.pushed().len(), 1);
    lib.sync_bike_link(&bm).unwrap();
    assert!(
        bm.pushed().is_empty(),
        "held while bike maintenance decides"
    );
    let paddy = bike(&lib, "Paddy");
    lib.set_activity_equipment(&[id], harrier_core::BIKE_CATEGORY, Some(paddy.id))
        .unwrap();
    lib.sync_bike_link(&bm).unwrap();
    let pushed = bm.pushed();
    assert_eq!(
        pushed[0].assignments[0].bike.as_deref(),
        Some(paddy.link_id.as_str())
    );
}

#[test]
fn the_syncer_syncs_when_nudged() {
    let (_dir, lib) = linked();
    let lib = Arc::new(lib);
    bike(&lib, "Druid");
    let bm = Arc::new(FakeBikeMaintenance::new());
    struct Shared(Arc<FakeBikeMaintenance>);
    impl LinkTransport for Shared {
        fn call(
            &self,
            m: Method,
            u: &str,
            t: &str,
            b: Option<Vec<u8>>,
        ) -> std::result::Result<(u16, Vec<u8>), String> {
            self.0.call(m, u, t, b)
        }
    }
    let syncer = Syncer::start_every(
        lib.clone(),
        Box::new(Shared(bm.clone())),
        std::time::Duration::from_secs(3600),
    );
    syncer.nudge();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while bm.pushed.lock().unwrap().is_empty() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    drop(syncer);
    assert_eq!(bm.pushed().len(), 1);
}
