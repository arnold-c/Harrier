//! The server over real HTTP, with a plain TCP client.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

use harrier_server::{Config, Server, Ui};
use serde_json::{Value, json};

const ORIGIN: &str = "https://harrier.example.com";

struct Running {
    server: Server,
    _library: tempfile::TempDir,
    _ui: tempfile::TempDir,
}

fn start() -> Running {
    let library = tempfile::tempdir().unwrap();
    let ui = tempfile::tempdir().unwrap();
    std::fs::write(
        ui.path().join("index.html"),
        "<html><head></head><body></body></html>",
    )
    .unwrap();
    let server = Server::start(Config {
        library: library.path().to_path_buf(),
        listen: "127.0.0.1:0".parse().unwrap(),
        origins: vec![ORIGIN.to_string()],
        ui: Some(Ui::Folder(ui.path().to_path_buf())),
    })
    .unwrap();
    Running {
        server,
        _library: library,
        _ui: ui,
    }
}

struct Reply {
    status: u16,
    headers: String,
    body: Vec<u8>,
}

impl Reply {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap()
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers.lines().find_map(|line| {
            let (k, v) = line.split_once(':')?;
            k.eq_ignore_ascii_case(name).then(|| v.trim())
        })
    }
}

fn request(addr: SocketAddr, head: &str, body: &[u8]) -> Reply {
    let mut stream = TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .unwrap();
    write!(
        stream,
        "{head}\r\nHost: {addr}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .unwrap();
    stream.write_all(body).unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let headers = String::from_utf8(raw[..split].to_vec()).unwrap();
    let status = headers.split(' ').nth(1).unwrap().parse().unwrap();
    Reply {
        status,
        headers,
        body: raw[split + 4..].to_vec(),
    }
}

fn invoke(addr: SocketAddr, command: &str, args: Value) -> Reply {
    request(
        addr,
        &format!(
            "POST /api/invoke/{command} HTTP/1.1\r\nOrigin: {ORIGIN}\r\nContent-Type: application/json"
        ),
        args.to_string().as_bytes(),
    )
}

#[test]
fn commands_run_by_name() {
    let s = start();
    let addr = s.server.addr();
    let set = invoke(
        addr,
        "settings_set",
        json!({ "key": "week_start", "value": "sun" }),
    );
    assert_eq!(set.status, 200);
    let got = invoke(addr, "settings_get", json!({ "key": "week_start" }));
    assert_eq!(got.status, 200);
    assert_eq!(got.json(), json!("sun"));
    assert_eq!(got.header("Content-Type"), Some("application/json"));
}

#[test]
fn a_command_without_arguments_needs_no_body() {
    let s = start();
    let reply = request(
        s.server.addr(),
        &format!("POST /api/invoke/seasons_list HTTP/1.1\r\nOrigin: {ORIGIN}"),
        b"",
    );
    assert_eq!(reply.status, 200);
    assert_eq!(reply.json(), json!([]));
}

#[test]
fn errors_carry_a_message() {
    let s = start();
    let addr = s.server.addr();
    let bad = invoke(addr, "settings_get", json!({}));
    assert_eq!(bad.status, 400);
    assert!(
        bad.json()["message"]
            .as_str()
            .unwrap()
            .starts_with("invalid arguments")
    );

    let unknown = invoke(addr, "no_such_command", json!({}));
    assert_eq!(unknown.status, 404);

    let desktop = invoke(addr, "reset_library", json!({}));
    assert_eq!(desktop.status, 400);
    assert!(
        desktop.json()["message"]
            .as_str()
            .unwrap()
            .contains("stop harrier-server")
    );

    // A shared command, refused: it would run a program on the server.
    let command = invoke(addr, "garmin_set_key_command", json!({ "command": "true" }));
    assert_eq!(command.status, 400);
    assert!(
        command.json()["message"]
            .as_str()
            .unwrap()
            .contains("cannot make the server run a command")
    );

    let menu = invoke(addr, "set_menu_shortcuts", json!({ "shortcuts": [] }));
    assert_eq!(menu.status, 200, "nothing to do without a menu bar");
}

#[test]
fn stream_commands_answer_in_bytes() {
    let s = start();
    let reply = invoke(
        s.server.addr(),
        "resolve_requests_raw",
        json!({ "requests": [] }),
    );
    assert_eq!(reply.status, 200);
    assert_eq!(
        reply.header("Content-Type"),
        Some("application/octet-stream")
    );
}

#[test]
fn commands_need_an_expected_origin() {
    let s = start();
    let addr = s.server.addr();
    let none = request(addr, "POST /api/invoke/seasons_list HTTP/1.1", b"{}");
    assert_eq!(none.status, 403);
    let other = request(
        addr,
        "POST /api/invoke/seasons_list HTTP/1.1\r\nOrigin: https://evil.example.com",
        b"{}",
    );
    assert_eq!(other.status, 403);
}

#[test]
fn the_version_names_the_server() {
    let s = start();
    let reply = request(s.server.addr(), "GET /api/version HTTP/1.1", b"");
    assert_eq!(reply.status, 200);
    assert_eq!(reply.json()["name"], "harrier-server");
}

#[test]
fn the_app_can_check_it_is_a_server() {
    let s = start();
    let origin = format!("http://{}", s.server.addr());
    assert_eq!(
        harrier_api::check_server(&origin).as_deref(),
        Ok(env!("CARGO_PKG_VERSION"))
    );
    let nothing = harrier_api::check_server("http://127.0.0.1:1").unwrap_err();
    assert!(nothing.starts_with("Could not reach"), "{nothing}");
}

#[test]
fn the_ui_is_served_marked() {
    let s = start();
    let addr = s.server.addr();
    for path in ["/", "/calendar"] {
        let page = request(addr, &format!("GET {path} HTTP/1.1"), b"");
        assert_eq!(page.status, 200, "{path}");
        let html = String::from_utf8(page.body).unwrap();
        assert!(
            html.contains("<meta name=\"harrier-server\""),
            "{path}: {html}"
        );
    }
    let api = request(addr, "GET /api/nothing HTTP/1.1", b"");
    assert_eq!(api.status, 404, "unknown API paths are not the page");
}

#[test]
fn events_reach_open_streams() {
    let s = start();
    let addr = s.server.addr();
    let mut stream = TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(20)))
        .unwrap();
    write!(stream, "GET /api/events HTTP/1.1\r\nHost: {addr}\r\n\r\n").unwrap();
    let mut lines = BufReader::new(stream);
    let mut line = String::new();
    lines.read_line(&mut line).unwrap();
    assert!(line.starts_with("HTTP/1.1 200"), "{line}");
    // Wait for the stream to be open before starting a job.
    loop {
        line.clear();
        lines.read_line(&mut line).unwrap();
        if line.starts_with(": connected") {
            break;
        }
    }
    assert_eq!(invoke(addr, "recompute_metrics", json!({})).status, 200);
    let event = loop {
        line.clear();
        lines.read_line(&mut line).unwrap();
        if let Some(data) = line.strip_prefix("data: ") {
            break serde_json::from_str::<Value>(data).unwrap();
        }
    };
    assert_eq!(event["event"], "jobs-progress");
    assert!(event["payload"]["job_id"].is_number());
}

#[test]
fn uploads_land_where_commands_read_them() {
    let s = start();
    let addr = s.server.addr();
    let reply = request(
        addr,
        &format!("POST /api/uploads/b1/Athlete/body%20weights.csv HTTP/1.1\r\nOrigin: {ORIGIN}"),
        b"date,weight\n2026-01-01,70\n",
    );
    assert_eq!(reply.status, 200);
    let path = reply.json()["path"].as_str().unwrap().to_string();
    assert!(
        path.ends_with("uploads/b1/Athlete/body weights.csv"),
        "{path}"
    );
    assert!(
        reply.json()["folder"]
            .as_str()
            .unwrap()
            .ends_with("uploads/b1")
    );
    let preview = invoke(addr, "body_csv_preview", json!({ "path": path }));
    assert_eq!(
        preview.status,
        200,
        "{}",
        String::from_utf8_lossy(&preview.body)
    );

    let escape = request(
        addr,
        &format!("POST /api/uploads/b1/..%2Fescape HTTP/1.1\r\nOrigin: {ORIGIN}"),
        b"x",
    );
    assert_eq!(escape.status, 400);
    let foreign = request(addr, "POST /api/uploads/b1/a.csv HTTP/1.1", b"x");
    assert_eq!(foreign.status, 403, "uploads need an expected origin too");
}

#[test]
fn what_commands_write_is_downloaded() {
    let s = start();
    let addr = s.server.addr();
    let made = request(
        addr,
        &format!("POST /api/downloads HTTP/1.1\r\nOrigin: {ORIGIN}"),
        b"",
    );
    assert_eq!(made.status, 200);
    let batch = made.json()["batch"].as_str().unwrap().to_string();
    let folder = made.json()["folder"].as_str().unwrap().to_string();

    let backup = invoke(addr, "export_library", json!({ "folder": folder }));
    assert_eq!(
        backup.status,
        200,
        "{}",
        String::from_utf8_lossy(&backup.body)
    );
    let zip = request(addr, &format!("GET /api/downloads/{batch} HTTP/1.1"), b"");
    assert_eq!(zip.status, 200);
    assert!(zip.body.starts_with(b"PK"), "a zip");
    assert_eq!(
        zip.header("Content-Disposition"),
        Some(format!("attachment; filename=\"{batch}.zip\"").as_str())
    );

    let page = format!("{folder}/page.harrierpage");
    std::fs::write(&page, "{}").unwrap();
    let file = request(
        addr,
        &format!("GET /api/downloads/{batch}/page.harrierpage HTTP/1.1"),
        b"",
    );
    assert_eq!(file.status, 200);
    assert_eq!(file.body, b"{}");

    let missing = request(addr, "GET /api/downloads/nothing HTTP/1.1", b"");
    assert_eq!(missing.status, 404);
}

#[test]
fn a_library_is_served_by_one_server_at_a_time() {
    let s = start();
    let second = Server::start(Config {
        library: s._library.path().to_path_buf(),
        listen: "127.0.0.1:0".parse().unwrap(),
        origins: vec![ORIGIN.to_string()],
        ui: None,
    });
    let error = second.err().expect("the library is locked");
    assert!(error.contains("another Harrier"), "{error}");
}
