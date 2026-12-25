//! A pool swim read from its FIT file against GoldenCheetah's import of
//! the same file (a Forerunner 945, which writes lengths in batches).

use harrier_core::Channel;
use harrier_import::{Normalised, normalise, parse};

const FIT: &str = "20210809-191609-activity_7284381182.fit";
const GC: &str = "2021_08_09_19_16_10.json";

fn read(relative: &str) -> Normalised {
    let bytes = std::fs::read(harrier_fixtures::path(relative)).unwrap();
    let (_, raws) = parse(&bytes).unwrap();
    normalise(&raws[0])
}

/// Mean speed over moving seconds, in metres a second.
fn moving_speed(n: &Normalised) -> f64 {
    let speed = n.streams.get(Channel::Speed).unwrap();
    let moving = n.streams.get(Channel::Moving).unwrap();
    let kept: Vec<f64> = speed
        .iter()
        .zip(moving)
        .filter(|(s, m)| s.is_finite() && **m > 0.5)
        .map(|(s, _)| *s as f64)
        .collect();
    kept.iter().sum::<f64>() / kept.len() as f64
}

#[test]
fn pool_swim_matches_goldencheetah() {
    harrier_fixtures::require!(FIT, GC);
    let (ours, gc) = (read(FIT), read(GC));
    assert_eq!(ours.activity.distance_m, Some(1900.0));
    let (a, b) = (moving_speed(&ours), moving_speed(&gc));
    assert!((a - b).abs() / b < 0.005, "speed {a} against GC's {b}");
    let (a, b) = (ours.activity.moving_s, gc.activity.moving_s);
    assert!((a - b).abs() / b < 0.01, "moving {a} s against GC's {b} s");
}

#[test]
fn goldencheetahs_export_keeps_the_same_lengths() {
    harrier_fixtures::require!(FIT, GC);
    let (ours, gc) = (read(FIT), read(GC));
    assert_eq!(gc.activity.sub_sport.as_deref(), Some("lap_swimming"));
    let (a, b) = (ours.pool.unwrap(), gc.pool.unwrap());
    assert_eq!(b.pool_m, a.pool_m);
    assert_eq!(b.distance_m(), a.distance_m());
    let summary = |p: &harrier_core::PoolSwim| -> Vec<_> {
        p.lengths
            .iter()
            .map(|l| (l.active, l.stroke.clone(), l.strokes, l.duration_s))
            .collect()
    };
    // GoldenCheetah times a length by its timer, the FIT reader by its
    // elapsed time, so it keeps a closing rest the watch gave no elapsed
    // time; the lengths swum are the same.
    let (gc_lengths, fit_lengths) = (summary(&b), summary(&a));
    assert_eq!(gc_lengths[..fit_lengths.len()], fit_lengths);
    assert!(gc_lengths[fit_lengths.len()..].iter().all(|l| !l.0));
    assert_eq!(gc.activity.distance_m, Some(1900.0));
}
