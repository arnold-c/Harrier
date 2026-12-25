//! `harrier`: bulk import and inspection of a Harrier library without the UI.

mod garmin;

use std::io::Write;
use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use harrier_core::{Channel, Sport};
use harrier_service::import::collect_files;
use harrier_service::{DuplicatePolicy, ImportOutcome, Library};
use harrier_store::activities::ActivityFilter;

#[derive(Parser)]
#[command(name = "harrier", version, about)]
struct Cli {
    /// Library folder. Defaults to $HARRIER_LIBRARY, then the app's folder.
    #[arg(long, global = true, env = "HARRIER_LIBRARY")]
    library: Option<PathBuf>,
    /// The athlete to act as, by id or name. Defaults to the athlete used
    /// most recently.
    #[arg(long, global = true)]
    athlete: Option<String>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Import files or folders of FIT, GPX, TCX, Liftosaur (CSV or JSON) and
    /// openGym (CSV or backup) files.
    Import {
        paths: Vec<PathBuf>,
        /// What to do with likely duplicates: ask (report), skip, replace,
        /// merge or keep.
        #[arg(long, default_value = "ask")]
        duplicates: String,
    },
    /// Import an entire GoldenCheetah athlete folder (profile, measurements,
    /// dated CP/zones, seasons, activities and segments).
    ImportGc {
        /// Path to the GoldenCheetah athlete folder (containing `config/` and `activities/`).
        folder: PathBuf,
        /// What to do with likely duplicate activities: ask, skip, replace, merge or keep.
        #[arg(long, default_value = "skip")]
        duplicates: String,
    },
    /// List activities, newest first.
    List {
        #[arg(long)]
        sport: Option<String>,
        #[arg(long)]
        text: Option<String>,
        #[arg(long, default_value_t = 50)]
        limit: u32,
    },
    /// Show an activity's summary and laps as JSON.
    Show { id: i64 },
    /// Write an activity's 1 Hz channels as CSV.
    Streams {
        id: i64,
        /// Comma-separated channels; all when omitted.
        #[arg(long, value_delimiter = ',')]
        channels: Vec<String>,
    },
    /// Connect to Garmin Connect's Personal API and fetch new activities
    /// from it.
    #[command(
        after_help = "A key in $GARMIN_PERSONAL_API_KEY takes the place of the kept one, \
        so a password manager can supply it, as in\n  \
        pass-cli run --env-file .env -- harrier garmin sync\n\
        with GARMIN_PERSONAL_API_KEY=pass://<vault>/<item>/<field> in .env."
    )]
    Garmin {
        /// The file the Personal API key is kept in. Defaults to
        /// $HARRIER_GARMIN_KEY_FILE, then the athlete's own, beside the
        /// app's folder. Its token cache sits beside it.
        #[arg(long, env = "HARRIER_GARMIN_KEY_FILE")]
        key_file: Option<PathBuf>,
        #[command(subcommand)]
        command: garmin::GarminCommand,
    },
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let root = cli
        .library
        .or_else(harrier_service::default_library_dir)
        .context("no library folder: pass --library or set HARRIER_LIBRARY")?;
    let lib = Library::open(&root).with_context(|| format!("opening {}", root.display()))?;
    let lib = match &cli.athlete {
        Some(athlete) => lib.for_athlete(athlete_id(&lib, athlete)?),
        None => lib,
    };
    let mut out = std::io::stdout().lock();
    match cli.command {
        Command::Import { paths, duplicates } => import(&lib, &paths, &duplicates, &mut out),
        Command::ImportGc { folder, duplicates } => import_gc(&lib, &folder, &duplicates, &mut out),
        Command::List { sport, text, limit } => list(&lib, sport, text, limit, &mut out),
        Command::Show { id } => show(&lib, id, &mut out),
        Command::Streams { id, channels } => dump_streams(&lib, id, &channels, &mut out),
        Command::Garmin { key_file, command } => {
            let account = garmin::account(&lib, key_file)?;
            garmin::run(
                &lib,
                &account,
                command,
                &mut out,
                &mut std::io::stdin().lock(),
            )
        }
    }
}

/// The athlete `athlete` names: their id, else their name, ignoring case.
fn athlete_id(lib: &Library, athlete: &str) -> Result<harrier_core::AthleteId> {
    let athletes = lib.athletes()?;
    athletes
        .iter()
        .find(|a| a.id.to_string() == athlete.trim())
        .or_else(|| {
            athletes
                .iter()
                .find(|a| a.name.eq_ignore_ascii_case(athlete.trim()))
        })
        .map(|a| a.id)
        .with_context(|| {
            let names: Vec<String> = athletes
                .iter()
                .map(|a| format!("{} ({})", a.name, a.id))
                .collect();
            format!("no athlete {athlete}; the library has {}", names.join(", "))
        })
}

fn import(lib: &Library, paths: &[PathBuf], duplicates: &str, out: &mut impl Write) -> Result<()> {
    let policy: DuplicatePolicy =
        serde_json::from_value(serde_json::Value::String(duplicates.into()))
            .with_context(|| format!("unknown duplicate policy {duplicates}"))?;
    let files = collect_files(paths)?;
    let (mut imported, mut other) = (0, 0);
    for file in &files {
        for r in lib.import_file(file, policy) {
            match &r.outcome {
                ImportOutcome::Imported { .. } => imported += 1,
                outcome => {
                    other += 1;
                    writeln!(
                        out,
                        "{}#{}: {}",
                        r.path,
                        r.index,
                        serde_json::to_string(outcome)?
                    )?;
                }
            }
        }
    }
    let computed = lib.recompute_stale(&mut |_, _| {})?;
    writeln!(
        out,
        "{} files: {imported} imported, {other} not imported; metrics computed for {computed}",
        files.len()
    )?;
    Ok(())
}

fn import_gc(
    lib: &Library,
    folder: &PathBuf,
    duplicates: &str,
    out: &mut impl Write,
) -> Result<()> {
    let policy: DuplicatePolicy =
        serde_json::from_value(serde_json::Value::String(duplicates.into()))
            .with_context(|| format!("unknown duplicate policy {duplicates}"))?;
    let (summary, _reports) = lib.import_gc_athlete(folder, policy, &mut |_, _, _| {})?;
    writeln!(out, "{}", serde_json::to_string_pretty(&summary)?)?;
    Ok(())
}

fn list(
    lib: &Library,
    sport: Option<String>,
    text: Option<String>,
    limit: u32,
    out: &mut impl Write,
) -> Result<()> {
    let sports = sport
        .map(|s| s.parse::<Sport>())
        .transpose()?
        .into_iter()
        .collect();
    let filter = ActivityFilter {
        text,
        sports,
        limit: Some(limit),
        ..Default::default()
    };
    for a in lib.list_activities(&filter)? {
        let f = &a.fields;
        writeln!(
            out,
            "{:>6}  {}  {:<8} {:>7.1} km {:>6.0} min  {}",
            a.id,
            a.local_date(),
            f.sport,
            f.distance_m.unwrap_or(0.0) / 1000.0,
            f.duration_s / 60.0,
            f.name
        )?;
    }
    Ok(())
}

fn show(lib: &Library, id: i64, out: &mut impl Write) -> Result<()> {
    let json = serde_json::json!({
        "activity": lib.activity(id)?,
        "laps": lib.laps(id)?,
        "metrics": lib.activity_metrics(id)?,
        "channels": lib.available_channels(id)?,
    });
    writeln!(out, "{}", serde_json::to_string_pretty(&json)?)?;
    Ok(())
}

fn dump_streams(lib: &Library, id: i64, names: &[String], out: &mut impl Write) -> Result<()> {
    let channels = names
        .iter()
        .map(|n| n.parse::<Channel>())
        .collect::<Result<Vec<_>, _>>()?;
    let streams = lib.streams(id, &channels)?;
    let cols: Vec<_> = streams.channels().collect();
    let header: Vec<&str> = std::iter::once("t")
        .chain(cols.iter().map(|(c, _)| c.as_str()))
        .collect();
    writeln!(out, "{}", header.join(","))?;
    for i in 0..streams.len() {
        let row: Vec<String> = std::iter::once(i.to_string())
            .chain(cols.iter().map(|(_, v)| {
                if v[i].is_finite() {
                    v[i].to_string()
                } else {
                    String::new()
                }
            }))
            .collect();
        writeln!(out, "{}", row.join(","))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_lists_and_dumps() {
        harrier_fixtures::require!("activities");
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let fixtures = harrier_fixtures::path("activities");
        let mut buf = Vec::new();
        import(&lib, &[fixtures], "ask", &mut buf).unwrap();
        assert!(String::from_utf8_lossy(&buf).contains("3 imported"));

        let mut listing = Vec::new();
        list(&lib, Some("bike".into()), None, 10, &mut listing).unwrap();
        assert_eq!(String::from_utf8_lossy(&listing).lines().count(), 1);

        let id = lib.list_activities(&ActivityFilter::default()).unwrap()[0].id;
        let mut csv = Vec::new();
        dump_streams(&lib, id, &["hr".into()], &mut csv).unwrap();
        assert!(String::from_utf8_lossy(&csv).starts_with("t,hr\n0,"));
    }

    #[test]
    fn athletes_are_named_by_id_or_name() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Library::open(dir.path()).unwrap();
        let sam = lib.create_athlete("Sam").unwrap().id;
        assert_eq!(athlete_id(&lib, "sam").unwrap(), sam);
        assert_eq!(athlete_id(&lib, &sam.to_string()).unwrap(), sam);
        let e = athlete_id(&lib, "Alex").unwrap_err().to_string();
        assert!(e.contains("Sam (2)"), "{e}");
    }
}
