//! Tapers before events: how much of their work the planned workouts in
//! the days before an event keep, by the event's priority. An A race gets
//! a week's taper, a B race a mini-taper of three days, a C race an easier
//! day before. Plans built to an event carry their own taper phase; this
//! is for events met along the way.

use harrier_core::calendar::Priority;

/// The share of its work a planned workout `days_before` an event keeps.
/// 1 outside the taper and on the event day itself.
pub fn taper_factor(priority: Priority, days_before: i64) -> f64 {
    match (priority, days_before) {
        (_, d) if d <= 0 => 1.0,
        (Priority::A, 1) => 0.5,
        (Priority::A, 2..=4) => 0.6,
        (Priority::A, 5..=7) => 0.75,
        (Priority::B, 1) => 0.5,
        (Priority::B, 2..=3) => 0.7,
        (Priority::C, 1) => 0.7,
        _ => 1.0,
    }
}

/// Days before an event of `priority` its taper reaches.
pub fn taper_days(priority: Priority) -> i64 {
    (1..=14)
        .rev()
        .find(|d| taper_factor(priority, *d) < 1.0)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tapers_deepen_towards_the_event() {
        assert_eq!(taper_days(Priority::A), 7);
        assert_eq!(taper_days(Priority::B), 3);
        assert_eq!(taper_days(Priority::C), 1);
        assert_eq!(taper_factor(Priority::A, 0), 1.0);
        assert!(taper_factor(Priority::A, 1) < taper_factor(Priority::A, 6));
        assert_eq!(taper_factor(Priority::B, 5), 1.0);
    }
}
