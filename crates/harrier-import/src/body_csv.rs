//! Body-metric CSV import: preview a file, map its columns to a date, an
//! optional time and metric kinds with units, then read the rows.

use chrono::{NaiveDate, NaiveDateTime, NaiveTime};
use harrier_core::BodyMetric;
use harrier_core::units::KG_PER_LB;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{ImportError, Result};

/// Rows shown in a preview.
pub const PREVIEW_ROWS: usize = 20;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct CsvPreview {
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// A starting mapping guessed from the headers.
    pub guess: BodyCsvMapping,
    /// Identifies the header layout, so a saved mapping can be reused.
    pub signature: String,
}

/// One column holding a metric.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct MetricColumn {
    pub column: u32,
    /// "weight", "body_fat", ... or a user-defined kind.
    pub kind: String,
    /// Unit of the values in the file: "kg", "lb", "%", "bpm", "ms", "h" or
    /// a user-defined unit.
    pub unit: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct BodyCsvMapping {
    /// Column with the date (or a combined date and time).
    pub date_column: u32,
    pub time_column: Option<u32>,
    /// chrono format of the date column; detected when unset.
    pub date_format: Option<String>,
    pub metrics: Vec<MetricColumn>,
}

/// A row that could not be read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct RowError {
    pub row: u32,
    pub message: String,
}

fn records(bytes: &[u8]) -> Result<(Vec<String>, Vec<Vec<String>>)> {
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim_start_matches('\u{feff}');
    let delimiter = [b',', b';', b'\t']
        .into_iter()
        .max_by_key(|d| {
            text.lines()
                .next()
                .unwrap_or_default()
                .bytes()
                .filter(|b| b == d)
                .count()
        })
        .unwrap_or(b',');
    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .flexible(true)
        .trim(csv::Trim::All)
        .from_reader(text.as_bytes());
    let headers = reader
        .headers()
        .map_err(|e| ImportError::Csv(e.to_string()))?
        .iter()
        .map(str::to_string)
        .collect();
    let rows = reader
        .records()
        .map(|r| {
            r.map(|r| r.iter().map(str::to_string).collect())
                .map_err(|e| ImportError::Csv(e.to_string()))
        })
        .collect::<Result<_>>()?;
    Ok((headers, rows))
}

/// Header signature: the lower-cased header names joined.
pub fn signature(headers: &[String]) -> String {
    headers
        .iter()
        .map(|h| h.trim().to_lowercase())
        .collect::<Vec<_>>()
        .join("|")
}

pub fn preview(bytes: &[u8]) -> Result<CsvPreview> {
    let (headers, rows) = records(bytes)?;
    let guess = guess_mapping(&headers);
    Ok(CsvPreview {
        signature: signature(&headers),
        headers,
        rows: rows.into_iter().take(PREVIEW_ROWS).collect(),
        guess,
    })
}

fn guess_mapping(headers: &[String]) -> BodyCsvMapping {
    let lower: Vec<String> = headers.iter().map(|h| h.to_lowercase()).collect();
    let find = |words: &[&str]| {
        lower
            .iter()
            .position(|h| words.iter().any(|w| h.contains(w)))
            .map(|i| i as u32)
    };
    let date_column = find(&["date", "day", "time"]).unwrap_or(0);
    let time_column = find(&["time"]).filter(|t| *t != date_column);
    let mut metrics = Vec::new();
    for (i, h) in lower.iter().enumerate() {
        let i = i as u32;
        if i == date_column || Some(i) == time_column {
            continue;
        }
        let unit_lb = h.contains("lb") || h.contains("pound");
        let kind_unit = if h.contains("fat") {
            Some(("body_fat", "%"))
        } else if h.contains("weight")
            || h.contains("mass") && !h.contains("muscle") && !h.contains("bone")
        {
            Some(("weight", if unit_lb { "lb" } else { "kg" }))
        } else if h.contains("resting") || h.contains("rhr") {
            Some(("resting_hr", "bpm"))
        } else if h.contains("hrv") {
            Some(("hrv", "ms"))
        } else if h.contains("sleep") {
            Some(("sleep_h", "h"))
        } else {
            None
        };
        if let Some((kind, unit)) = kind_unit {
            metrics.push(MetricColumn {
                column: i,
                kind: kind.into(),
                unit: unit.into(),
            });
        }
    }
    BodyCsvMapping {
        date_column,
        time_column,
        date_format: None,
        metrics,
    }
}

const DATE_FORMATS: &[&str] = &[
    "%Y-%m-%d",
    "%Y/%m/%d",
    "%d/%m/%Y",
    "%m/%d/%Y",
    "%d.%m.%Y",
    "%d-%m-%Y",
    "%b %d, %Y",
    "%d %b %Y",
];
const DATETIME_FORMATS: &[&str] = &[
    "%Y-%m-%d %H:%M:%S",
    "%Y-%m-%d %H:%M",
    "%Y-%m-%dT%H:%M:%S",
    "%Y-%m-%dT%H:%M:%S%.f",
];

/// Picks the date format that reads every sample, preferring ISO, then
/// day-first, then month-first.
fn detect_date_format(samples: &[&str]) -> Option<String> {
    DATE_FORMATS
        .iter()
        .find(|f| samples.iter().all(|s| date_part(s, f).is_some()))
        .map(|f| f.to_string())
}

/// Reads a date, ignoring a trailing time if the format has none.
fn date_part(s: &str, format: &str) -> Option<NaiveDate> {
    let s = s.trim();
    NaiveDate::parse_from_str(s, format).ok().or_else(|| {
        s.split([' ', 'T'])
            .next()
            .and_then(|d| NaiveDate::parse_from_str(d, format).ok())
    })
}

fn datetime(s: &str) -> Option<NaiveDateTime> {
    let s = s.trim();
    chrono::DateTime::parse_from_rfc3339(s)
        .map(|t| t.naive_local())
        .ok()
        .or_else(|| {
            DATETIME_FORMATS
                .iter()
                .find_map(|f| NaiveDateTime::parse_from_str(s, f).ok())
        })
}

fn time(s: &str) -> Option<NaiveTime> {
    ["%H:%M:%S", "%H:%M", "%I:%M %p", "%I:%M:%S %p"]
        .iter()
        .find_map(|f| NaiveTime::parse_from_str(s.trim(), f).ok())
}

/// Converts a value in `unit` to the kind's canonical unit.
fn canonical(value: f64, unit: &str) -> (f64, String) {
    match unit.to_lowercase().as_str() {
        "lb" | "lbs" => (value * KG_PER_LB, "kg".into()),
        "min" if value > 0.0 => (value / 60.0, "h".into()),
        other => (value, other.to_string()),
    }
}

fn cell(row: &[String], c: u32) -> &str {
    row.get(c as usize).map(String::as_str).unwrap_or_default()
}

/// Reads every row with `mapping`. Blank cells are skipped; unreadable rows
/// are reported, not fatal.
pub fn read(
    bytes: &[u8],
    mapping: &BodyCsvMapping,
    source: &str,
) -> Result<(Vec<BodyMetric>, Vec<RowError>)> {
    let (_, rows) = records(bytes)?;
    let samples: Vec<&str> = rows
        .iter()
        .map(|r| cell(r, mapping.date_column))
        .filter(|s| !s.is_empty())
        .take(200)
        .collect();
    let format = mapping
        .date_format
        .clone()
        .or_else(|| detect_date_format(&samples));

    let mut out = Vec::new();
    let mut errors = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        let row_no = i as u32 + 2;
        let raw_date = cell(row, mapping.date_column);
        if raw_date.is_empty() {
            continue;
        }
        let stamp = datetime(raw_date);
        let date = stamp
            .map(|t| t.date())
            .or_else(|| format.as_deref().and_then(|f| date_part(raw_date, f)));
        let Some(date) = date else {
            errors.push(RowError {
                row: row_no,
                message: format!("unreadable date {raw_date:?}"),
            });
            continue;
        };
        let at = mapping
            .time_column
            .and_then(|c| time(cell(row, c)))
            .or(stamp.map(|t| t.time()));
        for m in &mapping.metrics {
            let raw = cell(row, m.column).replace(',', ".");
            if raw.is_empty() {
                continue;
            }
            // Allow a unit suffix such as "80.2 kg" or "18%".
            let text = raw.trim_end_matches(|c: char| c.is_alphabetic() || c == '%' || c == ' ');
            match text.parse::<f64>() {
                Ok(v) if v.is_finite() => {
                    let (value, unit) = canonical(v, &m.unit);
                    out.push(BodyMetric {
                        id: None,
                        date,
                        time: at,
                        kind: m.kind.clone(),
                        value,
                        unit,
                        source: source.into(),
                    });
                }
                _ => errors.push(RowError {
                    row: row_no,
                    message: format!("unreadable {} value {text:?}", m.kind),
                }),
            }
        }
    }
    Ok((out, errors))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previews_and_guesses() {
        let csv = "Date,Time,Weight (lb),Body Fat %\n2025-01-02,07:10,176.4,18.5\n";
        let p = preview(csv.as_bytes()).unwrap();
        assert_eq!(p.headers.len(), 4);
        assert_eq!(p.rows.len(), 1);
        assert_eq!(p.guess.date_column, 0);
        assert_eq!(p.guess.time_column, Some(1));
        assert_eq!(
            p.guess.metrics[0],
            MetricColumn {
                column: 2,
                kind: "weight".into(),
                unit: "lb".into()
            }
        );
        assert_eq!(p.guess.metrics[1].kind, "body_fat");
    }

    #[test]
    fn reads_lb_with_times_and_blank_cells() {
        let csv = "Date,Time,Weight (lb),Body Fat %\n2025-01-02,07:10,176.4,18.5\n2025-01-03,,,18.4\n2025-01-04,07:00,abc,\n";
        let mapping = preview(csv.as_bytes()).unwrap().guess;
        let (rows, errors) = read(csv.as_bytes(), &mapping, "scale.csv").unwrap();
        assert_eq!(rows.len(), 3);
        assert!((rows[0].value - 80.0128).abs() < 0.001);
        assert_eq!(rows[0].unit, "kg");
        assert_eq!(rows[0].time, NaiveTime::from_hms_opt(7, 10, 0));
        assert_eq!(rows[2].kind, "body_fat");
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].row, 4);
    }

    #[test]
    fn detects_day_first_dates_and_semicolons() {
        let csv = "Datum;Gewicht kg\n25.01.2025;80,5\n26.01.2025;80,1\n";
        let mapping = BodyCsvMapping {
            date_column: 0,
            time_column: None,
            date_format: None,
            metrics: vec![MetricColumn {
                column: 1,
                kind: "weight".into(),
                unit: "kg".into(),
            }],
        };
        let (rows, errors) = read(csv.as_bytes(), &mapping, "s").unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(rows[0].date, NaiveDate::from_ymd_opt(2025, 1, 25).unwrap());
        assert_eq!(rows[0].value, 80.5);
        assert_eq!(
            detect_date_format(&["01/13/2025"]).as_deref(),
            Some("%m/%d/%Y")
        );
        assert_eq!(
            detect_date_format(&["13/01/2025"]).as_deref(),
            Some("%d/%m/%Y")
        );
    }

    #[test]
    fn reads_combined_timestamps() {
        let csv = "timestamp,weight\n2025-02-01 06:30:00,70.2\n";
        let mapping = preview(csv.as_bytes()).unwrap().guess;
        let (rows, _) = read(csv.as_bytes(), &mapping, "s").unwrap();
        assert_eq!(rows[0].date, NaiveDate::from_ymd_opt(2025, 2, 1).unwrap());
        assert_eq!(rows[0].time, NaiveTime::from_hms_opt(6, 30, 0));
    }
}
