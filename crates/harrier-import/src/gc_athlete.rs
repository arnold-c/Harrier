//! Direct reader for a GoldenCheetah athlete folder (`<athlete>/`):
//!
//! - `config/athlete-preferences.ini`: athlete nickname, height, default weight,
//!   sex, and per-sport CP vs FTP zone anchor preference (`useforftp*`).
//! - `config/bodymeasures.json`, `hrvmeasures.json`, `nutritionmeasures.json`
//!   (and legacy `bodymeasures.xml` / `hrmmeasures.xml`): dated body, HRV and
//!   nutrition measurements.
//! - `config/*.zones`: dated CP, W′, FTP, AeT, LTHR, RestHR, MaxHR and CV
//!   thresholds plus percentage-based and fixed training zones for every sport.
//! - `config/seasons.xml`: seasons, phases/blocks, and events.
//! - `config/routes.xml`: user-defined GPS segments/routes.
//! - `activities/*.json`: activity files (parsed separately by [`crate::goldencheetah`]).

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use chrono::{DateTime, NaiveDate, NaiveTime, Timelike};
use harrier_core::calendar::{Event, EventKind, Priority, Season, SeasonKind};
use harrier_core::{BodyMetric, Sport, Threshold, ThresholdKind, ZoneBound, ZoneKind, ZoneSet};
use serde_json::Value;

use crate::xml::{Node, walk};
use crate::{ImportError, Result};

/// Hints read from `config/athlete-preferences.ini`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GcProfileHints {
    pub name: Option<String>,
    pub sex: Option<String>,
    pub height_cm: Option<f64>,
    pub default_weight_kg: Option<f64>,
    /// Sports where GC's `[cp] useforftp<sport>=1` anchors power zones to FTP
    /// instead of CP. Key is lowercased GC sport key (`""` for cycling).
    pub use_ftp_for_zones: HashMap<String, bool>,
}

/// A GPS route/segment read from `config/routes.xml`.
#[derive(Debug, Clone, PartialEq)]
pub struct GcRoute {
    pub name: String,
    pub gc_id: Option<String>,
    /// `(lat, lon)` pairs in degrees.
    pub points: Vec<(f64, f64)>,
}

/// Everything discovered in a GoldenCheetah athlete folder.
#[derive(Debug, Clone, Default)]
pub struct GcAthleteImport {
    pub profile: GcProfileHints,
    pub body_metrics: Vec<BodyMetric>,
    pub thresholds: Vec<Threshold>,
    pub zone_sets: Vec<ZoneSet>,
    pub seasons: Vec<Season>,
    pub events: Vec<Event>,
    pub routes: Vec<GcRoute>,
    pub activity_files: Vec<PathBuf>,
    pub warnings: Vec<String>,
}

/// True if `dir` looks like a GoldenCheetah athlete folder (has `activities/`
/// or `config/` with GC config files).
pub fn looks_like_athlete_dir(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    let config = dir.join("config");
    let activities = dir.join("activities");
    let has_gc_config = config.is_dir()
        && [
            "power.zones",
            "hr.zones",
            "routes.xml",
            "seasons.xml",
            "bodymeasures.json",
            "bodymeasures.xml",
            "athlete-preferences.ini",
        ]
        .iter()
        .any(|f| config.join(f).is_file());
    has_gc_config || (activities.is_dir() && dir.join("metadata.xml").is_file())
}

/// Reads all supported config files and lists activity `.json` files in a
/// GoldenCheetah athlete directory. Non-fatal issues with individual files are
/// collected into [`GcAthleteImport::warnings`].
pub fn read_athlete_dir(root: &Path) -> Result<GcAthleteImport> {
    if !root.is_dir() {
        return Err(ImportError::Invalid(format!(
            "{} is not a directory",
            root.display()
        )));
    }
    let mut out = GcAthleteImport::default();
    let config = root.join("config");

    if config.is_dir() {
        // 1. Athlete preferences
        let prefs_path = config.join("athlete-preferences.ini");
        if prefs_path.is_file() {
            match std::fs::read_to_string(&prefs_path) {
                Ok(text) => out.profile = parse_preferences_ini(&text),
                Err(e) => out.warnings.push(format!("athlete-preferences.ini: {e}")),
            }
        }

        // 2. Body, HRV, nutrition measurements (JSON and legacy XML)
        read_all_measures(&config, &mut out);

        // 3. Training zones & dated thresholds (`*.zones`)
        read_all_zones(&config, &mut out);

        // 4. Seasons & events (`seasons.xml`)
        let seasons_path = config.join("seasons.xml");
        if seasons_path.is_file() {
            match std::fs::read(&seasons_path)
                .map_err(ImportError::from)
                .and_then(|b| parse_seasons_xml(&b))
            {
                Ok((seasons, events)) => {
                    out.seasons = seasons;
                    out.events = events;
                }
                Err(e) => out.warnings.push(format!("seasons.xml: {e}")),
            }
        }

        // 5. Segments / routes (`routes.xml`)
        let routes_path = config.join("routes.xml");
        if routes_path.is_file() {
            match std::fs::read(&routes_path)
                .map_err(ImportError::from)
                .and_then(|b| parse_routes_xml(&b))
            {
                Ok(routes) => out.routes = routes,
                Err(e) => out.warnings.push(format!("routes.xml: {e}")),
            }
        }
    }

    // 6. Activity `.json` files under `activities/`
    let activities_dir = root.join("activities");
    if activities_dir.is_dir() {
        let mut files: Vec<PathBuf> = std::fs::read_dir(&activities_dir)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.is_file()
                    && !p
                        .file_name()
                        .is_some_and(|n| n.to_string_lossy().starts_with('.'))
                    && p.extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
            })
            .collect();
        files.sort();
        out.activity_files = files;
    }

    Ok(out)
}

// ---- athlete-preferences.ini ------------------------------------------------

pub fn parse_preferences_ini(text: &str) -> GcProfileHints {
    let mut hints = GcProfileHints::default();
    let mut section = String::new();
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if let Some(s) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            section = s.trim().to_ascii_lowercase();
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        match section.as_str() {
            "general" => match key.to_ascii_lowercase().as_str() {
                "nickname" if !val.is_empty() => hints.name = Some(val.to_string()),
                "height" => {
                    if let Ok(h) = val.parse::<f64>()
                        && h.is_finite()
                        && h > 0.0
                    {
                        // GC stores height in metres (e.g. 1.80); guard in case cm was written.
                        hints.height_cm = Some(if h < 3.0 { h * 100.0 } else { h });
                    }
                }
                "weight" => {
                    if let Ok(w) = val.parse::<f64>()
                        && w.is_finite()
                        && w > 0.0
                    {
                        hints.default_weight_kg = Some(w);
                    }
                }
                "sex" => match val {
                    "0" => hints.sex = Some("male".into()),
                    "1" => hints.sex = Some("female".into()),
                    _ => {}
                },
                _ => {}
            },
            "cp" => {
                let lower = key.to_ascii_lowercase();
                if let Some(rest) = lower.strip_prefix("useforftp") {
                    let sport_key = rest.replace("%20", " ");
                    let use_ftp = val == "1" || val.eq_ignore_ascii_case("true");
                    hints.use_ftp_for_zones.insert(sport_key, use_ftp);
                }
            }
            _ => {}
        }
    }
    hints
}

// ---- body / HRV / nutrition measurements ------------------------------------

fn read_all_measures(config: &Path, out: &mut GcAthleteImport) {
    const JSON_FILES: &[(&str, MeasureGroup)] = &[
        ("bodymeasures.json", MeasureGroup::Body),
        ("hrvmeasures.json", MeasureGroup::Hrv),
        ("nutritionmeasures.json", MeasureGroup::Nutrition),
    ];
    for &(filename, group) in JSON_FILES {
        let path = config.join(filename);
        if path.is_file() {
            match std::fs::read(&path)
                .map_err(ImportError::from)
                .and_then(|b| parse_measures_json(&b, group, filename))
            {
                Ok(rows) => out.body_metrics.extend(rows),
                Err(e) => out.warnings.push(format!("{filename}: {e}")),
            }
        }
    }
    // Legacy XML measurement files (GC <= 3.5)
    for &(filename, group) in &[
        ("bodymeasures.xml", MeasureGroup::Body),
        ("hrmmeasures.xml", MeasureGroup::Hrv),
    ] {
        let path = config.join(filename);
        if path.is_file() && !config.join(filename.replace(".xml", ".json")).is_file() {
            match std::fs::read(&path)
                .map_err(ImportError::from)
                .and_then(|b| parse_measures_xml(&b, group, filename))
            {
                Ok(rows) => out.body_metrics.extend(rows),
                Err(e) => out.warnings.push(format!("{filename}: {e}")),
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MeasureGroup {
    Body,
    Hrv,
    Nutrition,
}

fn measure_field_mapping(group: MeasureGroup, field: &str) -> Option<(&'static str, &'static str)> {
    match group {
        MeasureGroup::Body => match field {
            "weightkg" => Some(("weight", "kg")),
            "fatpercent" => Some(("body_fat", "%")),
            "fatkg" => Some(("fat_mass", "kg")),
            "musclekg" => Some(("muscle_mass", "kg")),
            "boneskg" => Some(("bone_mass", "kg")),
            "leankg" => Some(("lean_mass", "kg")),
            _ => None,
        },
        MeasureGroup::Hrv => match field {
            "rmssd" => Some(("hrv", "ms")),
            "hr" => Some(("resting_hr", "bpm")),
            "sdnn" => Some(("hrv_sdnn", "ms")),
            "avnn" => Some(("hrv_avnn", "ms")),
            "pnn50" => Some(("hrv_pnn50", "%")),
            "recovery_points" => Some(("recovery_points", "pts")),
            "lf" => Some(("hrv_lf", "ms²")),
            "hf" => Some(("hrv_hf", "ms²")),
            _ => None,
        },
        MeasureGroup::Nutrition => match field {
            "energy" => Some(("calories", "kcal")),
            "cho" => Some(("carbs", "g")),
            "pro" => Some(("protein", "g")),
            "fat" => Some(("fat", "g")),
            _ => None,
        },
    }
}

fn timestamp_to_date_time(when: i64) -> Option<(NaiveDate, Option<NaiveTime>)> {
    let dt = DateTime::from_timestamp(when, 0)?;
    let date = dt.date_naive();
    let t = dt.time();
    let time = if t.hour() == 0 && t.minute() == 0 && t.second() == 0 {
        None
    } else {
        Some(t)
    };
    Some((date, time))
}

/// Parses GoldenCheetah `*measures.json` (`bodymeasures.json`, `hrvmeasures.json`,
/// `nutritionmeasures.json`). Zero/negative values are skipped because GC writes
/// `0` for unrecorded fields.
pub fn parse_measures_json(
    bytes: &[u8],
    group: MeasureGroup,
    source_name: &str,
) -> Result<Vec<BodyMetric>> {
    let text = String::from_utf8_lossy(bytes);
    let json: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|e| ImportError::Json(e.to_string()))?;
    let Some(items) = json.get("measures").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let source = format!("goldencheetah:{source_name}");
    let mut out = Vec::new();
    for entry in items.iter().filter_map(Value::as_object) {
        let Some(when) = entry.get("when").and_then(Value::as_i64) else {
            continue;
        };
        let Some((date, time)) = timestamp_to_date_time(when) else {
            continue;
        };
        for (key, val) in entry {
            let Some((kind, unit)) =
                measure_field_mapping(group, key.to_ascii_lowercase().as_str())
            else {
                continue;
            };
            let Some(v) = val.as_f64() else { continue };
            if !v.is_finite() || v <= 0.0 {
                continue;
            }
            out.push(BodyMetric {
                id: None,
                date,
                time,
                kind: kind.into(),
                value: v,
                unit: unit.into(),
                source: source.clone(),
            });
        }
    }
    Ok(out)
}

/// Parses legacy GoldenCheetah `bodymeasures.xml` / `hrmmeasures.xml`.
pub fn parse_measures_xml(
    bytes: &[u8],
    group: MeasureGroup,
    source_name: &str,
) -> Result<Vec<BodyMetric>> {
    let source = format!("goldencheetah:{source_name}");
    let mut out = Vec::new();
    let mut cur_when: Option<(NaiveDate, Option<NaiveTime>)> = None;
    let mut cur_vals: Vec<(String, f64)> = Vec::new();

    walk(bytes, |node| match node {
        Node::Open { path, .. }
            if path
                .last()
                .is_some_and(|n| n.eq_ignore_ascii_case("measure")) =>
        {
            cur_when = None;
            cur_vals.clear();
        }
        Node::Text { path, text } if path.len() >= 2 => {
            let leaf = path.last().unwrap().to_ascii_lowercase();
            if leaf == "when" {
                if let Ok(ts) = text.parse::<i64>() {
                    cur_when = timestamp_to_date_time(ts);
                } else if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(text) {
                    let utc = dt.to_utc();
                    cur_when = timestamp_to_date_time(utc.timestamp());
                } else if let Ok(d) = NaiveDate::parse_from_str(text, "%Y/%m/%d")
                    .or_else(|_| NaiveDate::parse_from_str(text, "%Y-%m-%d"))
                {
                    cur_when = Some((d, None));
                }
            } else if let Ok(v) = text.parse::<f64>()
                && v.is_finite()
                && v > 0.0
            {
                cur_vals.push((leaf, v));
            }
        }
        Node::Close { path }
            if path
                .last()
                .is_some_and(|n| n.eq_ignore_ascii_case("measure")) =>
        {
            if let Some((date, time)) = cur_when.take() {
                for (field, value) in cur_vals.drain(..) {
                    if let Some((kind, unit)) = measure_field_mapping(group, &field) {
                        out.push(BodyMetric {
                            id: None,
                            date,
                            time,
                            kind: kind.into(),
                            value,
                            unit: unit.into(),
                            source: source.clone(),
                        });
                    }
                }
            } else {
                cur_vals.clear();
            }
        }
        _ => {}
    })?;
    Ok(out)
}

// ---- *.zones (CP, thresholds, training zones with date ranges) --------------

fn read_all_zones(config: &Path, out: &mut GcAthleteImport) {
    let Ok(entries) = std::fs::read_dir(config) else {
        return;
    };
    let mut zone_files: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("zones"))
        })
        .collect();
    zone_files.sort();

    for path in zone_files {
        let Some(fname) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let Some((gc_sport_key, sport, sub_sport, kind)) = classify_zones_filename(fname) else {
            continue;
        };
        let use_ftp = out
            .profile
            .use_ftp_for_zones
            .get(&gc_sport_key)
            .copied()
            .unwrap_or(false);
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                let (thresholds, zone_sets) =
                    parse_zones_file(&text, sport, sub_sport.as_deref(), kind, use_ftp, fname);
                out.thresholds.extend(thresholds);
                out.zone_sets.extend(zone_sets);
            }
            Err(e) => out.warnings.push(format!("{fname}: {e}")),
        }
    }
}

/// Maps a GoldenCheetah `.zones` filename (e.g. `power.zones`, `run-hr.zones`,
/// `swim-pace.zones`, `xc skiing-power.zones`) to `(gc_sport_key, sport, sub_sport, zone_kind)`.
fn classify_zones_filename(
    fname: &str,
) -> Option<(String, Option<Sport>, Option<String>, ZoneKind)> {
    let stem = fname.strip_suffix(".zones")?.to_ascii_lowercase();
    let (prefix, kind) = if stem == "power" {
        ("", ZoneKind::Power)
    } else if stem == "hr" {
        ("", ZoneKind::Hr)
    } else if stem == "pace" {
        ("", ZoneKind::Pace)
    } else if let Some(p) = stem.strip_suffix("-power") {
        (p, ZoneKind::Power)
    } else if let Some(p) = stem.strip_suffix("-hr") {
        (p, ZoneKind::Hr)
    } else if let Some(p) = stem.strip_suffix("-pace") {
        (p, ZoneKind::Pace)
    } else {
        return None;
    };

    let (sport, sub_sport) = match prefix {
        // In GoldenCheetah, unprefixed `power.zones` and `hr.zones` are Bike,
        // and unprefixed `pace.zones` is Run.
        "" => match kind {
            ZoneKind::Pace => (Some(Sport::Run), None),
            ZoneKind::Power | ZoneKind::Hr => (Some(Sport::Bike), None),
        },
        "bike" | "cycling" => (Some(Sport::Bike), None),
        "run" | "running" => (Some(Sport::Run), None),
        "swim" | "swimming" => (Some(Sport::Swim), None),
        "row" | "rowing" => (Some(Sport::Row), None),
        "erg" => (Some(Sport::Row), Some("indoor_rowing".into())),
        "hike" | "hiking" => (Some(Sport::Hike), None),
        "walk" | "walking" => (Some(Sport::Walk), None),
        "ski" | "skiing" => (Some(Sport::Ski), None),
        "xc skiing" => (Some(Sport::Ski), Some("xc_skiing".into())),
        "alpine skiing" => (Some(Sport::Ski), Some("resort".into())),
        "training" | "gym" | "strength" => (Some(Sport::Strength), None),
        other => (Some(Sport::Other), Some(other.replace(' ', "_"))),
    };

    Some((prefix.to_string(), sport, sub_sport, kind))
}

#[derive(Debug, Clone)]
struct ParsedZoneLine {
    name: String,
    bound: ZoneBound,
}

#[derive(Debug, Clone)]
struct ParsedRange {
    valid_from: NaiveDate,
    thresholds: Vec<(ThresholdKind, f64)>,
    zones: Vec<ParsedZoneLine>,
}

fn parse_gc_date(s: &str) -> Option<NaiveDate> {
    let s = s.trim();
    NaiveDate::parse_from_str(s, "%Y/%m/%d")
        .or_else(|_| NaiveDate::parse_from_str(s, "%Y-%m-%d"))
        .ok()
}

fn parse_zone_line(
    line: &str,
    kind: ZoneKind,
    power_anchor: ThresholdKind,
) -> Option<ParsedZoneLine> {
    let parts: Vec<&str> = line.split(',').map(str::trim).collect();
    if parts.len() < 3 {
        return None;
    }
    let short = parts[0];
    let desc = parts[1];
    let raw_low = parts[2];
    if short.is_empty() || raw_low.is_empty() {
        return None;
    }
    let name = if desc.is_empty() || desc.eq_ignore_ascii_case(short) {
        short.to_string()
    } else if desc
        .to_ascii_lowercase()
        .starts_with(&short.to_ascii_lowercase())
    {
        desc.to_string()
    } else {
        format!("{short} {desc}")
    };

    let bound = if let Some(pct_str) = raw_low.strip_suffix('%') {
        let pct: f64 = pct_str.trim().parse().ok()?;
        if !pct.is_finite() {
            return None;
        }
        if pct == 0.0 {
            ZoneBound::FLOOR
        } else {
            let anchor = match kind {
                ZoneKind::Power => power_anchor,
                ZoneKind::Hr => ThresholdKind::Lthr,
                ZoneKind::Pace => ThresholdKind::ThresholdPace,
            };
            ZoneBound::percent(pct, anchor)
        }
    } else {
        let val: f64 = raw_low.parse().ok()?;
        if !val.is_finite() {
            return None;
        }
        let canonical = match kind {
            // GoldenCheetah stores pace zone bounds in km/h; Harrier uses m/s.
            ZoneKind::Pace => val / 3.6,
            ZoneKind::Power | ZoneKind::Hr => val,
        };
        ZoneBound::Fixed { value: canonical }
    };

    Some(ParsedZoneLine { name, bound })
}

fn parse_kv_pairs(text: &str, kind: ZoneKind, out: &mut Vec<(ThresholdKind, f64)>) {
    // Entries can be comma-separated (`LT=176, RestHr=55, MaxHr=199, AeT=158`)
    // or one per line (`CP=275\nAeT=234\nFTP=275\nW'=20000\nPmax=1000`).
    for piece in text.split(',') {
        let piece = piece.trim();
        let Some((k, v)) = piece.split_once('=') else {
            continue;
        };
        let key = k.trim().to_ascii_lowercase();
        let Ok(val) = v.trim().parse::<f64>() else {
            continue;
        };
        if !val.is_finite() || val <= 0.0 {
            continue;
        }
        let mapped = match (kind, key.as_str()) {
            (ZoneKind::Power, "cp") => Some((ThresholdKind::Cp, val)),
            (ZoneKind::Power, "ftp") => Some((ThresholdKind::Ftp, val)),
            (ZoneKind::Power, "w'") => Some((ThresholdKind::WPrime, val)),
            (ZoneKind::Power, "aet") => Some((ThresholdKind::AetPower, val)),
            (ZoneKind::Hr, "lt" | "lthr") => Some((ThresholdKind::Lthr, val)),
            (ZoneKind::Hr, "resthr") => Some((ThresholdKind::RestHr, val)),
            (ZoneKind::Hr, "maxhr") => Some((ThresholdKind::MaxHr, val)),
            (ZoneKind::Hr, "aet") => Some((ThresholdKind::AetHr, val)),
            // GoldenCheetah stores pace CV and AeT in km/h (both run and swim);
            // convert to m/s for Harrier.
            (ZoneKind::Pace, "cv") => Some((ThresholdKind::ThresholdPace, val / 3.6)),
            (ZoneKind::Pace, "aet") => Some((ThresholdKind::AetPace, val / 3.6)),
            _ => None,
        };
        if let Some((tk, tv)) = mapped {
            if let Some(slot) = out.iter_mut().find(|(k, _)| *k == tk) {
                slot.1 = tv;
            } else {
                out.push((tk, tv));
            }
        }
    }
}

/// Parses a single GoldenCheetah `.zones` file. Returns empty vectors when the
/// file contains only `DEFAULTS:` and no dated ranges (untouched sports).
pub fn parse_zones_file(
    text: &str,
    sport: Option<Sport>,
    sub_sport: Option<&str>,
    kind: ZoneKind,
    use_ftp_for_power_zones: bool,
    source_name: &str,
) -> (Vec<Threshold>, Vec<ZoneSet>) {
    let power_anchor = if use_ftp_for_power_zones {
        ThresholdKind::Ftp
    } else {
        ThresholdKind::Cp
    };
    let mut defaults: Vec<ParsedZoneLine> = Vec::new();
    let mut ranges: Vec<ParsedRange> = Vec::new();
    let mut in_defaults = false;

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.eq_ignore_ascii_case("DEFAULTS:") {
            in_defaults = true;
            continue;
        }

        // Check for dated header: `YYYY/MM/DD: ...` or `FROM=YYYY/MM/DD ...`
        if let Some((head, rest)) = line.split_once(':')
            && let Some(date) = parse_gc_date(head)
        {
            in_defaults = false;
            let mut thresholds = Vec::new();
            parse_kv_pairs(rest, kind, &mut thresholds);
            ranges.push(ParsedRange {
                valid_from: date,
                thresholds,
                zones: Vec::new(),
            });
            continue;
        }
        if let Some(rest) = line
            .strip_prefix("FROM=")
            .or_else(|| line.strip_prefix("from="))
        {
            let date_tok = rest.split([' ', '\t', ',']).next().unwrap_or("");
            if let Some(date) = parse_gc_date(date_tok) {
                in_defaults = false;
                let mut thresholds = Vec::new();
                parse_kv_pairs(rest, kind, &mut thresholds);
                ranges.push(ParsedRange {
                    valid_from: date,
                    thresholds,
                    zones: Vec::new(),
                });
                continue;
            }
        }

        if in_defaults {
            if let Some(z) = parse_zone_line(line, kind, power_anchor) {
                defaults.push(z);
            }
            continue;
        }

        if let Some(cur) = ranges.last_mut() {
            if line.contains('=') && !line.starts_with('Z') && !line.starts_with('z') {
                parse_kv_pairs(line, kind, &mut cur.thresholds);
            } else if let Some(z) = parse_zone_line(line, kind, power_anchor) {
                cur.zones.push(z);
            }
        }
    }

    // Skip files with no dated ranges (untouched default GC sport templates).
    if ranges.is_empty() {
        return (Vec::new(), Vec::new());
    }

    // Deduplicate identical dates: later block on the same date wins (matching GC).
    let mut by_date: BTreeMap<NaiveDate, ParsedRange> = BTreeMap::new();
    for r in ranges {
        by_date.insert(r.valid_from, r);
    }

    let source = format!("goldencheetah:{source_name}");
    let mut thresholds = Vec::new();
    let mut zone_sets = Vec::new();
    let mut last_emitted: Option<(Vec<ZoneBound>, Vec<String>)> = None;

    for (valid_from, range) in by_date {
        for (tk, val) in range.thresholds {
            thresholds.push(Threshold {
                id: None,
                sport,
                sub_sport: sub_sport.map(str::to_string),
                kind: tk,
                value: val,
                valid_from,
                source: source.clone(),
            });
        }

        let chosen = if !range.zones.is_empty() {
            &range.zones
        } else {
            &defaults
        };
        if chosen.is_empty() {
            continue;
        }
        let bounds: Vec<ZoneBound> = chosen.iter().map(|z| z.bound).collect();
        let names: Vec<String> = chosen.iter().map(|z| z.name.clone()).collect();
        if last_emitted
            .as_ref()
            .is_some_and(|(pb, pn)| *pb == bounds && *pn == names)
        {
            continue;
        }
        last_emitted = Some((bounds.clone(), names.clone()));
        zone_sets.push(ZoneSet {
            id: None,
            sport,
            sub_sport: sub_sport.map(str::to_string),
            kind,
            bounds,
            names,
            valid_from,
            source: source.clone(),
        });
    }

    (thresholds, zone_sets)
}

// ---- seasons.xml ------------------------------------------------------------

const SEASON_COLOURS: &[&str] = &[
    "#4e79a7", "#f28e2b", "#e15759", "#76b7b2", "#59a14f", "#edc948", "#b07aa1", "#ff9da7",
];

pub fn parse_seasons_xml(bytes: &[u8]) -> Result<(Vec<Season>, Vec<Event>)> {
    let mut seasons = Vec::new();
    let mut events = Vec::new();

    #[derive(Default)]
    struct CurSeason {
        name: String,
        kind: i32,
        start: Option<NaiveDate>,
        end: Option<NaiveDate>,
    }
    #[derive(Default)]
    struct CurEvent {
        name: String,
        date: Option<NaiveDate>,
        priority: Option<Priority>,
        notes: String,
    }

    let mut cur_season: Option<CurSeason> = None;
    let mut cur_event: Option<CurEvent> = None;

    walk(bytes, |node| match node {
        Node::Open { path, .. } => match path.last().map(String::as_str) {
            Some("season") => cur_season = Some(CurSeason::default()),
            Some("event") => cur_event = Some(CurEvent::default()),
            _ => {}
        },
        Node::Text { path, text } => {
            if let Some(ev) = cur_event.as_mut() {
                match path.last().map(String::as_str) {
                    Some("name") => ev.name = text.to_string(),
                    Some("date") => ev.date = parse_gc_date(text),
                    Some("priority") => {
                        ev.priority = match text.trim().to_ascii_uppercase().as_str() {
                            "1" | "A" => Some(Priority::A),
                            "2" | "B" => Some(Priority::B),
                            "3" | "C" => Some(Priority::C),
                            _ => None,
                        };
                    }
                    Some("description") => ev.notes = text.to_string(),
                    _ => {}
                }
            } else if let Some(s) = cur_season.as_mut() {
                match path.last().map(String::as_str) {
                    Some("name") => s.name = text.to_string(),
                    Some("type") => s.kind = text.parse().unwrap_or(0),
                    Some("startdate") => s.start = parse_gc_date(text),
                    Some("enddate") => s.end = parse_gc_date(text),
                    _ => {}
                }
            }
        }
        Node::Close { path } => match path.last().map(String::as_str) {
            Some("event") => {
                if let Some(ev) = cur_event.take()
                    && let Some(date) = ev.date
                    && !ev.name.is_empty()
                {
                    events.push(Event {
                        id: None,
                        date,
                        name: ev.name,
                        kind: EventKind::Race,
                        priority: ev.priority,
                        sport: None,
                        activity_id: None,
                        group_id: None,
                        notes: ev.notes,
                    });
                }
            }
            Some("season") => {
                if let Some(s) = cur_season.take()
                    && let (Some(start_date), Some(end_date)) = (s.start, s.end)
                    && !s.name.is_empty()
                    && end_date >= start_date
                    && !s.name.eq_ignore_ascii_case("All Dates")
                {
                    let kind = match s.kind {
                        1 => SeasonKind::Phase,
                        2 => SeasonKind::Block,
                        _ => SeasonKind::Season,
                    };
                    let idx = seasons.len();
                    seasons.push(Season {
                        id: None,
                        name: s.name,
                        kind,
                        start_date,
                        end_date,
                        parent_id: None,
                        colour: SEASON_COLOURS[idx % SEASON_COLOURS.len()].into(),
                        sort_order: idx as i32,
                    });
                }
            }
            _ => {}
        },
    })?;

    Ok((seasons, events))
}

// ---- routes.xml -------------------------------------------------------------

pub fn parse_routes_xml(bytes: &[u8]) -> Result<Vec<GcRoute>> {
    let mut routes = Vec::new();
    let mut cur_name: Option<String> = None;
    let mut cur_id: Option<String> = None;
    let mut cur_points: Vec<(f64, f64)> = Vec::new();
    let mut cur_lat: Option<f64> = None;
    let mut cur_lon: Option<f64> = None;
    let mut in_route = false;

    walk(bytes, |node| match node {
        Node::Open { path, attrs } => match path.last().map(String::as_str) {
            Some("route") => {
                in_route = true;
                cur_name = None;
                cur_id = None;
                cur_points.clear();
            }
            Some("point") if in_route => {
                cur_lat = None;
                cur_lon = None;
                // Also accept attribute style `<point lat="..." lon="..."/>`
                for (k, v) in attrs {
                    if k.eq_ignore_ascii_case("lat") {
                        cur_lat = v.parse().ok();
                    } else if k.eq_ignore_ascii_case("lon") {
                        cur_lon = v.parse().ok();
                    }
                }
            }
            _ => {}
        },
        Node::Text { path, text } if in_route => match path.last().map(String::as_str) {
            Some("name") => cur_name = Some(text.to_string()),
            Some("id") => cur_id = Some(text.to_string()),
            Some("lat") => cur_lat = text.parse().ok(),
            Some("lon") => cur_lon = text.parse().ok(),
            _ => {}
        },
        Node::Close { path } => match path.last().map(String::as_str) {
            Some("point") if in_route => {
                if let (Some(lat), Some(lon)) = (cur_lat.take(), cur_lon.take())
                    && lat.is_finite()
                    && lon.is_finite()
                    && !(lat.abs() < 1e-6 && lon.abs() < 1e-6)
                {
                    cur_points.push((lat, lon));
                }
            }
            Some("route") if in_route => {
                in_route = false;
                if cur_points.len() >= 2 {
                    routes.push(GcRoute {
                        name: cur_name
                            .take()
                            .filter(|n| !n.is_empty())
                            .unwrap_or_else(|| format!("Segment {}", routes.len() + 1)),
                        gc_id: cur_id.take(),
                        points: std::mem::take(&mut cur_points),
                    });
                } else {
                    cur_points.clear();
                }
            }
            _ => {}
        },
        _ => {}
    })?;

    Ok(routes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn parses_preferences_ini() {
        let ini = "[General]\nheight=1.80\nnickname=Athlete\nsex=0\nweight=72.0\n[cp]\nuseforftp=0\nuseforftprun=1\n";
        let p = parse_preferences_ini(ini);
        assert_eq!(p.name.as_deref(), Some("Athlete"));
        assert_eq!(p.sex.as_deref(), Some("male"));
        assert!((p.height_cm.unwrap() - 180.0).abs() < 1e-6);
        assert_eq!(p.default_weight_kg, Some(72.0));
        assert_eq!(p.use_ftp_for_zones.get(""), Some(&false));
        assert_eq!(p.use_ftp_for_zones.get("run"), Some(&true));
    }

    #[test]
    fn parses_body_hrv_and_nutrition_json() {
        let body =
            br#"{"measures":[{"weightkg":70.0,"fatkg":0,"fatpercent":20.0,"when":1481500800}]}"#;
        let rows = parse_measures_json(body, MeasureGroup::Body, "bodymeasures.json").unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].date, d(2016, 12, 12));
        assert_eq!(rows[0].time, None);
        assert!(
            rows.iter()
                .any(|r| r.kind == "weight" && (r.value - 70.0).abs() < 1e-6)
        );
        assert!(
            rows.iter()
                .any(|r| r.kind == "body_fat" && (r.value - 20.0).abs() < 1e-6)
        );

        let hrv = br#"{"measures":[{"rmssd":50.0,"hr":60.0,"when":1667483100}]}"#;
        let rows = parse_measures_json(hrv, MeasureGroup::Hrv, "hrvmeasures.json").unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows[0].time.is_some());
        assert!(
            rows.iter()
                .any(|r| r.kind == "hrv" && (r.value - 50.0).abs() < 1e-6)
        );
        assert!(
            rows.iter()
                .any(|r| r.kind == "resting_hr" && (r.value - 60.0).abs() < 1e-6)
        );
    }

    #[test]
    fn parses_power_hr_and_pace_zones_with_fixed_overrides() {
        let power = "DEFAULTS:\nZ1,Active Recovery,0%\nZ2,Endurance,55%\n\n2018/05/01: CP=345\nAeT=293\nFTP=300\nW'=21000\n2020/09/01: CP=260\n2020/09/01: CP=271\nW'=11720\n";
        let (ts, zs) = parse_zones_file(
            power,
            Some(Sport::Bike),
            None,
            ZoneKind::Power,
            false,
            "power.zones",
        );
        // Duplicate 2020/09/01 deduplicated so CP=271 wins.
        assert!(ts.iter().any(|t| t.valid_from == d(2020, 9, 1)
            && t.kind == ThresholdKind::Cp
            && t.value == 271.0));
        assert!(!ts.iter().any(|t| t.valid_from == d(2020, 9, 1)
            && t.kind == ThresholdKind::Cp
            && t.value == 260.0));
        // Only one zone set emitted since both dates use DEFAULTS.
        assert_eq!(zs.len(), 1);
        assert_eq!(zs[0].valid_from, d(2018, 5, 1));
        assert_eq!(
            zs[0].bounds,
            vec![
                ZoneBound::FLOOR,
                ZoneBound::percent(55.0, ThresholdKind::Cp)
            ]
        );

        let run_hr = "DEFAULTS:\nZ1,Active Recovery,0%,0.9\nZ2,Endurance,68%,1.1\n\n1900/01/01: LT=182, RestHr=55, MaxHr=197, AeT=164\n2023/08/15: LT=180, RestHr=55, MaxHr=198, AeT=155\nZ1,Active Recovery,0,0.9\nZ2,Endurance,122,1.1\n";
        let (ts, zs) = parse_zones_file(
            run_hr,
            Some(Sport::Run),
            None,
            ZoneKind::Hr,
            false,
            "run-hr.zones",
        );
        assert!(
            ts.iter()
                .any(|t| t.kind == ThresholdKind::Lthr && t.value == 182.0)
        );
        assert_eq!(zs.len(), 2);
        assert_eq!(
            zs[0].bounds[1],
            ZoneBound::percent(68.0, ThresholdKind::Lthr)
        );
        assert_eq!(zs[1].valid_from, d(2023, 8, 15));
        assert_eq!(zs[1].bounds[1], ZoneBound::Fixed { value: 122.0 });

        let pace = "DEFAULTS:\nZ1,Active Recovery,0%\nZ2,Endurance,80%\n\n2021/01/01: CV=14.4\nZ1,Active Recovery,0\nZ2,Endurance,10.8\n";
        let (ts, zs) = parse_zones_file(
            pace,
            Some(Sport::Run),
            None,
            ZoneKind::Pace,
            false,
            "run-pace.zones",
        );
        assert!((ts[0].value - 4.0).abs() < 1e-6, "14.4 km/h = 4.0 m/s");
        assert_eq!(zs[0].bounds[1], ZoneBound::Fixed { value: 3.0 });
    }

    #[test]
    fn parses_seasons_and_routes_xml() {
        let seasons_xml = br#"<seasons><season><name>2025</name><type>0</type><startdate>2025-01-01</startdate><enddate>2025-12-31</enddate><event><name>A Race</name><date>2025-06-15</date><priority>1</priority><description>Big day</description></event></season></seasons>"#;
        let (seasons, events) = parse_seasons_xml(seasons_xml).unwrap();
        assert_eq!(seasons.len(), 1);
        assert_eq!(seasons[0].name, "2025");
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].priority, Some(Priority::A));

        let routes_xml = br#"<routes><route><name>Osprey</name><id>{abc}</id><points><point><lat>40.4058</lat><lon>-78.0551</lon></point><point><lat>40.4056</lat><lon>-78.0549</lon></point></points></route></routes>"#;
        let routes = parse_routes_xml(routes_xml).unwrap();
        assert_eq!(routes.len(), 1);
        assert_eq!(routes[0].name, "Osprey");
        assert_eq!(routes[0].points.len(), 2);
    }
}
