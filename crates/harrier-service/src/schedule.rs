//! Running something every so often while Harrier is open, such as
//! syncing an account, or at the times a cron schedule gives, such as
//! backing up.

use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;

use chrono::Local;

use crate::cron::CronSchedule;

/// How long a cron timer sleeps before looking at the clock again, so a
/// computer that slept or a changed clock delays a run by at most this.
const CLOCK_CHECK: Duration = Duration::from_secs(30);

/// Calls a function every `interval` on a thread of its own, until
/// dropped. The first call comes one interval after starting.
pub struct Every {
    stop: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Every {
    pub fn start(interval: Duration, mut tick: impl FnMut() + Send + 'static) -> Self {
        let (stop, stopped) = channel::<()>();
        let thread = std::thread::Builder::new()
            .name("harrier-every".into())
            .spawn(move || {
                while let Err(RecvTimeoutError::Timeout) = stopped.recv_timeout(interval) {
                    tick();
                }
            })
            .expect("spawn timer");
        Self {
            stop: Some(stop),
            thread: Some(thread),
        }
    }
}

impl Drop for Every {
    /// Stops the calls, waiting for one under way to finish.
    fn drop(&mut self) {
        self.stop.take();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Calls a function at each time `schedule` gives, on a thread of its
/// own, until dropped. A run missed while the computer slept comes once
/// it wakes.
pub struct Cron {
    _every: Every,
}

impl Cron {
    pub fn start(schedule: CronSchedule, tick: impl Fn() + Send + 'static) -> Self {
        let mut next = schedule.next_after(Local::now());
        let every = Every::start(CLOCK_CHECK, move || {
            let now = Local::now();
            if next.is_some_and(|at| at <= now) {
                tick();
                next = schedule.next_after(now);
            }
        });
        Self { _every: every }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn calls_until_dropped() {
        let n = Arc::new(AtomicUsize::new(0));
        let count = n.clone();
        let every = Every::start(Duration::from_millis(10), move || {
            count.fetch_add(1, Ordering::SeqCst);
        });
        std::thread::sleep(Duration::from_millis(100));
        drop(every);
        let after = n.load(Ordering::SeqCst);
        assert!(after >= 2, "{after}");
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(n.load(Ordering::SeqCst), after, "no calls once dropped");
    }

    #[test]
    fn dropping_does_not_wait_for_the_next_tick() {
        let every = Every::start(Duration::from_secs(3600), || {});
        let t = std::time::Instant::now();
        drop(every);
        assert!(t.elapsed() < Duration::from_secs(1));
    }
}
