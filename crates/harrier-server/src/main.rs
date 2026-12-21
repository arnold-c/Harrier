//! `harrier-server`: serves one library and the UI over HTTP. See the
//! crate's docs and `docs/adr/0001-optional-library-server.md`.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use harrier_server::{Config, Server, Ui};

#[derive(Parser)]
#[command(
    name = "harrier-server",
    version,
    about = "Serves a Harrier library and the UI over HTTP, for the app and browsers on other computers."
)]
struct Args {
    /// The library folder. Defaults to the desktop app's,
    /// ~/Library/Application Support/Harrier.
    #[arg(long, env = "HARRIER_LIBRARY")]
    library: Option<PathBuf>,

    /// The address to listen on. Keep it a loopback one and put Caddy or
    /// `tailscale serve` in front for HTTPS.
    #[arg(long, env = "HARRIER_LISTEN", default_value = "127.0.0.1:3100")]
    listen: SocketAddr,

    /// An address pages are served from, exactly as browsers show it, such
    /// as https://harrier.example.com. Repeat for each; HARRIER_ORIGIN takes
    /// a comma-separated list. The listening address itself is allowed when
    /// it is a loopback one.
    #[arg(long = "origin", env = "HARRIER_ORIGIN", value_delimiter = ',')]
    origins: Vec<String>,

    /// A folder holding the UI's build (`yarn build` writes ui/dist), in
    /// place of the one built into this binary.
    #[arg(long, env = "HARRIER_UI")]
    ui: Option<PathBuf>,
}

fn main() -> ExitCode {
    match run(Args::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("harrier-server: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: Args) -> Result<(), String> {
    let library = args
        .library
        .or_else(harrier_service::default_library_dir)
        .ok_or("no library folder: give one with --library")?;
    let mut origins = args
        .origins
        .iter()
        .filter(|o| !o.trim().is_empty())
        .map(|o| harrier_api::parse_origin(o))
        .collect::<Result<Vec<_>, _>>()?;
    origins.extend(loopback_origins(args.listen));
    if origins.is_empty() {
        return Err(format!(
            "{} is not a loopback address, so give the address pages are served \
             from with --origin",
            args.listen
        ));
    }
    let ui = args.ui.map(Ui::Folder).or_else(Ui::built_in);
    let server = Server::start(Config {
        library: library.clone(),
        listen: args.listen,
        origins: origins.clone(),
        ui,
    })?;
    eprintln!(
        "harrier-server {}: serving {} on http://{} for {}",
        env!("CARGO_PKG_VERSION"),
        library.display(),
        server.addr(),
        origins.join(", ")
    );
    server.wait();
    Ok(())
}

/// The origins of a loopback listening address, for the desktop app or a
/// browser on the same computer.
fn loopback_origins(listen: SocketAddr) -> Vec<String> {
    if !listen.ip().is_loopback() {
        return Vec::new();
    }
    let port = listen.port();
    let ip = match listen {
        SocketAddr::V4(a) => a.ip().to_string(),
        SocketAddr::V6(a) => format!("[{}]", a.ip()),
    };
    vec![
        format!("http://{ip}:{port}"),
        format!("http://localhost:{port}"),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_loopback_address_is_its_own_origin() {
        assert_eq!(
            loopback_origins("127.0.0.1:3100".parse().unwrap()),
            ["http://127.0.0.1:3100", "http://localhost:3100"]
        );
        assert_eq!(
            loopback_origins("[::1]:3100".parse().unwrap()),
            ["http://[::1]:3100", "http://localhost:3100"]
        );
        assert!(loopback_origins("0.0.0.0:3100".parse().unwrap()).is_empty());
    }
}
