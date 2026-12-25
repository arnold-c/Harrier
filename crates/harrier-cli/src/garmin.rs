//! `harrier garmin …`: connecting to Garmin Connect's Personal API and
//! syncing from it.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use chrono::NaiveDate;
use clap::Subcommand;
use harrier_garmin::constants::{KEY_ENV_VAR, KEY_PAGE};
use harrier_service::garmin::GarminAccount;
use harrier_service::{ImportOutcome, Library};

#[derive(Subcommand)]
pub enum GarminCommand {
    /// Show whether Harrier has a key, and how the last sync went.
    Status,
    /// Keep a Personal API key created on Garmin Connect, pasted when
    /// asked.
    SetKey {
        /// Read the key from this file instead, such as Garmin's own
        /// client's `~/.config/garmin/connect-personal-api-key`.
        #[arg(long)]
        from: Option<PathBuf>,
    },
    /// Get the key from a command from now on, such as a password
    /// manager's: `set-key-command 'pass-cli item view pass://<vault>/<item>/<field>'`.
    /// It must print the key alone; it runs now, then only when a new
    /// token is needed, about once a day.
    SetKeyCommand { command: String },
    /// Forget the kept key or command. A key in $GARMIN_PERSONAL_API_KEY
    /// is still used.
    ForgetKey,
    /// Fetch new activities into the library, to review or imported as
    /// the library's Garmin options say.
    Sync {
        /// Fetch from this day (YYYY-MM-DD) on, instead of from a little
        /// before the last sync.
        #[arg(long)]
        since: Option<NaiveDate>,
    },
    /// Forget which activities were fetched (from this day on), so the next
    /// sync fetches them again.
    FetchAgain {
        #[arg(long)]
        since: Option<NaiveDate>,
    },
}

/// The account whose key is in $GARMIN_PERSONAL_API_KEY, else in
/// `key_file`, else in the athlete's own key file.
pub fn account(lib: &Library, key_file: Option<PathBuf>) -> Result<GarminAccount> {
    Ok(match key_file {
        Some(path) => GarminAccount::open(path),
        None => lib.garmin_account()?,
    })
}

pub fn run(
    lib: &Library,
    account: &GarminAccount,
    command: GarminCommand,
    out: &mut impl Write,
    input: &mut impl BufRead,
) -> Result<()> {
    match command {
        GarminCommand::Status => status(lib, account, out),
        GarminCommand::SetKey { from } => {
            let key = match from {
                Some(path) => read_key(&path)?,
                None => ask_for_key(out, input)?,
            };
            let name = account.set_key(&key)?;
            lib.set_garmin_account(name.clone())?;
            writeln!(
                out,
                "Connected to Garmin Connect{} (key in {})",
                name.map(|n| format!(" as {n}")).unwrap_or_default(),
                account.key_path().display()
            )?;
            Ok(())
        }
        GarminCommand::SetKeyCommand { command } => {
            let name = account.set_key_command(&command)?;
            lib.set_garmin_account(name.clone())?;
            writeln!(
                out,
                "Connected to Garmin Connect{}, with the key from `{}`",
                name.map(|n| format!(" as {n}")).unwrap_or_default(),
                command.trim()
            )?;
            Ok(())
        }
        GarminCommand::ForgetKey => {
            account.forget_key()?;
            lib.set_garmin_account(None)?;
            if account.key_from_env() {
                writeln!(
                    out,
                    "Forgot the kept Garmin Connect key; the one in {KEY_ENV_VAR} is still used"
                )?;
            } else {
                writeln!(
                    out,
                    "Forgot the Garmin Connect key; delete it on Garmin Connect too \
                     if nothing else uses it:\n  {KEY_PAGE}"
                )?;
            }
            Ok(())
        }
        GarminCommand::Sync { since } => sync(lib, account, since, out),
        GarminCommand::FetchAgain { since } => {
            let n = lib.garmin_fetch_again(since)?;
            writeln!(out, "{n} activities will be fetched again at the next sync")?;
            Ok(())
        }
    }
}

fn read_key(path: &Path) -> Result<String> {
    let key = std::fs::read_to_string(path)
        .with_context(|| format!("reading the key from {}", path.display()))?;
    if key.trim().is_empty() {
        bail!("{} holds no key", path.display());
    }
    Ok(key)
}

fn ask_for_key(out: &mut impl Write, input: &mut impl BufRead) -> Result<String> {
    writeln!(
        out,
        "Create a Personal API key on Garmin Connect (signed in on the web):\n\n  \
         {KEY_PAGE}\n\nGarmin shows the key once; paste it here:"
    )?;
    out.flush()?;
    let mut line = String::new();
    input.read_line(&mut line)?;
    Ok(line)
}

fn status(lib: &Library, account: &GarminAccount, out: &mut impl Write) -> Result<()> {
    let s = lib.garmin_status(Some(account))?;
    let options = lib.garmin_options()?;
    match (s.connected, &s.account) {
        (true, Some(name)) => writeln!(out, "Connected as {name}")?,
        (true, None) => writeln!(out, "Connected")?,
        (false, _) => writeln!(out, "No Personal API key")?,
    }
    match (&s.key_env, &s.key_command) {
        (Some(var), _) => writeln!(out, "Key: from ${var}")?,
        (None, Some(command)) => writeln!(out, "Key: from `{command}`")?,
        (None, None) => writeln!(out, "Key: {}", account.key_path().display())?,
    }
    let when = s.last_sync.map_or("never".to_string(), |t| {
        t.format("%Y-%m-%d %H:%M UTC").to_string()
    });
    writeln!(out, "Last sync: {when}; {} activities fetched", s.fetched)?;
    if let Some(e) = s.last_error {
        writeln!(out, "Last problem: {e}")?;
    }
    writeln!(
        out,
        "Automatic sync in the app: {}; new activities are {}",
        if options.enabled {
            format!("every {} minutes", options.interval_minutes)
        } else {
            "off".into()
        },
        if options.review {
            "held for review"
        } else {
            "imported"
        }
    )?;
    Ok(())
}

fn sync(
    lib: &Library,
    account: &GarminAccount,
    since: Option<NaiveDate>,
    out: &mut impl Write,
) -> Result<()> {
    let report = lib.sync_garmin(account, since, &mut |_, _| {})?;
    let (mut staged, mut imported, mut other) = (0, 0, 0);
    for r in &report.reports {
        match &r.outcome {
            ImportOutcome::Staged { .. } => staged += 1,
            ImportOutcome::Imported { .. } => imported += 1,
            outcome => {
                other += 1;
                writeln!(out, "{}: {}", r.path, serde_json::to_string(outcome)?)?;
            }
        }
    }
    lib.recompute_stale(&mut |_, _| {})?;
    writeln!(
        out,
        "{} activities: {staged} to review, {imported} imported, {other} other",
        report.reports.len()
    )?;
    if let Some(why) = report.stopped {
        bail!("the sync stopped early: {why}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use harrier_garmin::{Request, Response, Transport};

    /// Garmin Connect accepting the key `KEY`, with no activities.
    struct Connect;

    impl Transport for Connect {
        fn send(&self, r: &Request) -> harrier_garmin::Result<Response> {
            let (status, body) = if r.url.contains("/personalapitoken-service/") {
                match r.header_value("Authorization") {
                    Some("ApiKey KEY") => (200, "TOKEN"),
                    _ => (401, ""),
                }
            } else if r.url.contains("/userprofile-service/") {
                (200, r#"{"displayName": "Ada"}"#)
            } else {
                (200, "[]")
            };
            Ok(Response {
                status,
                body: body.into(),
            })
        }
    }

    fn text(buf: &[u8]) -> String {
        String::from_utf8_lossy(buf).into_owned()
    }

    #[test]
    fn keeps_a_pasted_key_syncs_and_forgets_it() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(&dir.path().join("lib")).unwrap();
        let account = GarminAccount::new(dir.path().join("key.json"), Box::new(Connect));
        let mut out = Vec::new();
        let mut none: &[u8] = b"";

        run(&lib, &account, GarminCommand::Status, &mut out, &mut none).unwrap();
        assert!(text(&out).starts_with("No Personal API key"));

        let mut pasted: &[u8] = b"WRONG\n";
        let wrong = run(
            &lib,
            &account,
            GarminCommand::SetKey { from: None },
            &mut out,
            &mut pasted,
        );
        assert!(wrong.is_err());
        assert!(text(&out).contains(KEY_PAGE));

        let mut pasted: &[u8] = b"KEY\n";
        let mut out = Vec::new();
        run(
            &lib,
            &account,
            GarminCommand::SetKey { from: None },
            &mut out,
            &mut pasted,
        )
        .unwrap();
        assert!(text(&out).contains("Connected to Garmin Connect as Ada"));

        let file = dir.path().join("connect-personal-api-key");
        std::fs::write(&file, "\n").unwrap();
        let from = |path: &Path| GarminCommand::SetKey {
            from: Some(path.to_path_buf()),
        };
        assert!(run(&lib, &account, from(&file), &mut out, &mut none).is_err());
        std::fs::write(&file, "KEY\n").unwrap();
        run(&lib, &account, from(&file), &mut out, &mut none).unwrap();

        let mut out = Vec::new();
        run(
            &lib,
            &account,
            GarminCommand::Sync { since: None },
            &mut out,
            &mut none,
        )
        .unwrap();
        assert!(text(&out).contains("0 activities"));

        let mut out = Vec::new();
        run(&lib, &account, GarminCommand::Status, &mut out, &mut none).unwrap();
        assert!(text(&out).starts_with("Connected as Ada"));
        assert!(!text(&out).contains("Last sync: never"));

        run(
            &lib,
            &account,
            GarminCommand::ForgetKey,
            &mut out,
            &mut none,
        )
        .unwrap();
        assert!(!account.connected());
    }

    #[cfg(unix)]
    #[test]
    fn gets_the_key_from_a_command() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(&dir.path().join("lib")).unwrap();
        let account = GarminAccount::new(dir.path().join("key.json"), Box::new(Connect));
        let mut none: &[u8] = b"";
        let mut run = |command| {
            let mut out = Vec::new();
            run(&lib, &account, command, &mut out, &mut none).map(|_| text(&out))
        };
        let set = |command: &str| GarminCommand::SetKeyCommand {
            command: command.into(),
        };

        let e = run(set("echo 'not logged in' >&2; exit 1")).unwrap_err();
        assert!(e.to_string().contains("not logged in"), "{e}");
        let done = run(set("printf KEY")).unwrap();
        assert!(
            done.contains("as Ada, with the key from `printf KEY`"),
            "{done}"
        );
        let status = run(GarminCommand::Status).unwrap();
        assert!(status.contains("Key: from `printf KEY`"), "{status}");
    }

    /// As under `pass-cli run --env-file .env -- harrier garmin …`.
    #[test]
    fn syncs_with_a_key_from_the_environment() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(&dir.path().join("lib")).unwrap();
        let account = GarminAccount::new(dir.path().join("key.json"), Box::new(Connect))
            .with_env_key(Some("KEY".into()));
        let mut none: &[u8] = b"";
        let mut run = |command| {
            let mut out = Vec::new();
            run(&lib, &account, command, &mut out, &mut none).map(|_| text(&out))
        };

        let status = run(GarminCommand::Status).unwrap();
        assert!(status.starts_with("Connected\n"), "{status}");
        assert!(status.contains("Key: from $GARMIN_PERSONAL_API_KEY"));
        let sync = run(GarminCommand::Sync { since: None }).unwrap();
        assert!(sync.contains("0 activities"));
        let file = dir.path().join("connect-personal-api-key");
        std::fs::write(&file, "KEY\n").unwrap();
        let e = run(GarminCommand::SetKey { from: Some(file) }).unwrap_err();
        assert!(
            e.to_string().contains("comes from GARMIN_PERSONAL_API_KEY"),
            "{e}"
        );
        let forgot = run(GarminCommand::ForgetKey).unwrap();
        assert!(forgot.contains("still used"));
        assert!(!dir.path().join("key.json").exists());
    }
}
