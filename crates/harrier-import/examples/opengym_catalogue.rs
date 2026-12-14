//! Writes `crates/harrier-import/src/opengym/catalogue.tsv` from a checkout
//! of openGym's `catalogue/exercises/`. Run through `just opengym-catalogue`,
//! which fetches that folder first.
//!
//! Usage: opengym_catalogue <catalogue/exercises dir> <out.tsv> [source]

use std::path::PathBuf;
use std::process::ExitCode;

use harrier_import::opengym::catalogue::{Entry, render};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [dir, out, rest @ ..] = args.as_slice() else {
        eprintln!("usage: opengym_catalogue <catalogue/exercises dir> <out.tsv> [source]");
        return ExitCode::FAILURE;
    };
    let source = rest.first().map_or("unknown commit", String::as_str);
    match read(dir) {
        Ok(entries) if entries.is_empty() => {
            eprintln!("no exercises in {dir}");
            ExitCode::FAILURE
        }
        Ok(entries) => match render(&entries, source)
            .and_then(|table| std::fs::write(out, table).map_err(|e| format!("{out}: {e}")))
        {
            Ok(()) => {
                let aliases = entries.iter().filter(|e| e.variant_of.is_some()).count();
                println!(
                    "{} exercises and {aliases} drawing aliases written to {out}",
                    entries.len() - aliases
                );
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        },
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

/// Every `<id>.json` in `dir`.
fn read(dir: &str) -> Result<Vec<Entry>, String> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("{dir}: {e}"))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "json"))
        .collect();
    paths.sort();
    paths
        .iter()
        .map(|p| {
            let bytes = std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
            serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", p.display()))
        })
        .collect()
}
