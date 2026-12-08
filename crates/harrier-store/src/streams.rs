//! Per-channel stream blobs.

use harrier_core::{ActivityId, Channel, Streams};
use rusqlite::{Connection, params};

use crate::{Result, codec};

/// Replaces all stored channels of an activity.
pub fn save(conn: &Connection, id: ActivityId, streams: &Streams) -> Result<()> {
    conn.execute("DELETE FROM stream WHERE activity_id = ?1", [id])?;
    let mut stmt = conn.prepare(
        "INSERT INTO stream (activity_id, channel, sample_hz, codec, data)
         VALUES (?1, ?2, 1, ?3, ?4)",
    )?;
    for (channel, values) in streams.channels() {
        stmt.execute(params![
            id,
            channel.as_str(),
            codec::F32_ZSTD,
            codec::encode(values)?
        ])?;
    }
    Ok(())
}

/// Channels stored for an activity.
pub fn available(conn: &Connection, id: ActivityId) -> Result<Vec<Channel>> {
    let mut stmt = conn.prepare("SELECT channel FROM stream WHERE activity_id = ?1")?;
    let names = stmt.query_map([id], |r| r.get::<_, String>(0))?;
    names.map(|n| Ok(n?.parse()?)).collect()
}

/// Loads only the requested channels; missing ones are left out. An empty
/// `channels` loads everything.
pub fn load(conn: &Connection, id: ActivityId, channels: &[Channel]) -> Result<Streams> {
    let mut stmt =
        conn.prepare("SELECT channel, codec, data FROM stream WHERE activity_id = ?1")?;
    let rows = stmt.query_map([id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Vec<u8>>(2)?,
        ))
    })?;
    let mut decoded = Vec::new();
    for row in rows {
        let (name, codec_name, data) = row?;
        let channel: Channel = name.parse()?;
        if channels.is_empty() || channels.contains(&channel) {
            decoded.push((channel, codec::decode(&codec_name, &data)?));
        }
    }
    let len = decoded.first().map_or(0, |(_, v)| v.len());
    let mut streams = Streams::new(len);
    for (channel, values) in decoded {
        streams.insert(channel, values);
    }
    Ok(streams)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activities;
    use chrono::Utc;
    use harrier_core::Sport;

    #[test]
    fn saves_and_loads_selected_channels() {
        let conn = crate::open_in_memory().unwrap();
        let id =
            activities::insert(&conn, &activities::tests::sample(Utc::now(), Sport::Bike)).unwrap();
        let mut s = Streams::new(3);
        s.insert(Channel::Hr, vec![120.0, f32::NAN, 125.0]);
        s.insert(Channel::Power, vec![200.0, 210.0, 220.0]);
        save(&conn, id, &s).unwrap();

        let hr = load(&conn, id, &[Channel::Hr]).unwrap();
        assert_eq!(hr.len(), 3);
        assert!(hr.get(Channel::Power).is_none());
        assert!(hr.get(Channel::Hr).unwrap()[1].is_nan());

        let mut all = available(&conn, id).unwrap();
        all.sort();
        assert_eq!(all, vec![Channel::Hr, Channel::Power]);
        assert_eq!(
            load(&conn, id, &[]).unwrap().get(Channel::Power).unwrap(),
            &[200.0, 210.0, 220.0]
        );
    }
}
