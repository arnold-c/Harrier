//! `harrier garmin …`: signing in to Garmin Connect and syncing from it.

use std::io::{BufRead, Write};
use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use chrono::NaiveDate;
use clap::Subcommand;
use harrier_garmin::{Url, sign_in};
use harrier_service::garmin::GarminAccount;
use harrier_service::{ImportOutcome, Library};

#[derive(Subcommand)]
pub enum GarminCommand {
    /// Show whether Harrier is signed in, and how the last sync went.
    Status,
    /// Sign in: open the printed page in a browser, sign in, then paste the
    /// address the page ends on (it holds `ticket=ST-…`).
    SignIn {
        /// That address, instead of pasting it.
        #[arg(long)]
        url: Option<String>,
    },
    /// Sign in with tokens python-garminconnect saved: its
    /// `garmin_tokens.json`, or the folder holding it (`~/.garminconnect`).
    UseTokens { path: PathBuf },
    /// Forget the sign-in.
    SignOut,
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

/// The account in `tokens`, else the default token file.
pub fn account(tokens: Option<PathBuf>) -> Result<GarminAccount> {
    Ok(match tokens {
        Some(path) => GarminAccount::new(path, Box::new(harrier_garmin::Http::default())),
        None => GarminAccount::default_account()?,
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
        GarminCommand::SignIn { url } => {
            let url = match url {
                Some(u) => u,
                None => ask_for_address(out, input)?,
            };
            let parsed = Url::parse(url.trim()).context("not a web address")?;
            let Some(ticket) = sign_in::ticket_in(&parsed) else {
                bail!("that address holds no sign-in ticket (ticket=ST-…)");
            };
            let name = account.sign_in(&ticket)?;
            lib.garmin_signed_in(name.clone())?;
            signed_in(name, account, out)
        }
        GarminCommand::UseTokens { path } => {
            let name = account.use_tokens_from(&path)?;
            lib.garmin_signed_in(name.clone())?;
            signed_in(name, account, out)
        }
        GarminCommand::SignOut => {
            account.sign_out()?;
            lib.garmin_signed_in(None)?;
            writeln!(out, "Signed out of Garmin Connect")?;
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

fn ask_for_address(out: &mut impl Write, input: &mut impl BufRead) -> Result<String> {
    writeln!(
        out,
        "Open this page in a browser and sign in:\n\n  {}\n\n\
         The page ends on an address holding ticket=ST-…; paste it here:",
        sign_in::page_url()
    )?;
    out.flush()?;
    let mut line = String::new();
    input.read_line(&mut line)?;
    Ok(line)
}

fn signed_in(name: Option<String>, account: &GarminAccount, out: &mut impl Write) -> Result<()> {
    writeln!(
        out,
        "Signed in to Garmin Connect{} (tokens in {})",
        name.map(|n| format!(" as {n}")).unwrap_or_default(),
        account.tokens_path().display()
    )?;
    Ok(())
}

fn status(lib: &Library, account: &GarminAccount, out: &mut impl Write) -> Result<()> {
    let s = lib.garmin_status(Some(account))?;
    let options = lib.garmin_options()?;
    match (s.signed_in, &s.account) {
        (true, Some(name)) => writeln!(out, "Signed in as {name}")?,
        (true, None) => writeln!(out, "Signed in")?,
        (false, _) => writeln!(out, "Not signed in")?,
    }
    writeln!(out, "Tokens: {}", account.tokens_path().display())?;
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

    /// Garmin Connect accepting any ticket, with no activities.
    struct Connect;

    impl Transport for Connect {
        fn send(&self, r: &Request) -> harrier_garmin::Result<Response> {
            let body = if r.url.contains("/oauth/token") {
                r#"{"access_token": "A", "refresh_token": "R"}"#
            } else if r.url.contains("/userprofile-service/") {
                r#"{"fullName": "Ada"}"#
            } else {
                "[]"
            };
            Ok(Response {
                status: 200,
                body: body.into(),
            })
        }
    }

    fn text(buf: &[u8]) -> String {
        String::from_utf8_lossy(buf).into_owned()
    }

    #[test]
    fn signs_in_with_a_pasted_address_syncs_and_signs_out() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(&dir.path().join("lib")).unwrap();
        let account = GarminAccount::new(dir.path().join("tokens.json"), Box::new(Connect));
        let mut out = Vec::new();
        let mut none: &[u8] = b"";

        run(&lib, &account, GarminCommand::Status, &mut out, &mut none).unwrap();
        assert!(text(&out).starts_with("Not signed in"));

        let mut pasted: &[u8] = b"https://www.example.com/?ticket=ST-1\n";
        let wrong = run(
            &lib,
            &account,
            GarminCommand::SignIn { url: None },
            &mut out,
            &mut pasted,
        );
        assert!(wrong.is_err());
        assert!(text(&out).contains("https://sso.garmin.com/sso/signin?"));

        let mut pasted: &[u8] = b"https://sso.garmin.com/sso/embed?ticket=ST-1\n";
        let mut out = Vec::new();
        run(
            &lib,
            &account,
            GarminCommand::SignIn { url: None },
            &mut out,
            &mut pasted,
        )
        .unwrap();
        assert!(text(&out).contains("Signed in to Garmin Connect as Ada"));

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
        assert!(text(&out).starts_with("Signed in as Ada"));
        assert!(!text(&out).contains("Last sync: never"));

        run(&lib, &account, GarminCommand::SignOut, &mut out, &mut none).unwrap();
        assert!(!account.signed_in());
    }
}
