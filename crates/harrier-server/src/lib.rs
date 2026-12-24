//! `harrier-server`: one Harrier library served over HTTP, with the UI, for
//! the desktop app and browsers on other computers (see
//! `docs/adr/0001-optional-library-server.md`).
//!
//! It listens on a loopback address; Caddy or `tailscale serve` give it
//! HTTPS on a private network. The API is the desktop app's commands:
//!
//! - `POST /api/invoke/<command>` with the arguments as a JSON object
//!   answers JSON, or raw bytes for the stream commands; errors are
//!   `{ "message": … }` with a 4xx status.
//! - `GET /api/events` streams job progress and chart script changes as
//!   server-sent events, each `{ "event": …, "payload": … }`.
//! - `GET /api/version` names the server and its version.
//! - `POST /api/uploads/<batch>/<path>` saves a file a page picked, for
//!   commands to read; `POST /api/downloads` makes a folder for a command
//!   to write into, and `GET /api/downloads/<batch>[/<path>]` sends what
//!   it wrote (see `files.rs`).
//!
//! Every other `GET` is the UI. Requests that change state must carry an
//! `Origin` the server was told to expect.
//!
//! Backups stay on the server, in the backup folder; a page cannot have
//! one written elsewhere to download. Given backup roots, a page may only
//! list and choose a backup folder in them. Other settings' paths
//! (watched folders, the food tracker database) are chosen by listing
//! any folder (`path_choices`). A backup schedule, on-close
//! choice or number of backups to keep given here takes the place of the
//! library's settings.

mod desktop_only;
mod events;
mod files;
mod http;
mod ui;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread::JoinHandle;

use harrier_api::Host;
use harrier_service::backup::BackupConfig;
use harrier_service::folder_roots::FolderRoots;

pub use ui::Ui;

/// How to run the server.
#[derive(Debug, Clone)]
pub struct Config {
    /// The library folder.
    pub library: PathBuf,
    /// The address to listen on, normally a loopback one.
    pub listen: SocketAddr,
    /// The origins pages may be served from, such as
    /// `https://harrier.example.com` (see [`harrier_api::parse_origin`]).
    pub origins: Vec<String>,
    /// Where the UI comes from, if this server serves one.
    pub ui: Option<Ui>,
    /// The folders a page may put backups in; anywhere when empty.
    pub backup_roots: Vec<PathBuf>,
    /// A cron schedule for backups, in place of the library's.
    pub backup_schedule: Option<String>,
    /// Whether to back up when a client closes, in place of the library's
    /// choice.
    pub backup_on_close: Option<bool>,
    /// How many backups to keep in the backup folder, the most recent, in
    /// place of the library's choice: `0` for all of them.
    pub backup_keep: Option<u32>,
}

impl Config {
    /// The backup settings this server fixes in place of the library's,
    /// in words, one line each: said at start-up so it is plain which
    /// side wins. The library keeps its own settings, which apply again
    /// once the server stops fixing them.
    pub fn backup_overrides(&self) -> Vec<String> {
        let instead = "in place of Settings → Library, whose own choice is kept but not used";
        let mut lines = Vec::new();
        if let Some(s) = self
            .backup_schedule
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            lines.push(format!(
                "backup schedule {s:?} (HARRIER_BACKUP_SCHEDULE), {instead}"
            ));
        }
        if let Some(on) = self.backup_on_close {
            let on = if on { "on" } else { "off" };
            lines.push(format!(
                "backups on close {on} (HARRIER_BACKUP_ON_CLOSE), {instead}"
            ));
        }
        if let Some(keep) = self.backup_keep {
            let kept = match keep {
                0 => "all backups kept".to_string(),
                1 => "only the most recent backup kept".to_string(),
                n => format!("the {n} most recent backups kept"),
            };
            lines.push(format!("{kept} (HARRIER_BACKUP_KEEP), {instead}"));
        }
        lines
    }

    /// What the server fixes about backups.
    fn backup(&self) -> Result<BackupConfig, String> {
        let roots =
            FolderRoots::within(&self.backup_roots).map_err(|e| format!("backup roots: {e}"))?;
        let schedule = self
            .backup_schedule
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.parse().map_err(|e| format!("backup schedule {s:?}: {e}")))
            .transpose()?;
        Ok(BackupConfig {
            roots,
            schedule,
            on_close: self.backup_on_close,
            keep: self.backup_keep,
        })
    }
}

/// What every request needs.
struct State {
    host: Host,
    events: Arc<events::Broadcaster>,
    origins: Vec<String>,
    ui: Option<Ui>,
}

/// A running server; dropping it stops it.
pub struct Server {
    http: Arc<tiny_http::Server>,
    addr: SocketAddr,
    accept: Option<JoinHandle<()>>,
}

impl Server {
    /// Opens the library and starts serving it.
    pub fn start(config: Config) -> Result<Self, String> {
        let backup = config.backup()?;
        let events = Arc::new(events::Broadcaster::default());
        let host = Host::open(&config.library, events.clone())?.with_backup_config(backup);
        // The first origin is the one given first with --origin, else the
        // loopback one: where links back to the library point.
        if let Some(origin) = config.origins.first() {
            host.lib.set_served_at(origin);
        }
        files::prune(host.lib.root());
        let http = Arc::new(
            tiny_http::Server::http(config.listen)
                .map_err(|e| format!("listening on {}: {e}", config.listen))?,
        );
        let addr = http
            .server_addr()
            .to_ip()
            .ok_or_else(|| "not listening on an IP address".to_string())?;
        let state = Arc::new(State {
            host,
            events,
            origins: config.origins,
            ui: config.ui,
        });
        let requests = http.clone();
        let accept = std::thread::Builder::new()
            .name("harrier-server".into())
            .spawn(move || {
                for request in requests.incoming_requests() {
                    let state = state.clone();
                    // A thread per request: event streams stay open.
                    std::thread::spawn(move || http::handle(&state, request));
                }
            })
            .map_err(|e| format!("starting the server: {e}"))?;
        Ok(Self {
            http,
            addr,
            accept: Some(accept),
        })
    }

    /// The address it listens on.
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Serves until the process ends.
    pub fn wait(mut self) {
        if let Some(accept) = self.accept.take() {
            let _ = accept.join();
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.http.unblock();
        if let Some(accept) = self.accept.take() {
            let _ = accept.join();
        }
    }
}
