//! Pool swims' lengths: as read, as edited and saved, and the editor's
//! draft.

use harrier_core::{ActivityId, PoolSwim};
use rusqlite::{Connection, OptionalExtension, params};

use crate::Result;

/// Which lengths: as read from the file, as edited and saved, or the draft.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwimState {
    Read,
    Saved,
    Draft,
}

impl SwimState {
    fn flag(self) -> i64 {
        match self {
            SwimState::Read => 0,
            SwimState::Saved => 1,
            SwimState::Draft => 2,
        }
    }
}

/// Replaces the activity's lengths in `state`.
pub fn save(conn: &Connection, id: ActivityId, state: SwimState, swim: &PoolSwim) -> Result<()> {
    conn.execute(
        "INSERT INTO pool_swim (activity_id, state, pool_m, lengths_json) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (activity_id, state) DO UPDATE
           SET pool_m = excluded.pool_m, lengths_json = excluded.lengths_json",
        params![
            id,
            state.flag(),
            swim.pool_m,
            serde_json::to_string(&swim.lengths)?
        ],
    )?;
    Ok(())
}

/// The activity's lengths in `state`, if it has any.
pub fn load(conn: &Connection, id: ActivityId, state: SwimState) -> Result<Option<PoolSwim>> {
    let row: Option<(Option<f64>, String)> = conn
        .query_row(
            "SELECT pool_m, lengths_json FROM pool_swim WHERE activity_id = ?1 AND state = ?2",
            params![id, state.flag()],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    row.map(|(pool_m, json)| {
        Ok(PoolSwim {
            pool_m,
            lengths: serde_json::from_str(&json)?,
        })
    })
    .transpose()
}

/// The lengths in effect: the first of `states` the activity has.
pub fn first_of(
    conn: &Connection,
    id: ActivityId,
    states: &[SwimState],
) -> Result<Option<PoolSwim>> {
    for s in states {
        if let Some(swim) = load(conn, id, *s)? {
            return Ok(Some(swim));
        }
    }
    Ok(None)
}

pub fn delete(conn: &Connection, id: ActivityId, state: SwimState) -> Result<()> {
    conn.execute(
        "DELETE FROM pool_swim WHERE activity_id = ?1 AND state = ?2",
        params![id, state.flag()],
    )?;
    Ok(())
}

/// Makes the draft lengths the saved ones, when there is a draft.
pub fn commit_draft(conn: &Connection, id: ActivityId) -> Result<()> {
    if load(conn, id, SwimState::Draft)?.is_none() {
        return Ok(());
    }
    delete(conn, id, SwimState::Saved)?;
    conn.execute(
        "UPDATE pool_swim SET state = 1 WHERE activity_id = ?1 AND state = 2",
        [id],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activities;
    use chrono::Utc;
    use harrier_core::{Sport, SwimLength};

    fn swim(lengths: usize) -> PoolSwim {
        PoolSwim {
            pool_m: Some(25.0),
            lengths: (0..lengths)
                .map(|i| SwimLength {
                    start_s: 30.0 * i as f64,
                    duration_s: 30.0,
                    active: true,
                    stroke: Some("freestyle".into()),
                    strokes: Some(12.0),
                    stroke_rate: Some(24.0),
                    speed: None,
                })
                .collect(),
        }
    }

    #[test]
    fn lengths_as_read_saved_and_drafted() {
        let conn = crate::open_in_memory().unwrap();
        let id =
            activities::insert(&conn, &activities::tests::sample(Utc::now(), Sport::Swim)).unwrap();
        save(&conn, id, SwimState::Read, &swim(2)).unwrap();
        save(&conn, id, SwimState::Draft, &swim(3)).unwrap();
        let all = [SwimState::Draft, SwimState::Saved, SwimState::Read];
        assert_eq!(first_of(&conn, id, &all).unwrap().unwrap().lengths.len(), 3);
        assert_eq!(
            first_of(&conn, id, &all[1..])
                .unwrap()
                .unwrap()
                .lengths
                .len(),
            2
        );

        commit_draft(&conn, id).unwrap();
        assert!(load(&conn, id, SwimState::Draft).unwrap().is_none());
        assert_eq!(load(&conn, id, SwimState::Saved).unwrap(), Some(swim(3)));
        assert_eq!(load(&conn, id, SwimState::Read).unwrap(), Some(swim(2)));
    }
}
