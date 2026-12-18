//! Strength sets from two recordings of one session: which record more,
//! and filling one's missing ratings (RPE, RIR) from the other. A lifting
//! app's log rates its sets; a watch only counts them.

use harrier_core::strength::StrengthSet;
use harrier_core::{ActivityId, RawSet};
use harrier_store::{Connection, strength};

use crate::Result;

/// How much sets record, compared in order: how many are rated (RPE or
/// RIR), how many have a load, how many there are.
pub(crate) fn set_detail(sets: &[RawSet]) -> (usize, usize, usize) {
    (
        sets.iter()
            .filter(|s| s.rpe.is_some() || s.rir.is_some())
            .count(),
        sets.iter().filter(|s| s.load_kg.is_some()).count(),
        sets.len(),
    )
}

/// True when two recordings hold the same sets: the same count, reps and
/// loads in order (ratings aside).
fn same_sets(a: &[RawSet], b: &[RawSet]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.reps == y.reps
                && match (x.load_kg, y.load_kg) {
                    (Some(p), Some(q)) => (p - q).abs() < 1e-6,
                    (p, q) => p.is_none() && q.is_none(),
                }
        })
}

fn stored_sets(conn: &Connection, id: ActivityId) -> Result<Vec<RawSet>> {
    Ok(strength::sets(conn, id)?
        .iter()
        .map(StrengthSet::to_raw)
        .collect())
}

/// Fills the stored sets' missing RPE and RIR from `fresh` when they are
/// the same sets. Returns whether any was filled.
pub(crate) fn fill_efforts(conn: &Connection, id: ActivityId, fresh: &[RawSet]) -> Result<bool> {
    let stored = stored_sets(conn, id)?;
    if !same_sets(&stored, fresh) {
        return Ok(false);
    }
    let mut any = false;
    for (i, f) in fresh.iter().enumerate() {
        any |= strength::fill_set_effort(conn, id, i as u32, f.rpe, f.rir)?;
    }
    Ok(any)
}

/// Adds an incoming recording's sets to library activity `id`: the
/// ratings its own sets lack when they are the same sets, else all of them
/// where it has none or they record more. Returns what was added, for the
/// import's report.
pub(crate) fn stack_sets(
    conn: &Connection,
    id: ActivityId,
    incoming: &[RawSet],
) -> Result<Option<&'static str>> {
    let stored = stored_sets(conn, id)?;
    if incoming.is_empty() {
        return Ok(None);
    }
    if same_sets(&stored, incoming) {
        return Ok(fill_efforts(conn, id, incoming)?.then_some("set ratings"));
    }
    if set_detail(incoming) > set_detail(&stored) {
        strength::save_sets(conn, id, incoming)?;
        return Ok(Some("sets"));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use harrier_core::{NewActivity, SourceFormat, Sport};

    fn set(load: Option<f64>, rir: Option<f64>) -> RawSet {
        RawSet {
            exercise: "Back Squat".into(),
            reps: Some(5),
            load_kg: load,
            rir,
            ..RawSet::default()
        }
    }

    fn activity(conn: &Connection, sets: &[RawSet]) -> ActivityId {
        let id = harrier_store::activities::insert(
            conn,
            &NewActivity {
                athlete_id: 1,
                start_utc: chrono::Utc::now(),
                tz_offset_s: 0,
                sport: Sport::Strength,
                sub_sport: None,
                custom_sport: None,
                name: "Lift".into(),
                duration_s: 1800.0,
                moving_s: 1800.0,
                distance_m: None,
                ascent_m: None,
                device: None,
                format: SourceFormat::Fit,
                file_hash: None,
                source_path: None,
                rpe: None,
                weight_kg: None,
                workout_zone: None,
                workout_code: None,
                keywords: vec![],
                places: vec![],
                notes_md: String::new(),
                manual: false,
                is_test: false,
                edited_fields: vec![],
            },
        )
        .unwrap();
        strength::save_sets(conn, id, sets).unwrap();
        id
    }

    fn rirs(conn: &Connection, id: ActivityId) -> Vec<Option<f64>> {
        strength::sets(conn, id)
            .unwrap()
            .iter()
            .map(|s| s.rir)
            .collect()
    }

    #[test]
    fn a_rated_log_replaces_counted_sets() {
        let conn = harrier_store::open_in_memory().unwrap();
        let watch = activity(&conn, &[set(None, None), set(None, None), set(None, None)]);
        let log = [set(Some(100.0), Some(2.0)), set(Some(100.0), Some(1.0))];
        assert_eq!(stack_sets(&conn, watch, &log).unwrap(), Some("sets"));
        assert_eq!(rirs(&conn, watch), vec![Some(2.0), Some(1.0)]);
        assert_eq!(stack_sets(&conn, watch, &[]).unwrap(), None);
    }

    #[test]
    fn the_same_sets_only_gain_ratings() {
        let conn = harrier_store::open_in_memory().unwrap();
        let id = activity(
            &conn,
            &[set(Some(100.0), Some(3.0)), set(Some(100.0), None)],
        );
        let again = [set(Some(100.0), Some(1.0)), set(Some(100.0), Some(0.0))];
        assert_eq!(stack_sets(&conn, id, &again).unwrap(), Some("set ratings"));
        assert_eq!(
            rirs(&conn, id),
            vec![Some(3.0), Some(0.0)],
            "kept, then filled"
        );
        assert_eq!(stack_sets(&conn, id, &again).unwrap(), None);
    }
}
