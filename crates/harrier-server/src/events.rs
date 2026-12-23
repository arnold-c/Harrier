//! The host's events, sent to every open page's event stream. Finished
//! backups are also logged, so one that ran on its own with nobody
//! watching, or failed, shows in the server's log.

use std::sync::Mutex;
use std::sync::mpsc::{Receiver, Sender, channel};

use harrier_api::Events;
use harrier_service::chart_scripts::ChartScriptChange;
use harrier_service::jobs::JobProgress;
use serde::Serialize;

/// The event names the app's bindings listen for.
pub const JOBS_PROGRESS: &str = "jobs-progress";
pub const CHART_SCRIPT_CHANGED: &str = "chart-script-changed";

/// Sends each event, as one JSON line, to every subscriber still there.
#[derive(Default)]
pub struct Broadcaster {
    subscribers: Mutex<Vec<Sender<String>>>,
}

impl Broadcaster {
    /// A new subscriber's events; it goes once the receiver is dropped.
    pub fn subscribe(&self) -> Receiver<String> {
        let (tx, rx) = channel();
        self.lock().push(tx);
        rx
    }

    fn send(&self, event: &str, payload: impl Serialize) {
        #[derive(Serialize)]
        struct Message<'a, P> {
            event: &'a str,
            payload: P,
        }
        let Ok(line) = serde_json::to_string(&Message { event, payload }) else {
            return;
        };
        self.lock().retain(|tx| tx.send(line.clone()).is_ok());
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Vec<Sender<String>>> {
        self.subscribers.lock().unwrap_or_else(|p| p.into_inner())
    }
}

impl Events for Broadcaster {
    fn job_progress(&self, progress: JobProgress) {
        if let Some(line) = backup_log_line(&progress) {
            eprintln!("harrier-server: {line}");
        }
        self.send(JOBS_PROGRESS, progress);
    }

    fn chart_script_changed(&self, change: ChartScriptChange) {
        self.send(CHART_SCRIPT_CHANGED, change);
    }
}

/// What the log says of a finished backup; `None` for other progress.
fn backup_log_line(p: &JobProgress) -> Option<String> {
    if !p.finished || p.label != "Backup" {
        return None;
    }
    Some(match (&p.error, &p.detail) {
        (Some(e), _) => format!("backup failed: {e}"),
        (None, Some(detail)) => format!("backed up to {detail}"),
        (None, None) => "backed up".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finished_backups_are_logged() {
        let mut p = JobProgress {
            job_id: 1,
            label: "Backup".into(),
            done: 0,
            total: 0,
            finished: true,
            error: Some("/x is not in a folder this server allows: /a".into()),
            reports: vec![],
            detail: None,
        };
        assert_eq!(
            backup_log_line(&p).unwrap(),
            "backup failed: /x is not in a folder this server allows: /a"
        );
        p.error = None;
        p.detail = Some("/a/harrier-backup-1".into());
        assert_eq!(
            backup_log_line(&p).unwrap(),
            "backed up to /a/harrier-backup-1"
        );
        p.finished = false;
        assert_eq!(backup_log_line(&p), None);
        p.label = "Import".into();
        p.finished = true;
        assert_eq!(backup_log_line(&p), None);
    }

    #[test]
    fn every_subscriber_gets_each_event_until_it_goes() {
        let b = Broadcaster::default();
        let first = b.subscribe();
        let second = b.subscribe();
        b.chart_script_changed(ChartScriptChange {
            path: "pace.js".into(),
            name: Some("pace".into()),
            source: None,
        });
        let line = first.recv().unwrap();
        assert_eq!(line, second.recv().unwrap());
        let v: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(v["event"], "chart-script-changed");
        assert_eq!(v["payload"]["path"], "pace.js");

        drop(second);
        b.chart_script_changed(ChartScriptChange {
            path: "x.js".into(),
            name: None,
            source: None,
        });
        assert!(first.recv().is_ok());
        assert_eq!(b.lock().len(), 1, "the dropped subscriber is gone");
    }
}
