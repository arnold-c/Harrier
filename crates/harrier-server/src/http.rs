//! Requests: the API, the event stream and the UI.

use std::io::{self, Read, Write};
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

use harrier_api::rpc::Reply;
use serde::Serialize;
use serde_json::{Value, json};
use tiny_http::{Header, Method, Request, Response};

use crate::{State, desktop_only, files, ui};

/// The largest command arguments read.
const MAX_ARGS: u64 = 64 * 1024 * 1024;

/// The largest file uploaded.
const MAX_UPLOAD: u64 = 2 * 1024 * 1024 * 1024;

/// How often an idle event stream sends a comment, so proxies keep it open.
const KEEPALIVE: Duration = Duration::from_secs(20);

const INVOKE: &str = "/api/invoke/";
const UPLOADS: &str = "/api/uploads/";
const DOWNLOADS: &str = "/api/downloads";

pub fn handle(state: &State, request: Request) {
    let path = request.url().split('?').next().unwrap_or("/").to_string();
    let method = request.method().clone();
    if method == Method::Post && !origin_allowed(&state.origins, header(&request, "Origin")) {
        let _ = error(
            request,
            403,
            "this server does not accept requests from that page's origin; \
             add it with --origin",
        );
        return;
    }
    let _ = match (&method, path.as_str()) {
        (Method::Post, p) if p.starts_with(INVOKE) => invoke(state, request, &p[INVOKE.len()..]),
        (Method::Post, p) if p.starts_with(UPLOADS) => upload(state, request, &p[UPLOADS.len()..]),
        (Method::Post, DOWNLOADS) => new_download(state, request),
        (Method::Get, p) if p.starts_with(&format!("{DOWNLOADS}/")) => {
            download(state, request, &p[DOWNLOADS.len() + 1..])
        }
        (Method::Get, "/api/events") => events(state, request),
        (Method::Get, "/api/version") => json_reply(
            request,
            200,
            &json!({
                "name": "harrier-server",
                "version": env!("CARGO_PKG_VERSION"),
                "library": state.host.lib.root(),
            }),
        ),
        (Method::Get | Method::Head, p) if p != "/api" && !p.starts_with("/api/") => {
            page(state, request, p)
        }
        _ => error(request, 404, "not found"),
    };
}

/// Whether a request from a page at `origin` may change state: its
/// origin must be one the server was told to expect. Browsers send
/// `Origin` with every `POST`, so other sites open in the same browser
/// cannot send commands, nor can DNS rebinding.
pub fn origin_allowed(origins: &[String], origin: Option<&str>) -> bool {
    origin.is_some_and(|o| {
        let o = o.trim_end_matches('/');
        origins
            .iter()
            .any(|allowed| allowed.eq_ignore_ascii_case(o))
    })
}

fn header<'a>(request: &'a Request, name: &'static str) -> Option<&'a str> {
    request
        .headers()
        .iter()
        .find(|h| h.field.equiv(name))
        .map(|h| h.value.as_str())
}

/// Runs a command with the JSON object sent as its arguments.
fn invoke(state: &State, mut request: Request, name: &str) -> io::Result<()> {
    let args = match read_json(&mut request) {
        Ok(args) => args,
        Err((status, message)) => return error(request, status, &message),
    };
    // Desktop-only first: some are shared commands the server refuses.
    match desktop_only::answer(name) {
        Some(Ok(())) => return json_reply(request, 200, &Value::Null),
        Some(Err(why)) => return error(request, 400, why),
        None => {}
    }
    let athlete = match harrier_api::commands::athlete_from_header(header(
        &request,
        harrier_api::commands::ATHLETE_HEADER,
    )) {
        Ok(athlete) => athlete,
        Err(e) => return json_reply(request, 400, &e),
    };
    match harrier_api::commands::dispatch(&state.host, athlete, name, args) {
        Some(Ok(Reply::Json(value))) => json_reply(request, 200, &value),
        Some(Ok(Reply::Bytes(bytes))) => reply(request, 200, "application/octet-stream", bytes),
        Some(Err(e)) => json_reply(request, 400, &e),
        None => error(request, 404, &format!("no command {name}")),
    }
}

/// Saves a file a page picked, as `<batch>/<path>`; answers where it is
/// on this computer (`path`) and the batch's folder (`folder`).
fn upload(state: &State, mut request: Request, rest: &str) -> io::Result<()> {
    let Some((batch, rel)) = rest.split_once('/') else {
        return error(request, 404, "not found");
    };
    let Some(rel) = files::relative_path(rel).filter(|_| files::valid_batch(batch)) else {
        return error(request, 400, "not a file name to upload");
    };
    let root = state.host.lib.root();
    match files::save_upload(root, batch, &rel, request.as_reader(), MAX_UPLOAD) {
        Ok((path, folder)) => json_reply(request, 200, &json!({ "path": path, "folder": folder })),
        Err(e) => error(request, 400, &format!("upload failed: {e}")),
    }
}

/// Makes an empty folder for a command to write into; answers its batch
/// and where it is on this computer.
fn new_download(state: &State, request: Request) -> io::Result<()> {
    match files::new_download(state.host.lib.root()) {
        Ok((batch, folder)) => {
            json_reply(request, 200, &json!({ "batch": batch, "folder": folder }))
        }
        Err(e) => error(request, 500, &format!("no folder for the download: {e}")),
    }
}

/// Sends a file a command wrote into a download folder (`/<batch>/<path>`)
/// or the whole folder as a zip (`/<batch>`).
fn download(state: &State, request: Request, rest: &str) -> io::Result<()> {
    let (batch, rel) = match rest.split_once('/') {
        Some((batch, rel)) => (batch, files::relative_path(rel)),
        None => (rest, None),
    };
    let malformed = !files::valid_batch(batch) || (rest.contains('/') && rel.is_none());
    if malformed {
        return error(request, 404, "not found");
    }
    match files::download(state.host.lib.root(), batch, rel.as_deref()) {
        Ok(Some(path)) => {
            let name = files::header_file_name(&path);
            let file = std::fs::File::open(&path)?;
            request.respond(
                Response::from_file(file)
                    .with_header(header_line("Content-Type", "application/octet-stream"))
                    .with_header(header_line(
                        "Content-Disposition",
                        &format!("attachment; filename=\"{name}\""),
                    ))
                    .with_header(header_line("Cache-Control", "no-store")),
            )
        }
        Ok(None) => error(request, 404, "no such download"),
        Err(e) => error(request, 500, &format!("download failed: {e}")),
    }
}

fn read_json(request: &mut Request) -> Result<Value, (u16, String)> {
    let mut body = Vec::new();
    request
        .as_reader()
        .take(MAX_ARGS + 1)
        .read_to_end(&mut body)
        .map_err(|e| (400, format!("reading the request: {e}")))?;
    if body.len() as u64 > MAX_ARGS {
        return Err((413, "the arguments are too large".into()));
    }
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(Value::Null);
    }
    serde_json::from_slice(&body).map_err(|e| (400, format!("the arguments are not JSON: {e}")))
}

/// Streams the host's events until the page goes. Written directly, so
/// each event leaves at once rather than when a buffer fills.
fn events(state: &State, request: Request) -> io::Result<()> {
    let events = state.events.subscribe();
    let mut out = request.into_writer();
    out.write_all(
        b"HTTP/1.1 200 OK\r\n\
          Content-Type: text/event-stream\r\n\
          Cache-Control: no-store\r\n\
          Connection: close\r\n\
          \r\n\
          : connected\n\n",
    )?;
    out.flush()?;
    loop {
        let chunk = match events.recv_timeout(KEEPALIVE) {
            Ok(line) => format!("data: {line}\n\n"),
            Err(RecvTimeoutError::Timeout) => ": keepalive\n\n".into(),
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
        };
        out.write_all(chunk.as_bytes())?;
        out.flush()?;
    }
}

/// The UI's files, or a note when this server serves none.
fn page(state: &State, request: Request, path: &str) -> io::Result<()> {
    let Some(ui) = &state.ui else {
        return if path == "/" {
            reply(
                request,
                200,
                "text/plain; charset=utf-8",
                b"harrier-server is running, but this build serves no UI: \
                  give it one with --ui <folder of ui/dist>."
                    .to_vec(),
            )
        } else {
            error(request, 404, "not found")
        };
    };
    match ui::asset(ui, path) {
        Some(asset) => request.respond(
            Response::from_data(asset.body)
                .with_header(header_line("Content-Type", asset.content_type))
                .with_header(header_line("Cache-Control", asset.cache_control)),
        ),
        None => error(request, 404, "not found"),
    }
}

fn reply(request: Request, status: u16, content_type: &str, body: Vec<u8>) -> io::Result<()> {
    request.respond(
        Response::from_data(body)
            .with_status_code(status)
            .with_header(header_line("Content-Type", content_type))
            .with_header(header_line("Cache-Control", "no-store")),
    )
}

fn json_reply(request: Request, status: u16, value: &impl Serialize) -> io::Result<()> {
    let body = serde_json::to_vec(value).unwrap_or_else(|_| b"null".to_vec());
    reply(request, status, "application/json", body)
}

/// An error the UI shows: `{ "message": … }`, as commands' errors are.
fn error(request: Request, status: u16, message: &str) -> io::Result<()> {
    json_reply(request, status, &json!({ "message": message }))
}

fn header_line(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("a valid header")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_expected_origins_may_change_state() {
        let origins = vec!["https://harrier.example.com".to_string()];
        assert!(origin_allowed(
            &origins,
            Some("https://harrier.example.com")
        ));
        assert!(origin_allowed(
            &origins,
            Some("https://harrier.example.com/")
        ));
        assert!(!origin_allowed(&origins, Some("https://evil.example.com")));
        assert!(!origin_allowed(&origins, Some("null")));
        assert!(!origin_allowed(&origins, None));
    }
}
