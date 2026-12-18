//! Lifting programmes as gym apps take them: weeks of sessions, each a
//! list of lifts with their sets. Strength workouts are read into this
//! shape to export them to openGym and Liftosaur.

/// Weeks of lifting sessions, from the first.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Programme {
    pub name: String,
    pub weeks: Vec<ProgrammeWeek>,
}

/// One week's sessions, by day.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ProgrammeWeek {
    /// A recovery week: less volume, no progression.
    pub deload: bool,
    pub sessions: Vec<Session>,
}

/// One session on one day.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Session {
    /// Days after Monday, 0 to 6.
    pub weekday: u8,
    pub name: String,
    pub note: String,
    pub lifts: Vec<Lift>,
}

/// An exercise and its sets.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Lift {
    pub name: String,
    pub sets: Vec<LiftSet>,
    pub warmups: Vec<LiftSet>,
    /// Rest after each set, s.
    pub rest_s: Option<u32>,
    /// The superset or circuit it belongs to: lifts that share it are done
    /// in turn.
    pub superset: Option<String>,
    pub note: String,
}

/// One set's prescription.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LiftSet {
    pub amount: Amount,
    pub weight_kg: Option<f64>,
    /// Effort, 1 to 10; reps in reserve are 10 − RPE.
    pub rpe: Option<f64>,
}

/// How much a set is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Amount {
    Reps(u32),
    Seconds(u32),
    Metres(f64),
    /// As many reps as possible.
    Max,
}

impl LiftSet {
    pub fn reps(reps: u32) -> Self {
        Self {
            amount: Amount::Reps(reps),
            weight_kg: None,
            rpe: None,
        }
    }

    /// Reps in reserve the set's RPE leaves.
    pub fn rir(&self) -> Option<f64> {
        self.rpe.map(|r| (10.0 - r).max(0.0))
    }

    /// Done to failure: no reps in reserve, or as many as possible.
    pub fn to_failure(&self) -> bool {
        self.amount == Amount::Max || self.rpe.is_some_and(|r| r >= 10.0)
    }
}

impl Session {
    /// The session's place in its week: its weekday, and how many sessions
    /// come before it that day.
    pub fn slot(week: &ProgrammeWeek, index: usize) -> (u8, usize) {
        let day = week.sessions[index].weekday;
        let before = week.sessions[..index]
            .iter()
            .filter(|s| s.weekday == day)
            .count();
        (day, before)
    }
}

/// Weekday names from Monday.
pub const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rir_and_failure() {
        let mut s = LiftSet::reps(5);
        assert_eq!(s.rir(), None);
        assert!(!s.to_failure());
        s.rpe = Some(8.0);
        assert_eq!(s.rir(), Some(2.0));
        s.rpe = Some(10.0);
        assert!(s.to_failure());
        s.amount = Amount::Max;
        s.rpe = None;
        assert!(s.to_failure());
    }

    #[test]
    fn slots_count_sessions_on_the_same_day() {
        let session = |weekday| Session {
            weekday,
            ..Session::default()
        };
        let week = ProgrammeWeek {
            deload: false,
            sessions: vec![session(0), session(2), session(2)],
        };
        assert_eq!(Session::slot(&week, 0), (0, 0));
        assert_eq!(Session::slot(&week, 1), (2, 0));
        assert_eq!(Session::slot(&week, 2), (2, 1));
    }
}
