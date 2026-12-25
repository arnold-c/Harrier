//! The plan as an iCalendar feed: planned workouts and events, written to a
//! file whenever the plan changes (for a synced folder a calendar app
//! subscribes to) and optionally served on a local port for subscriptions
//! by URL.

use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use chrono::{DateTime, Duration, Local, NaiveDate, Utc};
use harrier_core::Sport;
use harrier_core::calendar::Event;
use harrier_workout::{PlannedStatus, print_steps};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::planned::PlannedView;
use crate::{Library, Result, ServiceError};

const SETTING: &str = "calendar_feed";
/// The feed's name in the file and URL.
pub const FEED_FILE: &str = "harrier-plan.ics";

/// Calendar feed options, kept as the `calendar_feed` setting.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct CalendarFeed {
    /// Write the feed file whenever the plan changes.
    pub enabled: bool,
    /// Where to write it; the library folder when unset.
    #[serde(default)]
    pub path: Option<String>,
    /// Also serve it at `http://localhost:<port>/harrier-plan.ics`.
    #[serde(default)]
    pub serve: bool,
    #[serde(default = "default_port")]
    pub port: u16,
    /// Serve to other devices on the network, not just this computer.
    #[serde(default)]
    pub lan: bool,
    #[serde(default = "default_back")]
    pub days_back: u32,
    #[serde(default = "default_ahead")]
    pub days_ahead: u32,
}

fn default_port() -> u16 {
    8787
}

fn default_back() -> u32 {
    14
}

fn default_ahead() -> u32 {
    365
}

impl Default for CalendarFeed {
    fn default() -> Self {
        Self {
            enabled: false,
            path: None,
            serve: false,
            port: default_port(),
            lan: false,
            days_back: default_back(),
            days_ahead: default_ahead(),
        }
    }
}

/// The feed options with where the feed can be found.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct CalendarFeedStatus {
    pub feed: CalendarFeed,
    /// The feed file.
    pub path: String,
    /// The URL to subscribe to while it is served.
    pub url: Option<String>,
    /// Why it could not be served, if it could not.
    pub error: Option<String>,
}

/// Escapes text for an iCalendar value.
fn escape(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace(';', "\\;")
        .replace(',', "\\,")
        .replace("\r\n", "\\n")
        .replace('\n', "\\n")
}

/// Folds a content line at 75 octets, on character boundaries.
fn fold(line: &str, out: &mut String) {
    let mut start = 0;
    let mut first = true;
    while start < line.len() {
        let limit = if first { 75 } else { 74 };
        let mut end = (start + limit).min(line.len());
        while !line.is_char_boundary(end) {
            end -= 1;
        }
        if !first {
            out.push(' ');
        }
        out.push_str(&line[start..end]);
        out.push_str("\r\n");
        start = end;
        first = false;
    }
}

fn sport_word(s: Sport) -> &'static str {
    match s {
        Sport::Bike => "Ride",
        Sport::Run => "Run",
        Sport::Swim => "Swim",
        Sport::Walk => "Walk",
        Sport::Hike => "Hike",
        Sport::Row => "Row",
        Sport::Ski => "Ski",
        Sport::Strength => "Strength",
        Sport::Other => "Workout",
    }
}

fn hms(seconds: f64) -> String {
    let s = seconds.round() as i64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn day(d: NaiveDate) -> String {
    d.format("%Y%m%d").to_string()
}

/// The feed for planned workouts and events, stamped `now`.
pub fn ics_text(planned: &[PlannedView], events: &[Event], now: DateTime<Utc>) -> String {
    let stamp = now.format("%Y%m%dT%H%M%SZ").to_string();
    let mut lines: Vec<String> = vec![
        "BEGIN:VCALENDAR".into(),
        "VERSION:2.0".into(),
        "PRODID:-//Harrier//Training plan//EN".into(),
        "CALSCALE:GREGORIAN".into(),
        "METHOD:PUBLISH".into(),
        "X-WR-CALNAME:Harrier training".into(),
        "REFRESH-INTERVAL;VALUE=DURATION:PT1H".into(),
        "X-PUBLISHED-TTL:PT1H".into(),
    ];
    for v in planned {
        let w = &v.workout;
        let e = &v.estimate;
        let load = if w.sport == Sport::Strength {
            e.session_rpe_load
        } else {
            e.tss
        };
        let done = v.planned.activity_id.is_some();
        let mut summary = format!("{}: {} ({}", sport_word(w.sport), w.name, hms(e.duration_s));
        if load > 0.0 {
            summary.push_str(&format!(", {load:.0} load"));
        }
        summary.push(')');
        if done {
            summary = format!("✓ {summary}");
        }
        let mut description = String::new();
        if !v.planned.notes.is_empty() {
            description.push_str(&v.planned.notes);
            description.push_str("\n\n");
        }
        if !w.description.is_empty() {
            description.push_str(&w.description);
            description.push_str("\n\n");
        }
        description.push_str(&print_steps(&w.items, w.sport));
        lines.push("BEGIN:VEVENT".into());
        lines.push(format!(
            "UID:planned-{}@harrier",
            v.planned.id.unwrap_or_default()
        ));
        lines.push(format!("DTSTAMP:{stamp}"));
        match v.planned.time {
            Some(t) => {
                let start = v.planned.date.and_time(t);
                let end = start + Duration::seconds(e.duration_s.round().max(60.0) as i64);
                lines.push(format!("DTSTART:{}", start.format("%Y%m%dT%H%M%S")));
                lines.push(format!("DTEND:{}", end.format("%Y%m%dT%H%M%S")));
            }
            None => {
                lines.push(format!("DTSTART;VALUE=DATE:{}", day(v.planned.date)));
                lines.push(format!(
                    "DTEND;VALUE=DATE:{}",
                    day(v.planned.date + Duration::days(1))
                ));
            }
        }
        lines.push(format!("SUMMARY:{}", escape(&summary)));
        lines.push(format!("DESCRIPTION:{}", escape(&description)));
        lines.push("CATEGORIES:Training".into());
        lines.push(format!(
            "STATUS:{}",
            if v.planned.status == PlannedStatus::Skipped {
                "CANCELLED"
            } else {
                "CONFIRMED"
            }
        ));
        lines.push("TRANSP:TRANSPARENT".into());
        lines.push("END:VEVENT".into());
    }
    for ev in events {
        let priority = ev.priority.map(|p| format!("{p} ")).unwrap_or_default();
        lines.push("BEGIN:VEVENT".into());
        lines.push(format!("UID:event-{}@harrier", ev.id.unwrap_or_default()));
        lines.push(format!("DTSTAMP:{stamp}"));
        lines.push(format!("DTSTART;VALUE=DATE:{}", day(ev.date)));
        lines.push(format!(
            "DTEND;VALUE=DATE:{}",
            day(ev.date + Duration::days(1))
        ));
        lines.push(format!(
            "SUMMARY:{}",
            escape(&format!("{priority}{}: {}", ev.kind, ev.name))
        ));
        if !ev.notes.is_empty() {
            lines.push(format!("DESCRIPTION:{}", escape(&ev.notes)));
        }
        lines.push("CATEGORIES:Event".into());
        lines.push("END:VEVENT".into());
    }
    lines.push("END:VCALENDAR".into());
    let mut out = String::new();
    for l in lines {
        fold(&l, &mut out);
    }
    out
}

impl Library {
    pub fn calendar_feed(&self) -> Result<CalendarFeed> {
        Ok(self
            .athlete_setting(SETTING)?
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default())
    }

    /// Saves the feed options and, when enabled, writes the feed now.
    pub fn set_calendar_feed(&self, f: &CalendarFeed) -> Result<CalendarFeed> {
        let value = serde_json::to_value(f)
            .map_err(|e| ServiceError::Invalid(format!("calendar feed: {e}")))?;
        self.set_athlete_setting(SETTING, &value)?;
        if f.enabled {
            self.write_calendar_feed(f)?;
        }
        Ok(f.clone())
    }

    /// Where the feed file goes: the library folder by default, under a
    /// name of the athlete's own for any but the first.
    pub fn calendar_feed_path(&self, f: &CalendarFeed) -> PathBuf {
        match f.path.as_deref().filter(|p| !p.trim().is_empty()) {
            Some(p) => PathBuf::from(p),
            None => match self.athlete() {
                harrier_store::DEFAULT_ATHLETE => self.root().join(FEED_FILE),
                athlete => self.root().join(format!("harrier-plan-{athlete}.ics")),
            },
        }
    }

    /// The feed's text for the window the options give.
    pub fn calendar_feed_text(&self, f: &CalendarFeed) -> Result<String> {
        let today = Local::now().date_naive();
        let from = today - Duration::days(f.days_back as i64);
        let to = today + Duration::days(f.days_ahead as i64);
        Ok(ics_text(
            &self.planned(from, to)?,
            &self.events(Some(from), Some(to))?,
            Utc::now(),
        ))
    }

    fn write_calendar_feed(&self, f: &CalendarFeed) -> Result<()> {
        let path = self.calendar_feed_path(f);
        let text = self.calendar_feed_text(f)?;
        // Write beside it then rename, so a syncing reader never sees half.
        let tmp = path.with_extension("ics.tmp");
        std::fs::write(&tmp, text).map_err(|e| ServiceError::Io(tmp.display().to_string(), e))?;
        std::fs::rename(&tmp, &path).map_err(|e| ServiceError::Io(path.display().to_string(), e))
    }

    /// Rewrites the feed file if it is on. A failure leaves the plan
    /// change in place; the feed catches up on the next change.
    pub(crate) fn plan_changed(&self) {
        if let Ok(f) = self.calendar_feed() {
            if f.enabled {
                let _ = self.write_calendar_feed(&f);
            }
        }
    }
}

/// Serves the feed until dropped.
pub struct FeedServer {
    stop: Arc<AtomicBool>,
    port: u16,
}

impl FeedServer {
    /// Serves `lib`'s feed on `port`, to this computer or with `lan` the
    /// network. Any GET is answered with the feed.
    pub fn start(lib: Arc<Library>, port: u16, lan: bool) -> Result<Self> {
        let ip = if lan {
            Ipv4Addr::UNSPECIFIED
        } else {
            Ipv4Addr::LOCALHOST
        };
        let listener = TcpListener::bind((ip, port))
            .map_err(|e| ServiceError::Io(format!("port {port}"), e))?;
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(port);
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        std::thread::Builder::new()
            .name("harrier-feed".into())
            .spawn(move || {
                for stream in listener.incoming() {
                    if flag.load(Ordering::SeqCst) {
                        break;
                    }
                    if let Ok(s) = stream {
                        let _ = answer(&lib, s);
                    }
                }
            })
            .map_err(|e| ServiceError::Io("feed server".into(), e))?;
        Ok(Self { stop, port })
    }

    pub fn port(&self) -> u16 {
        self.port
    }
}

impl Drop for FeedServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Wake the accept loop so it sees the flag.
        let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port));
    }
}

fn answer(lib: &Library, mut stream: TcpStream) -> std::io::Result<()> {
    stream.set_read_timeout(Some(std::time::Duration::from_secs(5)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request = String::new();
    reader.read_line(&mut request)?;
    // Read the headers to their end.
    let mut line = String::new();
    while reader.read_line(&mut line)? > 2 {
        line.clear();
    }
    let ok = request.starts_with("GET ") || request.starts_with("HEAD ");
    let body = if ok {
        lib.calendar_feed()
            .and_then(|f| lib.calendar_feed_text(&f))
            .ok()
    } else {
        None
    };
    match body {
        Some(b) => {
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/calendar; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-cache\r\nConnection: close\r\n\r\n",
                b.len()
            );
            stream.write_all(head.as_bytes())?;
            if request.starts_with("GET ") {
                stream.write_all(b.as_bytes())?;
            }
        }
        None => stream.write_all(
            b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        )?,
    }
    stream.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn folds_long_lines_and_escapes_text() {
        let mut out = String::new();
        fold(&"x".repeat(160), &mut out);
        let lines: Vec<&str> = out.split("\r\n").filter(|l| !l.is_empty()).collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].len(), 75);
        assert!(lines[1].starts_with(' ') && lines[1].len() == 75);
        assert_eq!(escape("a, b; c\\d\ne"), "a\\, b\\; c\\\\d\\ne");
    }

    #[test]
    fn the_feed_holds_planned_workouts_and_events_and_is_served() {
        let dir = tempfile::tempdir().unwrap();
        let lib = Arc::new(Library::open(dir.path()).unwrap());
        let d = Local::now().date_naive() + Duration::days(2);
        let p = lib
            .place_workout(
                d,
                chrono::NaiveTime::from_hms_opt(6, 30, 0),
                "builtin:run-easy-45",
            )
            .unwrap();
        lib.upsert_event(&Event {
            id: None,
            date: d + Duration::days(7),
            name: "Parkrun".into(),
            kind: harrier_core::calendar::EventKind::Race,
            priority: Some(harrier_core::calendar::Priority::C),
            sport: Some(Sport::Run),
            activity_id: None,
            group_id: None,
            notes: String::new(),
        })
        .unwrap();

        let feed = CalendarFeed {
            enabled: true,
            port: 0,
            serve: true,
            ..Default::default()
        };
        lib.set_calendar_feed(&feed).unwrap();
        let text = std::fs::read_to_string(lib.calendar_feed_path(&feed)).unwrap();
        assert!(text.starts_with("BEGIN:VCALENDAR\r\n"));
        assert!(text.contains(&format!("UID:planned-{}@harrier", p.planned.id.unwrap())));
        assert!(text.contains(&format!("DTSTART:{}T063000", day(d))));
        assert!(text.contains("SUMMARY:Run: Easy run 45 min (45:00"));
        assert!(text.contains("SUMMARY:C race: Parkrun"));

        // A plan change rewrites the file.
        lib.place_workout(d + Duration::days(1), None, "builtin:bike-recovery")
            .unwrap();
        let text = std::fs::read_to_string(lib.calendar_feed_path(&feed)).unwrap();
        assert!(text.contains("Recovery spin"));

        let server = FeedServer::start(lib.clone(), 0, false).unwrap();
        let mut s = TcpStream::connect((Ipv4Addr::LOCALHOST, server.port())).unwrap();
        s.write_all(b"GET /harrier-plan.ics HTTP/1.1\r\nHost: localhost\r\n\r\n")
            .unwrap();
        let mut reply = String::new();
        s.read_to_string(&mut reply).unwrap();
        assert!(reply.starts_with("HTTP/1.1 200 OK"));
        assert!(reply.contains("text/calendar"));
        assert!(reply.contains("Recovery spin"));
        drop(server);
    }
}
