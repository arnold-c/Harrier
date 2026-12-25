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
    start_with(|_| {})
}

fn start_with_backup_roots(backup_roots: Vec<std::path::PathBuf>) -> Running {
    start_with(|c| c.backup_roots = backup_roots)
}

/// A server for `library`, without a UI.
fn config(library: &std::path::Path) -> Config {
    Config {
        library: library.to_path_buf(),
        listen: "127.0.0.1:0".parse().unwrap(),
        origins: vec![ORIGIN.to_string()],
        ui: None,
        backup_roots: Vec::new(),
        backup_schedule: None,
        backup_on_close: None,
        backup_keep: None,
    }
}

/// A server with a UI, its config changed by `change`.
fn start_with(change: impl FnOnce(&mut Config)) -> Running {
    let library = tempfile::tempdir().unwrap();
    let ui = tempfile::tempdir().unwrap();
    std::fs::write(
        ui.path().join("index.html"),
        "<html><head></head><body></body></html>",
    )
    .unwrap();
    let mut config = Config {
        ui: Some(Ui::Folder(ui.path().to_path_buf())),
        ..config(library.path())
    };
    change(&mut config);
    let server = Server::start(config).unwrap();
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
fn each_page_sends_the_athlete_it_has_open() {
    let s = start();
    let addr = s.server.addr();
    let sam = invoke(addr, "athletes_create", json!({ "name": "Sam" })).json()["id"].clone();
    let as_athlete = |athlete: &str, command: &str, args: Value| {
        request(
            addr,
            &format!(
                "POST /api/invoke/{command} HTTP/1.1\r\nOrigin: {ORIGIN}\r\nHarrier-Athlete: {athlete}"
            ),
            args.to_string().as_bytes(),
        )
    };
    let season = json!({ "season": {
        "id": null, "name": "2026", "kind": "season", "start_date": "2026-01-01",
        "end_date": "2026-12-31", "parent_id": null, "colour": "#888"
    } });
    let added = as_athlete(&sam.to_string(), "seasons_upsert", season);
    assert_eq!(
        added.status,
        200,
        "{}",
        String::from_utf8_lossy(&added.body)
    );
    let count = |athlete: &str| {
        as_athlete(athlete, "seasons_list", json!({}))
            .json()
            .as_array()
            .unwrap()
            .len()
    };
    assert_eq!(count(&sam.to_string()), 1);
    assert_eq!(count("1"), 0);
    let bad = as_athlete("me", "seasons_list", json!({}));
    assert_eq!(bad.status, 400);
    assert!(
        bad.json()["message"]
            .as_str()
            .unwrap()
            .contains("Harrier-Athlete")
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
    assert_eq!(
        invoke(addr, "recompute_metrics", json!({ "scope": "out_of_date" })).status,
        200
    );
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

    // What a command wrote, such as FIT workouts.
    std::fs::write(format!("{folder}/a.fit"), "ride").unwrap();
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
fn a_page_sets_the_server_backup_folder_and_backs_up_into_it() {
    let s = start();
    let addr = s.server.addr();
    let backups = tempfile::tempdir().unwrap();
    let folder = backups.path().join("harrier");

    assert_eq!(invoke(addr, "backup_folder", json!({})).json(), Value::Null);
    let set = invoke(addr, "set_backup_folder", json!({ "folder": folder }));
    assert_eq!(set.status, 200);
    assert_eq!(
        invoke(addr, "backup_folder", json!({})).json(),
        json!(folder.display().to_string())
    );

    let backup = invoke(addr, "back_up_library", json!({}));
    assert_eq!(
        backup.status,
        200,
        "{}",
        String::from_utf8_lossy(&backup.body)
    );
    let last = last_backup(addr);
    let path = std::path::PathBuf::from(last["path"].as_str().unwrap());
    assert_eq!(path.parent(), Some(folder.as_path()));
    assert!(path.join("harrier.db").is_file(), "written on the server");
}

/// The last backup the server records, once there is one.
fn last_backup(addr: SocketAddr) -> Value {
    last_backup_where(addr, |last| !last.is_null())
}

/// The last backup the server records, once it is one `wanted` takes.
fn last_backup_where(addr: SocketAddr, wanted: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..200 {
        let last = invoke(addr, "backup_status", json!({})).json()["last"].clone();
        if wanted(&last) {
            return last;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("no such backup was recorded");
}

#[test]
fn backups_are_never_downloaded() {
    let s = start();
    let addr = s.server.addr();
    let made = request(
        addr,
        &format!("POST /api/downloads HTTP/1.1\r\nOrigin: {ORIGIN}"),
        b"",
    );
    let folder = made.json()["folder"].as_str().unwrap().to_string();
    let export = invoke(addr, "export_library", json!({ "folder": folder }));
    assert_eq!(export.status, 400);
    assert!(
        export.json()["message"]
            .as_str()
            .unwrap()
            .contains("stay on the server")
    );
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 0);

    let without_folder = invoke(addr, "back_up_library", json!({}));
    assert_eq!(without_folder.status, 400, "needs a backup folder");
}

#[test]
fn the_server_can_fix_the_backup_options() {
    let s = start_with(|c| {
        c.backup_schedule = Some("0 3 * * *".into());
        c.backup_on_close = Some(true);
        c.backup_keep = Some(2);
    });
    let addr = s.server.addr();
    let status = invoke(addr, "backup_status", json!({})).json();
    assert_eq!(status["fixed_schedule"], "0 3 * * *");
    assert_eq!(status["fixed_on_close"], true);
    assert_eq!(status["fixed_keep"], 2);
    assert!(status["next"].is_string());

    let backups = tempfile::tempdir().unwrap();
    invoke(
        addr,
        "set_backup_folder",
        json!({ "folder": backups.path() }),
    );
    let closed = invoke(addr, "back_up_on_close", json!({}));
    assert_eq!(closed.status, 200);
    assert!(closed.json().is_number(), "a backup was queued");
    assert!(last_backup(addr)["path"].is_string());

    let bad = Server::start(Config {
        backup_schedule: Some("every day".into()),
        ..config(tempfile::tempdir().unwrap().path())
    });
    assert!(bad.err().unwrap().contains("backup schedule"));
}

#[test]
fn the_servers_settings_win_and_the_librarys_are_kept_for_later() {
    let library = tempfile::tempdir().unwrap();
    let backups = tempfile::tempdir().unwrap();
    let count = || {
        std::fs::read_dir(backups.path())
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .starts_with("harrier-backup-")
            })
            .count()
    };
    let back_up = |addr| {
        let before = invoke(addr, "backup_status", json!({})).json()["last"].clone();
        assert_eq!(invoke(addr, "back_up_library", json!({})).status, 200);
        for _ in 0..200 {
            if invoke(addr, "backup_status", json!({})).json()["last"] != before {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("no backup was made");
    };

    {
        let fixed = Config {
            backup_schedule: Some("0 3 * * *".into()),
            backup_keep: Some(2),
            ..config(library.path())
        };
        assert_eq!(
            fixed.backup_overrides(),
            [
                "backup schedule \"0 3 * * *\" (HARRIER_BACKUP_SCHEDULE), in place of \
                 Settings → Library, whose own choice is kept but not used",
                "the 2 most recent backups kept (HARRIER_BACKUP_KEEP), in place of \
                 Settings → Library, whose own choice is kept but not used",
            ]
        );
        let server = Server::start(fixed).unwrap();
        let addr = server.addr();
        invoke(
            addr,
            "set_backup_folder",
            json!({ "folder": backups.path() }),
        );
        // The library's own choices differ: saved, shown, not used.
        let set = invoke(
            addr,
            "set_backup_options",
            json!({ "backupOptions": { "schedule": "@weekly", "keep": 3 } }),
        );
        assert_eq!(set.status, 200);
        let status = set.json();
        assert_eq!(status["options"]["keep"], 3);
        assert_eq!(status["options"]["schedule"], "@weekly");
        assert_eq!(status["fixed_keep"], 2);
        assert_eq!(status["fixed_schedule"], "0 3 * * *");
        for _ in 0..4 {
            back_up(addr);
        }
        assert_eq!(count(), 2, "the server's number is used");
    }

    // Without them, the library's own choices apply again.
    let server = Server::start(config(library.path())).unwrap();
    let addr = server.addr();
    let status = invoke(addr, "backup_status", json!({})).json();
    assert_eq!(status["fixed_keep"], Value::Null);
    assert_eq!(status["options"]["keep"], 3);
    assert!(config(library.path()).backup_overrides().is_empty());
    for _ in 0..3 {
        back_up(addr);
    }
    assert_eq!(count(), 3, "the library's number is used again");
}

#[test]
fn a_backup_folder_outside_the_roots_is_warned_of_and_its_backups_fail() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("allowed")).unwrap();
    let allowed = dir.path().join("allowed").canonicalize().unwrap();
    let outside = dir.path().join("outside");
    let library = tempfile::tempdir().unwrap();

    // Chosen while the server allowed any folder.
    {
        let server = Server::start(config(library.path())).unwrap();
        let set = invoke(
            server.addr(),
            "set_backup_folder",
            json!({ "folder": outside }),
        );
        assert_eq!(set.status, 200);
    }

    let server = Server::start(Config {
        backup_roots: vec![allowed],
        backup_on_close: Some(true),
        ..config(library.path())
    })
    .unwrap();
    let addr = server.addr();
    let problem = invoke(addr, "backup_status", json!({})).json()["problem"].clone();
    let problem = problem.as_str().expect("a warning");
    assert!(
        problem.contains("not in a folder this server allows"),
        "{problem}"
    );

    let closed = invoke(addr, "back_up_on_close", json!({}));
    assert_eq!(closed.status, 400, "the closing app hears why");
    let last = last_backup(addr);
    assert!(
        last["error"]
            .as_str()
            .unwrap()
            .contains("not in a folder this server allows"),
        "recorded: {last}"
    );
    assert!(!outside.exists(), "nothing written outside");
}

#[test]
fn the_app_tells_the_server_it_is_closing() {
    // A known port, so the server expects its own address as the origin,
    // as harrier-server's loopback origins are.
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let origin = format!("http://127.0.0.1:{port}");
    let s = start_with(|c| {
        c.listen = format!("127.0.0.1:{port}").parse().unwrap();
        c.origins.push(origin.clone());
        c.backup_on_close = Some(true);
    });
    let addr = s.server.addr();
    let refused = harrier_api::tell_server_closing(&origin);
    let harrier_api::Closing::Refused(why) = refused else {
        panic!("no backup folder, so refused: {refused:?}");
    };
    assert!(why.starts_with("no backup folder is set"), "{why}");

    let backups = tempfile::tempdir().unwrap();
    invoke(
        addr,
        "set_backup_folder",
        json!({ "folder": backups.path() }),
    );
    assert_eq!(
        harrier_api::tell_server_closing(&origin),
        harrier_api::Closing::Done
    );
    last_backup_where(addr, |last| last["path"].is_string());

    drop(s);
    assert!(matches!(
        harrier_api::tell_server_closing(&origin),
        harrier_api::Closing::Unreachable(_)
    ));
}

#[test]
fn backups_on_close_follow_the_library_setting() {
    let s = start();
    let addr = s.server.addr();
    assert_eq!(
        invoke(addr, "back_up_on_close", json!({})).json(),
        Value::Null
    );
    let set = invoke(
        addr,
        "set_backup_options",
        json!({ "backupOptions": { "on_close": true, "schedule": "@daily" } }),
    );
    assert_eq!(set.status, 200);
    assert_eq!(set.json()["options"]["schedule"], "@daily");
    let refused = invoke(addr, "back_up_on_close", json!({}));
    assert_eq!(refused.status, 400, "on, but no backup folder");
    let bad = invoke(
        addr,
        "set_backup_options",
        json!({ "backupOptions": { "on_close": false, "schedule": "61 * * * *" } }),
    );
    assert_eq!(bad.status, 400);
}

#[test]
fn backup_roots_limit_where_a_page_puts_backups() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("allowed/harrier")).unwrap();
    // As the server reports them, links resolved (macOS's /var is one).
    let allowed = dir.path().join("allowed").canonicalize().unwrap();
    let outside = dir.path().join("outside");
    let s = start_with_backup_roots(vec![allowed.clone()]);
    let addr = s.server.addr();

    let top = invoke(addr, "backup_folder_choices", json!({ "folder": null }));
    assert_eq!(top.status, 200);
    assert_eq!(
        top.json()["folders"],
        json!([allowed.display().to_string()])
    );
    let inside = invoke(addr, "backup_folder_choices", json!({ "folder": allowed }));
    assert_eq!(
        inside.json()["folders"],
        json!([allowed.join("harrier").display().to_string()])
    );
    let above = invoke(
        addr,
        "backup_folder_choices",
        json!({ "folder": dir.path() }),
    );
    assert_eq!(above.status, 400, "no looking outside");

    for refused in [
        invoke(addr, "set_backup_folder", json!({ "folder": outside })),
        invoke(
            addr,
            "settings_set",
            json!({ "key": "backup_folder", "value": outside }),
        ),
    ] {
        assert_eq!(refused.status, 400);
        assert!(
            refused.json()["message"]
                .as_str()
                .unwrap()
                .contains("not in a folder this server allows")
        );
    }
    assert!(!outside.exists(), "nothing written outside");

    let set = invoke(
        addr,
        "set_backup_folder",
        json!({ "folder": allowed.join("harrier") }),
    );
    assert_eq!(set.status, 200);
    assert_eq!(invoke(addr, "back_up_library", json!({})).status, 200);
    assert!(last_backup(addr)["path"].is_string());
}

#[test]
fn a_page_looks_through_the_servers_folders_for_a_settings_path() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().canonicalize().unwrap();
    std::fs::create_dir(folder.join("Garmin")).unwrap();
    std::fs::write(folder.join("tracker.sqlite"), "").unwrap();
    std::fs::write(folder.join("notes.txt"), "").unwrap();
    // Backup roots limit only the backup folder.
    let s = start_with_backup_roots(vec![folder.join("Garmin")]);
    let addr = s.server.addr();
    let path = |p: &str| folder.join(p).display().to_string();

    let folders = invoke(
        addr,
        "path_choices",
        json!({ "folder": folder, "extensions": null }),
    );
    assert_eq!(folders.status, 200);
    assert_eq!(folders.json()["folders"], json!([path("Garmin")]));
    assert_eq!(folders.json()["files"], json!([]));
    assert_eq!(folders.json()["restricted"], false);

    let databases = invoke(
        addr,
        "path_choices",
        json!({ "folder": folder, "extensions": ["sqlite", "db"] }),
    );
    assert_eq!(databases.json()["files"], json!([path("tracker.sqlite")]));

    let relative = invoke(
        addr,
        "path_choices",
        json!({ "folder": "Garmin", "extensions": null }),
    );
    assert_eq!(relative.status, 400, "full paths only");
}

#[test]
fn a_library_is_served_by_one_server_at_a_time() {
    let s = start();
    let second = Server::start(config(s._library.path()));
    let error = second.err().expect("the library is locked");
    assert!(error.contains("another Harrier"), "{error}");
}
