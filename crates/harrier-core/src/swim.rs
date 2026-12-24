//! Pool swims, length by length: what the watch recorded, and what the
//! swim reads at each moment from it. Readers build a pool swim's speed,
//! distance and stroke rate from its lengths, and editing the lengths
//! (splitting one where a turn was missed, merging two where a turn was
//! counted that was not) builds them again the same way.

use serde::{Deserialize, Serialize};
use specta::Type;

/// One length of a pool swim, in seconds after the activity start.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct SwimLength {
    pub start_s: f64,
    pub duration_s: f64,
    /// Swum, rather than a rest at the wall (an idle length).
    pub active: bool,
    /// The stroke the watch saw (freestyle, backstroke, ...); none at rest.
    pub stroke: Option<String>,
    /// Strokes over the length, when the watch counted them.
    pub strokes: Option<f64>,
    /// Strokes a minute, when the watch counted them.
    pub stroke_rate: Option<f64>,
    /// The watch's average speed over it, m/s: the distance of a length
    /// when the pool's length is unknown.
    pub speed: Option<f64>,
}

impl SwimLength {
    pub fn end_s(&self) -> f64 {
        self.start_s + self.duration_s
    }
}

/// A pool swim's lengths, in order, and the pool's length.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct PoolSwim {
    /// Metres; none when the file does not say.
    pub pool_m: Option<f64>,
    pub lengths: Vec<SwimLength>,
}

/// What a pool swim reads at a moment within a length.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PoolReading {
    pub speed: f64,
    pub distance: f64,
    pub stroke_rate: Option<f64>,
    pub strokes: Option<f64>,
}

impl PoolSwim {
    /// Metres a length covers: the pool's length when swum (or its
    /// average speed's worth when the pool's length is unknown), none at
    /// rest.
    pub fn metres(&self, l: &SwimLength) -> f64 {
        match (l.active, self.pool_m.filter(|m| *m > 0.0)) {
            (false, _) => 0.0,
            (true, Some(m)) => m,
            (true, None) => l.speed.unwrap_or(0.0) * l.duration_s,
        }
    }

    /// Metres swum over every length.
    pub fn distance_m(&self) -> f64 {
        self.lengths.iter().map(|l| self.metres(l)).sum()
    }

    /// What the swim reads `t` seconds in, from the length then under way;
    /// none between lengths, as while the timer is paused.
    pub fn reading_at(&self, t: f64) -> Option<PoolReading> {
        let i = self
            .lengths
            .partition_point(|l| l.start_s <= t)
            .checked_sub(1)?;
        let l = &self.lengths[i];
        if t > l.end_s() || l.duration_s <= 0.0 {
            return None;
        }
        let before: f64 = self.lengths[..i].iter().map(|x| self.metres(x)).sum();
        let speed = self.metres(l) / l.duration_s;
        let counted = |v: Option<f64>| v.filter(|_| l.active);
        Some(PoolReading {
            speed,
            distance: before + speed * (t - l.start_s),
            stroke_rate: counted(l.stroke_rate),
            strokes: counted(l.strokes),
        })
    }

    /// Whole seconds from the first length's start to the last one's end.
    pub fn seconds(&self) -> std::ops::RangeInclusive<i64> {
        let first = self.lengths.first().map_or(0, |l| l.start_s.ceil() as i64);
        let last = self
            .lengths
            .iter()
            .map(SwimLength::end_s)
            .fold(0.0, f64::max)
            .floor() as i64;
        first..=last
    }

    /// The swim with length `i` split into two of half its time, each
    /// with half its strokes: a turn the watch missed.
    pub fn split(&self, i: usize) -> Option<PoolSwim> {
        let l = self.lengths.get(i)?;
        let half = l.duration_s / 2.0;
        let first = SwimLength {
            duration_s: half,
            strokes: l.strokes.map(|s| s / 2.0),
            ..l.clone()
        };
        let second = SwimLength {
            start_s: l.start_s + half,
            ..first.clone()
        };
        let mut lengths = self.lengths.clone();
        lengths.splice(i..=i, [first, second]);
        Some(PoolSwim {
            lengths,
            ..self.clone()
        })
    }

    /// The swim with length `i` swum (`active`) or a rest at the wall.
    pub fn with_active(&self, i: usize, active: bool) -> Option<PoolSwim> {
        let mut swim = self.clone();
        let l = swim.lengths.get_mut(i)?;
        l.active = active;
        Some(swim)
    }

    /// The swim in a pool `metres` long.
    pub fn with_pool(&self, metres: f64) -> Option<PoolSwim> {
        (metres.is_finite() && metres > 0.0).then(|| PoolSwim {
            pool_m: Some(metres),
            ..self.clone()
        })
    }

    /// The swim with lengths `i` and `i + 1` made one, their time and
    /// strokes together: a turn the watch counted that was not.
    pub fn merge_next(&self, i: usize) -> Option<PoolSwim> {
        let (a, b) = (self.lengths.get(i)?, self.lengths.get(i + 1)?);
        let sum = |x: Option<f64>, y: Option<f64>| match (x, y) {
            (None, None) => None,
            (x, y) => Some(x.unwrap_or(0.0) + y.unwrap_or(0.0)),
        };
        let duration_s = b.end_s() - a.start_s;
        let strokes = sum(a.strokes, b.strokes);
        let merged = SwimLength {
            start_s: a.start_s,
            duration_s,
            active: a.active || b.active,
            stroke: a.stroke.clone().or_else(|| b.stroke.clone()),
            strokes,
            stroke_rate: strokes
                .filter(|_| duration_s > 0.0)
                .map(|s| 60.0 * s / duration_s),
            speed: None,
        };
        let mut lengths = self.lengths.clone();
        lengths.splice(i..=i + 1, [merged]);
        Some(PoolSwim {
            lengths,
            ..self.clone()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn length(start_s: f64, duration_s: f64, active: bool) -> SwimLength {
        SwimLength {
            start_s,
            duration_s,
            active,
            stroke: active.then(|| "freestyle".into()),
            strokes: active.then_some(12.0),
            stroke_rate: active.then_some(24.0),
            speed: active.then_some(25.0 / duration_s),
        }
    }

    fn swim() -> PoolSwim {
        PoolSwim {
            pool_m: Some(25.0),
            lengths: vec![
                length(0.0, 25.0, true),
                length(25.0, 10.0, false),
                length(35.0, 50.0, true),
            ],
        }
    }

    #[test]
    fn reads_each_length_at_its_own_speed() {
        let s = swim();
        let r = s.reading_at(10.0).unwrap();
        assert_eq!((r.speed, r.distance, r.strokes), (1.0, 10.0, Some(12.0)));
        let rest = s.reading_at(30.0).unwrap();
        assert_eq!((rest.speed, rest.distance, rest.strokes), (0.0, 25.0, None));
        assert_eq!(s.reading_at(60.0).unwrap().speed, 0.5);
        assert_eq!(s.reading_at(90.0), None);
        assert_eq!(s.seconds(), 0..=85);
        assert_eq!(s.distance_m(), 50.0);
    }

    #[test]
    fn a_missed_turn_splits_and_an_extra_one_merges() {
        let split = swim().split(2).unwrap();
        assert_eq!(split.lengths.len(), 4);
        assert_eq!(split.distance_m(), 75.0);
        assert_eq!(
            (split.lengths[3].start_s, split.lengths[3].duration_s),
            (60.0, 25.0)
        );
        assert_eq!(split.lengths[3].strokes, Some(6.0));
        assert_eq!(split.reading_at(70.0).unwrap().speed, 1.0);

        let merged = split.merge_next(2).unwrap();
        assert_eq!(merged.lengths.len(), 3);
        assert_eq!(merged.distance_m(), 50.0);
        assert_eq!(merged.lengths[2].strokes, Some(12.0));
        assert_eq!(merged.lengths[2].stroke_rate, Some(60.0 * 12.0 / 50.0));
        assert!(swim().merge_next(2).is_none());
    }

    #[test]
    fn rests_and_the_pools_length_can_change() {
        assert_eq!(swim().with_active(1, true).unwrap().distance_m(), 75.0);
        assert_eq!(swim().with_pool(50.0).unwrap().distance_m(), 100.0);
        assert!(swim().with_pool(0.0).is_none() && swim().with_active(9, true).is_none());
    }

    #[test]
    fn without_a_pool_length_each_length_covers_its_speed() {
        let mut s = swim();
        s.pool_m = None;
        s.lengths[2].speed = Some(0.4);
        assert_eq!(s.distance_m(), 25.0 + 20.0);
    }
}
