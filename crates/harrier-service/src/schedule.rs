//! Running something every so often while Harrier is open, such as
//! syncing an account.

use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;

/// Calls a function every `interval` on a thread of its own, until
/// dropped. The first call comes one interval after starting.
pub struct Every {
    stop: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Every {
    pub fn start(interval: Duration, tick: impl Fn() + Send + 'static) -> Self {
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
