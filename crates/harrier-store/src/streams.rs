//! Per-stream blobs: one row per channel, and one per field named
//! `field:<key>` with the file's unit.

use std::collections::{BTreeMap, BTreeSet};

use harrier_core::{ActivityId, AthleteId, Channel, FieldInfo, StreamKey, Streams};
use rusqlite::{Connection, params};

use crate::{Result, codec};

/// Prefix of the row names of fields, which keeps them apart from channels.
const FIELD_PREFIX: &str = "field:";

pub(crate) fn row_name(key: &StreamKey) -> String {
    match key {
        StreamKey::Channel(c) => c.as_str().to_string(),
        StreamKey::Field(k) => format!("{FIELD_PREFIX}{k}"),
    }
}

pub(crate) fn parse_row_name(name: &str) -> Result<StreamKey> {
    Ok(match name.strip_prefix(FIELD_PREFIX) {
        Some(k) => StreamKey::Field(k.to_string()),
        None => StreamKey::Channel(name.parse()?),
    })
}

/// Replaces all stored channels and fields of an activity.
pub fn save(conn: &Connection, id: ActivityId, streams: &Streams) -> Result<()> {
    conn.execute("DELETE FROM stream WHERE activity_id = ?1", [id])?;
    let mut stmt = conn.prepare(
        "INSERT INTO stream (activity_id, channel, sample_hz, codec, data, unit)
         VALUES (?1, ?2, 1, ?3, ?4, ?5)",
    )?;
    let channels = streams
        .channels()
        .map(|(c, v)| (StreamKey::Channel(c), v, None));
    let fields = streams.fields().map(|(k, f)| {
        (
            StreamKey::Field(k.into()),
            f.values.as_slice(),
            Some(&f.unit),
        )
    });
    for (key, values, unit) in channels.chain(fields) {
        stmt.execute(params![
            id,
            row_name(&key),
            codec::F32_ZSTD,
            codec::encode(values)?,
            unit
        ])?;
    }
    Ok(())
}

/// Stored streams of an activity, with field units.
fn stored(conn: &Connection, id: ActivityId) -> Result<Vec<(StreamKey, Option<String>)>> {
    let mut stmt = conn.prepare("SELECT channel, unit FROM stream WHERE activity_id = ?1")?;
    let rows = stmt.query_map([id], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
    })?;
    rows.map(|row| {
        let (name, unit) = row?;
        Ok((parse_row_name(&name)?, unit))
    })
    .collect()
}

/// Channels stored for an activity.
pub fn available(conn: &Connection, id: ActivityId) -> Result<Vec<Channel>> {
    Ok(stored(conn, id)?
        .into_iter()
        .filter_map(|(k, _)| match k {
            StreamKey::Channel(c) => Some(c),
            StreamKey::Field(_) => None,
        })
        .collect())
}

/// Fields stored for an activity, by key.
pub fn available_fields(conn: &Connection, id: ActivityId) -> Result<Vec<FieldInfo>> {
    let mut fields: Vec<FieldInfo> = stored(conn, id)?
        .into_iter()
        .filter_map(|(k, unit)| match k {
            StreamKey::Field(key) => Some(FieldInfo {
                key,
                unit: unit.unwrap_or_default(),
            }),
            StreamKey::Channel(_) => None,
        })
        .collect();
    fields.sort_by(|a, b| a.key.cmp(&b.key));
    Ok(fields)
}

/// A stream some of an athlete's activities have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StreamUse {
    pub key: StreamKey,
    /// A field's unit as its files give it (the most common when they differ).
    pub unit: Option<String>,
    pub activities: u32,
}

/// Every channel and field stored for an athlete's activities, channels
/// first, with how many activities have each.
pub fn catalog(conn: &Connection, athlete: AthleteId) -> Result<Vec<StreamUse>> {
    let mut stmt = conn.prepare(
        "SELECT s.channel, s.unit, COUNT(*) AS n FROM stream s
         JOIN activity a ON a.id = s.activity_id
         WHERE a.athlete_id = ?1
         GROUP BY s.channel, s.unit
         ORDER BY s.channel, n DESC",
    )?;
    let rows = stmt.query_map([athlete], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Option<String>>(1)?,
            r.get::<_, u32>(2)?,
        ))
    })?;
    let mut out: Vec<StreamUse> = Vec::new();
    for row in rows {
        let (name, unit, n) = row?;
        let key = parse_row_name(&name)?;
        match out.last_mut() {
            // Same stream with a rarer unit: count it, keep the common unit.
            Some(last) if last.key == key => last.activities += n,
            _ => out.push(StreamUse {
                key,
                unit,
                activities: n,
            }),
        }
    }
    out.sort_by_key(|u| matches!(u.key, StreamKey::Field(_)));
    Ok(out)
}

/// The channels each of an athlete's activities has, stored or added by
/// hand in its saved edits; only activity `only`'s when given.
pub fn channels_by_activity(
    conn: &Connection,
    athlete: AthleteId,
    only: Option<ActivityId>,
) -> Result<BTreeMap<ActivityId, BTreeSet<Channel>>> {
    let mut stmt = conn.prepare(
        "SELECT s.activity_id, s.channel FROM stream s
         JOIN activity a ON a.id = s.activity_id
         WHERE a.athlete_id = ?1 AND (?2 IS NULL OR a.id = ?2)
         UNION
         SELECT e.activity_id, e.channel FROM stream_edit e
         JOIN activity a ON a.id = e.activity_id
         WHERE a.athlete_id = ?1 AND (?2 IS NULL OR a.id = ?2) AND e.draft = 0",
    )?;
    let rows = stmt.query_map(params![athlete, only], |r| {
        Ok((r.get::<_, ActivityId>(0)?, r.get::<_, String>(1)?))
    })?;
    let mut out: BTreeMap<ActivityId, BTreeSet<Channel>> = BTreeMap::new();
    for row in rows {
        let (id, name) = row?;
        if let StreamKey::Channel(c) = parse_row_name(&name)? {
            out.entry(id).or_default().insert(c);
        }
    }
    Ok(out)
}

/// Loads only the requested channels; missing ones are left out. An empty
/// `channels` loads everything, fields included.
pub fn load(conn: &Connection, id: ActivityId, channels: &[Channel]) -> Result<Streams> {
    load_where(conn, id, |k| match k {
        _ if channels.is_empty() => true,
        StreamKey::Channel(c) => channels.contains(c),
        StreamKey::Field(_) => false,
    })
}

/// Loads only the requested channels and fields; missing ones are left out.
pub fn load_keys(conn: &Connection, id: ActivityId, keys: &[StreamKey]) -> Result<Streams> {
    load_where(conn, id, |k| keys.contains(k))
}

fn load_where(
    conn: &Connection,
    id: ActivityId,
    wanted: impl Fn(&StreamKey) -> bool,
) -> Result<Streams> {
    let mut stmt =
        conn.prepare("SELECT channel, codec, data, unit FROM stream WHERE activity_id = ?1")?;
    let rows = stmt.query_map([id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Vec<u8>>(2)?,
            r.get::<_, Option<String>>(3)?,
        ))
    })?;
    let mut decoded = Vec::new();
    for row in rows {
        let (name, codec_name, data, unit) = row?;
        let key = parse_row_name(&name)?;
        if wanted(&key) {
            decoded.push((key, unit, codec::decode(&codec_name, &data)?));
        }
    }
    let len = decoded.first().map_or(0, |(_, _, v)| v.len());
    let mut streams = Streams::new(len);
    for (key, unit, values) in decoded {
        match key {
            StreamKey::Channel(c) => streams.insert(c, values),
            StreamKey::Field(k) => streams.insert_field(&k, &unit.unwrap_or_default(), values),
        }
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

    #[test]
    fn saves_and_loads_fields_with_units() {
        let conn = crate::open_in_memory().unwrap();
        let id =
            activities::insert(&conn, &activities::tests::sample(Utc::now(), Sport::Run)).unwrap();
        let mut s = Streams::new(2);
        s.insert(Channel::Power, vec![280.0, 282.0]);
        s.insert_field("Form Power", "Watts", vec![70.0, 71.0]);
        s.insert_field("stance_time", "ms", vec![250.0, f32::NAN]);
        save(&conn, id, &s).unwrap();

        assert_eq!(available(&conn, id).unwrap(), vec![Channel::Power]);
        let fields = available_fields(&conn, id).unwrap();
        assert_eq!(
            fields,
            vec![
                FieldInfo {
                    key: "Form Power".into(),
                    unit: "Watts".into()
                },
                FieldInfo {
                    key: "stance_time".into(),
                    unit: "ms".into()
                },
            ]
        );
        // Channel lists leave fields out; an empty list loads everything.
        assert_eq!(
            load(&conn, id, &[Channel::Power]).unwrap().fields().count(),
            0
        );
        assert_eq!(load(&conn, id, &[]).unwrap().field_infos(), fields);

        let keys = [
            StreamKey::Field("stance_time".into()),
            StreamKey::Field("missing".into()),
        ];
        let some = load_keys(&conn, id, &keys).unwrap();
        assert!(some.get(Channel::Power).is_none());
        assert_eq!(some.field("stance_time").unwrap().unit, "ms");
        assert!(some.field("Form Power").is_none());

        let mut second = activities::tests::sample(Utc::now(), Sport::Run);
        second.file_hash = Some("another-file".into());
        let other = activities::insert(&conn, &second).unwrap();
        let mut t = Streams::new(1);
        t.insert(Channel::Hr, vec![140.0]);
        t.insert_field("stance_time", "ms", vec![240.0]);
        save(&conn, other, &t).unwrap();
        // Channels by activity leave fields out.
        let by_activity = channels_by_activity(&conn, 1, None).unwrap();
        assert_eq!(by_activity[&id], BTreeSet::from([Channel::Power]));
        assert_eq!(by_activity[&other], BTreeSet::from([Channel::Hr]));
        let only = channels_by_activity(&conn, 1, Some(other)).unwrap();
        assert_eq!(only.keys().copied().collect::<Vec<_>>(), vec![other]);
        let uses: Vec<(String, Option<String>, u32)> = catalog(&conn, 1)
            .unwrap()
            .into_iter()
            .map(|u| (serde_json::to_string(&u.key).unwrap(), u.unit, u.activities))
            .collect();
        assert_eq!(
            uses,
            vec![
                (r#""hr""#.into(), None, 1),
                (r#""power""#.into(), None, 1),
                (r#""Form Power""#.into(), Some("Watts".into()), 1),
                (r#""stance_time""#.into(), Some("ms".into()), 2),
            ]
        );
    }
}
