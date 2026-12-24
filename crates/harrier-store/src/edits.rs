//! Samples edited by hand, kept beside the streams as read: saved edits,
//! and a draft the editor works on until it is saved or discarded.

use std::collections::BTreeMap;

use harrier_core::{ActivityId, StreamKey, Streams};
use rusqlite::{Connection, params};

use crate::streams::{parse_row_name, row_name};
use crate::{Result, codec};

/// One stream's edits: where `edited`, the sample reads `values` (`NaN`
/// for a gap); elsewhere it reads as stored.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Overlay {
    pub values: Vec<f32>,
    pub edited: Vec<bool>,
}

impl Overlay {
    /// An overlay of `len` samples with nothing edited.
    pub fn new(len: usize) -> Self {
        Self {
            values: vec![f32::NAN; len],
            edited: vec![false; len],
        }
    }

    pub fn is_empty(&self) -> bool {
        !self.edited.iter().any(|e| *e)
    }

    /// Grows to `len` samples, leaving the new ones unedited.
    pub fn grow(&mut self, len: usize) {
        if self.values.len() < len {
            self.values.resize(len, f32::NAN);
            self.edited.resize(len, false);
        }
    }
}

/// Every stream's edits, by stream.
pub type Overlays = BTreeMap<StreamKey, Overlay>;

/// Which edits: those saved, or the draft.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditState {
    Saved,
    Draft,
}

impl EditState {
    fn flag(self) -> i64 {
        match self {
            EditState::Saved => 0,
            EditState::Draft => 1,
        }
    }
}

/// An activity's edits in `state`; none when there are none.
pub fn load(conn: &Connection, id: ActivityId, state: EditState) -> Result<Overlays> {
    let mut stmt = conn.prepare(
        "SELECT channel, codec, data, mask FROM stream_edit
         WHERE activity_id = ?1 AND draft = ?2",
    )?;
    let rows = stmt.query_map(params![id, state.flag()], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Vec<u8>>(2)?,
            r.get::<_, Vec<u8>>(3)?,
        ))
    })?;
    let mut out = Overlays::new();
    for row in rows {
        let (name, codec_name, data, mask) = row?;
        let values = codec::decode(&codec_name, &data)?;
        let edited = codec::decode(&codec_name, &mask)?
            .iter()
            .map(|m| *m > 0.5)
            .collect();
        out.insert(parse_row_name(&name)?, Overlay { values, edited });
    }
    Ok(out)
}

/// Replaces an activity's edits in `state`; streams with nothing edited
/// are left out.
pub fn save(
    conn: &Connection,
    id: ActivityId,
    state: EditState,
    overlays: &Overlays,
) -> Result<()> {
    conn.execute(
        "DELETE FROM stream_edit WHERE activity_id = ?1 AND draft = ?2",
        params![id, state.flag()],
    )?;
    let mut stmt = conn.prepare(
        "INSERT INTO stream_edit (activity_id, channel, draft, codec, data, mask)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )?;
    for (key, o) in overlays.iter().filter(|(_, o)| !o.is_empty()) {
        let mask: Vec<f32> = o
            .edited
            .iter()
            .map(|e| if *e { 1.0 } else { 0.0 })
            .collect();
        stmt.execute(params![
            id,
            row_name(key),
            state.flag(),
            codec::F32_ZSTD,
            codec::encode(&o.values)?,
            codec::encode(&mask)?,
        ])?;
    }
    Ok(())
}

/// Whether the activity has a draft, even one that edits nothing.
pub fn has_draft(conn: &Connection, id: ActivityId) -> Result<bool> {
    Ok(conn
        .prepare("SELECT 1 FROM stream_edit WHERE activity_id = ?1 AND draft = 1 LIMIT 1")?
        .exists([id])?)
}

/// Drops the draft.
pub fn discard_draft(conn: &Connection, id: ActivityId) -> Result<()> {
    conn.execute(
        "DELETE FROM stream_edit WHERE activity_id = ?1 AND draft = 1",
        [id],
    )?;
    Ok(())
}

/// Makes the draft the saved edits.
pub fn commit_draft(conn: &Connection, id: ActivityId) -> Result<()> {
    conn.execute(
        "DELETE FROM stream_edit WHERE activity_id = ?1 AND draft = 0",
        [id],
    )?;
    conn.execute(
        "UPDATE stream_edit SET draft = 0 WHERE activity_id = ?1 AND draft = 1",
        [id],
    )?;
    Ok(())
}

/// Whether the activity has saved edits.
pub fn edited(conn: &Connection, id: ActivityId) -> Result<bool> {
    Ok(conn
        .prepare("SELECT 1 FROM stream_edit WHERE activity_id = ?1 AND draft = 0 LIMIT 1")?
        .exists([id])?)
}

/// `s` with `overlays` written over it. A stream `s` lacks is added, gaps
/// but for its edits; edits past the end of `s` are left out.
pub fn apply(s: &mut Streams, overlays: &Overlays) {
    let len = s.len();
    for (key, o) in overlays.iter().filter(|(_, o)| !o.is_empty()) {
        let mut values = s
            .get_key(key)
            .map(<[f32]>::to_vec)
            .unwrap_or_else(|| vec![f32::NAN; len]);
        for (i, v) in values.iter_mut().enumerate() {
            if o.edited.get(i).copied().unwrap_or(false) {
                *v = o.values[i];
            }
        }
        match key {
            StreamKey::Channel(c) => s.insert(*c, values),
            StreamKey::Field(k) => {
                let unit = s.field(k).map(|f| f.unit.clone()).unwrap_or_default();
                s.insert_field(k, &unit, values);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activities;
    use chrono::Utc;
    use harrier_core::{Channel, Sport};

    fn edits(at: &[(usize, f32)], len: usize) -> Overlay {
        let mut o = Overlay::new(len);
        for (i, v) in at {
            o.values[*i] = *v;
            o.edited[*i] = true;
        }
        o
    }

    #[test]
    fn drafts_are_saved_committed_and_discarded() {
        let conn = crate::open_in_memory().unwrap();
        let id =
            activities::insert(&conn, &activities::tests::sample(Utc::now(), Sport::Run)).unwrap();
        let speed = StreamKey::Channel(Channel::Speed);
        let mut draft = Overlays::new();
        draft.insert(speed.clone(), edits(&[(1, 3.0), (2, f32::NAN)], 4));
        draft.insert(Channel::Hr.into(), Overlay::new(4));
        save(&conn, id, EditState::Draft, &draft).unwrap();
        assert!(has_draft(&conn, id).unwrap());
        assert!(load(&conn, id, EditState::Saved).unwrap().is_empty());
        let back = load(&conn, id, EditState::Draft).unwrap();
        assert_eq!(back.len(), 1, "unedited streams are left out");
        assert!(back[&speed].values[2].is_nan() && back[&speed].edited[2]);

        commit_draft(&conn, id).unwrap();
        assert!(!has_draft(&conn, id).unwrap());
        assert!(edited(&conn, id).unwrap());
        assert_eq!(
            load(&conn, id, EditState::Saved).unwrap()[&speed].values[1],
            3.0
        );

        save(&conn, id, EditState::Draft, &Overlays::new()).unwrap();
        discard_draft(&conn, id).unwrap();
        assert!(edited(&conn, id).unwrap(), "the saved edits stay");
    }

    #[test]
    fn overlays_write_over_streams() {
        let mut s = Streams::new(4);
        s.insert(Channel::Speed, vec![1.0, 9.0, 1.0, 1.0]);
        let mut o = Overlays::new();
        o.insert(Channel::Speed.into(), edits(&[(1, 1.0)], 4));
        o.insert(Channel::Power.into(), edits(&[(0, 200.0), (6, 1.0)], 7));
        apply(&mut s, &o);
        assert_eq!(s.get(Channel::Speed).unwrap(), &[1.0, 1.0, 1.0, 1.0]);
        let power = s.get(Channel::Power).unwrap();
        assert_eq!(power[0], 200.0);
        assert!(power[1].is_nan() && power.len() == 4);
    }
}
