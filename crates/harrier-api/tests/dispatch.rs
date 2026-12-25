//! Commands called by name, as the app's IPC and the server's HTTP call
//! them.

use std::sync::Arc;

use harrier_api::commands::{dispatch, signatures, specta_functions};
use harrier_api::rpc::Reply;
use harrier_api::{Events, Host};
use harrier_service::chart_scripts::ChartScriptChange;
use harrier_service::jobs::JobProgress;
use serde_json::{Value, json};

struct NoEvents;

impl Events for NoEvents {
    fn job_progress(&self, _: JobProgress) {}
    fn chart_script_changed(&self, _: ChartScriptChange) {}
}

fn host() -> (tempfile::TempDir, Host) {
    let dir = tempfile::tempdir().unwrap();
    let host = Host::open(dir.path(), Arc::new(NoEvents)).unwrap();
    (dir, host)
}

fn call(host: &Host, name: &str, args: Value) -> Reply {
    call_as(host, None, name, args)
}

fn call_as(host: &Host, athlete: Option<i64>, name: &str, args: Value) -> Reply {
    dispatch(host, athlete, name, args)
        .expect("a command")
        .unwrap_or_else(|e| panic!("{name}: {}", e.message))
}

#[test]
fn the_app_backs_up_at_once_as_it_quits_when_asked_to() {
    let (_dir, host) = host();
    assert_eq!(host.back_up_now_on_close().unwrap(), None, "off");

    let backups = tempfile::tempdir().unwrap();
    call(
        &host,
        "set_backup_folder",
        json!({ "folder": backups.path() }),
    );
    call(
        &host,
        "set_backup_options",
        json!({ "backupOptions": { "on_close": true } }),
    );
    let made = host.back_up_now_on_close().unwrap().unwrap().path;
    assert_eq!(made.parent(), Some(backups.path()));
    assert!(made.join("harrier.db").is_file());
    let Reply::Json(status) = call(&host, "backup_status", json!({})) else {
        panic!("json");
    };
    assert_eq!(
        status["last"]["path"],
        json!(made.display().to_string()),
        "recorded"
    );

    call(
        &host,
        "set_backup_options",
        json!({ "backupOptions": { "on_close": true, "keep": 1 } }),
    );
    let next = host.back_up_now_on_close().unwrap().unwrap();
    assert_eq!(next.removed, [made.clone()], "only the most recent kept");
    assert!(!made.exists());
    let Reply::Json(status) = call(&host, "backup_status", json!({})) else {
        panic!("json");
    };
    assert_eq!(status["last"]["removed"], 1);
}

#[test]
fn commands_take_their_arguments_by_name() {
    let (_dir, host) = host();
    let set = call(
        &host,
        "settings_set",
        json!({ "key": "week_start", "value": "sun" }),
    );
    assert_eq!(set, Reply::Json(Value::Null));
    let got = call(&host, "settings_get", json!({ "key": "week_start" }));
    assert_eq!(got, Reply::Json(json!("sun")));
}

#[test]
fn arguments_are_camel_case() {
    let (_dir, host) = host();
    let Reply::Json(stats) = call(
        &host,
        "range_stats",
        json!({ "id": 1, "startS": 0.0, "endS": 10.0 }),
    ) else {
        panic!("JSON");
    };
    assert_eq!(stats["end_s"], json!(10.0));
}

#[test]
fn a_command_without_arguments_takes_null_or_an_empty_object() {
    let (_dir, host) = host();
    assert_eq!(
        call(&host, "seasons_list", Value::Null),
        Reply::Json(json!([]))
    );
    assert_eq!(
        call(&host, "seasons_list", json!({})),
        Reply::Json(json!([]))
    );
}

#[test]
fn missing_optional_arguments_are_none() {
    let (_dir, host) = host();
    assert_eq!(
        call(&host, "events_list", json!({})),
        Reply::Json(json!([]))
    );
}

#[test]
fn clients_open_their_own_athletes() {
    let (_dir, host) = host();
    let Reply::Json(me) = call(&host, "athletes_open", json!({})) else {
        panic!("JSON");
    };
    let me = me["id"].as_i64().unwrap();
    let Reply::Json(sam) = call(&host, "athletes_create", json!({ "name": "Sam" })) else {
        panic!("JSON");
    };
    let sam = sam["id"].as_i64().unwrap();

    // What one client adds for Sam, a client with the other athlete open
    // does not see.
    let event = json!({ "event": {
        "id": null, "date": "2026-06-01", "name": "Race", "kind": "race", "priority": "A",
        "sport": null, "activity_id": null, "notes": ""
    } });
    call_as(&host, Some(sam), "events_upsert", event);
    let events = |athlete| match call_as(&host, Some(athlete), "events_list", json!({})) {
        Reply::Json(v) => v.as_array().unwrap().len(),
        Reply::Bytes(_) => panic!("JSON"),
    };
    assert_eq!((events(sam), events(me)), (1, 0));

    // Opening an athlete makes them the one a new client opens.
    call_as(&host, Some(sam), "athletes_open", json!({}));
    let Reply::Json(opened) = call(&host, "athletes_open", json!({})) else {
        panic!("JSON");
    };
    assert_eq!(opened["name"], "Sam");

    let gone = dispatch(&host, Some(999), "events_list", json!({}))
        .unwrap()
        .unwrap_err()
        .message;
    assert!(gone.contains("no athlete 999"), "{gone}");
    call(&host, "athletes_delete", json!({ "id": sam }));
    assert!(
        dispatch(&host, Some(sam), "events_list", json!({}))
            .unwrap()
            .is_err()
    );
}

#[test]
fn wrong_arguments_are_an_error() {
    let (_dir, host) = host();
    let message = dispatch(&host, None, "settings_get", json!({}))
        .unwrap()
        .unwrap_err()
        .message;
    assert!(message.starts_with("invalid arguments"), "{message}");
}

#[test]
fn unknown_commands_are_none() {
    let (_dir, host) = host();
    assert!(dispatch(&host, None, "no_such_command", Value::Null).is_none());
}

#[test]
fn raw_commands_answer_in_bytes() {
    let (_dir, host) = host();
    let reply = call(&host, "resolve_requests_raw", json!({ "requests": [] }));
    assert!(matches!(reply, Reply::Bytes(_)));
}

#[test]
fn equipment_and_the_link_answer_by_name() {
    let (_dir, host) = host();
    let Reply::Json(bike) = call(
        &host,
        "create_equipment",
        json!({ "equipment": { "name": "Druid", "equipment_type": "mountain", "purchased_at": "2025-03-01T00:00:00Z" } }),
    ) else {
        panic!("JSON");
    };
    assert_eq!(bike["name"], "Druid");
    let duplicate = dispatch(
        &host,
        None,
        "create_equipment",
        json!({ "equipment": { "name": "druid" , "purchased_at": "2025-03-09T00:00:00Z" } }),
    )
    .unwrap()
    .unwrap_err()
    .message;
    assert!(duplicate.contains("already exists"), "{duplicate}");
    let rule = json!({ "kind": "sub_sport", "value": "mountain", "valid_from": null, "valid_until": null });
    call(
        &host,
        "create_equipment_rule",
        json!({ "equipment": bike["id"], "rule": rule }),
    );
    let Reply::Json(rules) = call(&host, "equipment_rules", json!({ "equipment": bike["id"] }))
    else {
        panic!("JSON");
    };
    assert_eq!(rules[0]["kind"], "sub_sport");
    assert_eq!(
        call(&host, "apply_equipment_rules", Value::Null),
        Reply::Json(json!(0))
    );

    let Reply::Json(status) = call(
        &host,
        "bike_link_set",
        json!({ "link": { "enabled": false, "url": "https://bm.example", "token": "secret",
            "settings": { "send": true, "receive": false, "batch_minutes": 15 } } }),
    ) else {
        panic!("JSON");
    };
    assert_eq!(status["token_set"], true);
    assert_eq!(status["options"]["token"], "");
    assert_eq!(
        status["directions"][1]["stopped_by"][1],
        "harrier does not receive"
    );
    assert_eq!(
        call(&host, "bike_conflicts", Value::Null),
        Reply::Json(json!([]))
    );
}

#[test]
fn every_typed_command_has_types_for_the_bindings() {
    const RAW: [&str; 2] = ["get_streams", "resolve_requests_raw"];
    let typed: Vec<String> = specta_functions(&mut specta::Types::default())
        .iter()
        .map(|f| f.name().to_string())
        .collect();
    let expected: Vec<String> = signatures()
        .map(|(name, _)| name.to_string())
        .filter(|name| !RAW.contains(&name.as_str()))
        .collect();
    assert_eq!(typed, expected);
}
