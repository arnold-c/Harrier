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
    dispatch(host, name, args)
        .expect("a command")
        .unwrap_or_else(|e| panic!("{name}: {}", e.message))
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
fn wrong_arguments_are_an_error() {
    let (_dir, host) = host();
    let message = dispatch(&host, "settings_get", json!({}))
        .unwrap()
        .unwrap_err()
        .message;
    assert!(message.starts_with("invalid arguments"), "{message}");
}

#[test]
fn unknown_commands_are_none() {
    let (_dir, host) = host();
    assert!(dispatch(&host, "no_such_command", Value::Null).is_none());
}

#[test]
fn raw_commands_answer_in_bytes() {
    let (_dir, host) = host();
    let reply = call(&host, "resolve_requests_raw", json!({ "requests": [] }));
    assert!(matches!(reply, Reply::Bytes(_)));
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
