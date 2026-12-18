//! A Garmin triathlon recorded in multisport mode: one file, five sessions.

use std::path::Path;

use harrier_core::{RawPart, Sport};

#[test]
fn reads_each_leg_and_transition_of_a_triathlon() {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../test-files/1822724979_ACTIVITY.fit");
    let Ok(bytes) = std::fs::read(&path) else {
        eprintln!("skipped: {} is missing", path.display());
        return;
    };
    let (_, parts) = harrier_import::parse(&bytes).unwrap();
    let sports: Vec<_> = parts.iter().map(|p| p.sport).collect();
    assert_eq!(
        sports,
        [
            Sport::Swim,
            Sport::Other,
            Sport::Bike,
            Sport::Other,
            Sport::Run
        ]
    );
    let roles: Vec<_> = parts.iter().map(|p| p.part).collect();
    assert_eq!(
        roles,
        (0..5)
            .map(|i| Some(RawPart {
                index: i,
                transition: i % 2 == 1
            }))
            .collect::<Vec<_>>()
    );
    assert_eq!(parts[1].name.as_deref(), Some("Transition 1"));
    assert_eq!(parts[3].sub_sport.as_deref(), Some("transition"));

    // Each part runs from where the one before ended, T1 included though
    // its timer only restarted as the bike began.
    let elapsed: Vec<f64> = parts
        .iter()
        .map(|p| p.totals.elapsed_s.unwrap().round())
        .collect();
    assert_eq!(elapsed, [1801.0, 298.0, 10726.0, 98.0, 6188.0]);
    for pair in parts.windows(2) {
        let end = pair[0].start_utc
            + chrono::Duration::milliseconds((pair[0].totals.elapsed_s.unwrap() * 1000.0) as i64);
        let gap = (pair[1].start_utc - end).num_milliseconds().abs();
        assert!(gap <= 1000, "{gap} ms between parts");
    }

    // Records and laps go to their own part.
    let samples: Vec<usize> = parts.iter().map(|p| p.samples.len()).collect();
    assert_eq!(samples.iter().sum::<usize>(), 17328);
    assert!(samples.iter().all(|n| *n > 0), "{samples:?}");
    let laps: Vec<usize> = parts.iter().map(|p| p.laps.len()).collect();
    assert_eq!(laps, [1, 1, 19, 1, 21]);
    assert!(parts[1].laps[0].start_s.abs() < 1.0, "{:?}", parts[1].laps);
    assert!(parts[4].samples.iter().all(|s| s.t >= 0.0 && s.t <= 6188.0));
}
