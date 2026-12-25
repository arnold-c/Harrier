//! What readers do with a pool swim's lengths: each length read at its
//! own steady speed, rests at none, its stroke rate the cadence and its
//! stroke count the `strokes_per_length` field.

use std::collections::HashSet;

use harrier_core::{PoolReading, PoolSwim, RawField, RawSample};

fn set_pool_reading(s: &mut RawSample, reading: Option<PoolReading>) {
    s.speed = reading.map(|r| r.speed);
    s.distance = reading.map(|r| r.distance);
    s.cadence = reading.and_then(|r| r.stroke_rate);
}

/// Gives the samples the lengths' speed, distance and stroke rate, adding
/// a sample for each second of a length the records skip, so each length
/// reads steady rather than as a spike when it ends. Without lengths (an
/// open water swim) the samples are left as they are.
pub(crate) fn apply_pool_lengths(samples: &mut Vec<RawSample>, pool: &PoolSwim) {
    if pool.lengths.is_empty() {
        return;
    }
    for s in samples.iter_mut() {
        set_pool_reading(s, pool.reading_at(s.t));
    }
    let have: HashSet<i64> = samples.iter().map(|s| s.t.round() as i64).collect();
    let missing: Vec<RawSample> = pool
        .seconds()
        .filter(|t| !have.contains(t))
        .filter_map(|t| {
            let reading = pool.reading_at(t as f64)?;
            let mut s = RawSample {
                t: t as f64,
                ..RawSample::default()
            };
            set_pool_reading(&mut s, Some(reading));
            Some(s)
        })
        .collect();
    samples.extend(missing);
    samples.sort_by(|a, b| a.t.total_cmp(&b.t));
}

/// Strokes over each length, held through the length, when the watch
/// counted them.
pub(crate) fn strokes_field(pool: &PoolSwim) -> Option<RawField> {
    let points: Vec<(f64, f64)> = pool
        .seconds()
        .filter_map(|t| Some((t as f64, pool.reading_at(t as f64)?.strokes?)))
        .collect();
    (!points.is_empty()).then(|| RawField {
        key: "strokes_per_length".into(),
        unit: "strokes".into(),
        points,
    })
}
