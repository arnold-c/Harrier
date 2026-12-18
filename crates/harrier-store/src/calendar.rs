//! Seasons, events, day notes and full-text search.

use chrono::NaiveDate;
use harrier_core::calendar::{DayNote, Event, Season};
use harrier_core::{AthleteId, Sport};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::{Result, StoreError};

fn parse_date(s: &str) -> Result<NaiveDate> {
    s.parse()
        .map_err(|_| StoreError::Codec(format!("bad date {s}")))
}

fn bounds(from: Option<NaiveDate>, to: Option<NaiveDate>) -> (String, String) {
    (
        from.map_or("0000-01-01".into(), |d| d.to_string()),
        to.map_or("9999-12-31".into(), |d| d.to_string()),
    )
}

// ---- seasons ------------------------------------------------------------

pub fn seasons(conn: &Connection, athlete: AthleteId) -> Result<Vec<Season>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, kind, start_date, end_date, parent_id, colour, sort_order FROM season
         WHERE athlete_id = ?1 ORDER BY sort_order, start_date, id",
    )?;
    let rows = stmt.query_map([athlete], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, Option<i64>>(5)?,
            r.get::<_, String>(6)?,
            r.get::<_, i32>(7)?,
        ))
    })?;
    rows.map(|row| {
        let (id, name, kind, start, end, parent_id, colour, sort_order) = row?;
        Ok(Season {
            id: Some(id),
            name,
            kind: kind.parse()?,
            start_date: parse_date(&start)?,
            end_date: parse_date(&end)?,
            parent_id,
            colour,
            sort_order,
        })
    })
    .collect()
}

pub fn upsert_season(conn: &Connection, athlete: AthleteId, s: &Season) -> Result<i64> {
    let (start, end) = (s.start_date.to_string(), s.end_date.to_string());
    match s.id {
        Some(id) => {
            conn.execute(
                "UPDATE season SET name = ?2, kind = ?3, start_date = ?4, end_date = ?5, parent_id = ?6, colour = ?7, sort_order = ?8
                 WHERE id = ?1",
                params![id, s.name, s.kind.as_str(), start, end, s.parent_id, s.colour, s.sort_order],
            )?;
            Ok(id)
        }
        None => {
            conn.execute(
                "INSERT INTO season (athlete_id, name, kind, start_date, end_date, parent_id, colour, sort_order)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![athlete, s.name, s.kind.as_str(), start, end, s.parent_id, s.colour, s.sort_order],
            )?;
            Ok(conn.last_insert_rowid())
        }
    }
}

pub fn delete_season(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM season WHERE id = ?1", [id])?;
    Ok(())
}

// ---- events ---------------------------------------------------------------

pub fn events(
    conn: &Connection,
    athlete: AthleteId,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
) -> Result<Vec<Event>> {
    let mut stmt = conn.prepare(
        "SELECT id, date, name, kind, priority, sport, activity_id, notes, group_id FROM event
         WHERE athlete_id = ?1 AND date >= ?2 AND date <= ?3 ORDER BY date, id",
    )?;
    let (from, to) = bounds(from, to);
    let rows = stmt.query_map(params![athlete, from, to], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, Option<String>>(4)?,
            r.get::<_, Option<String>>(5)?,
            r.get::<_, Option<i64>>(6)?,
            r.get::<_, String>(7)?,
            r.get::<_, Option<i64>>(8)?,
        ))
    })?;
    rows.map(|row| {
        let (id, date, name, kind, priority, sport, activity_id, notes, group_id) = row?;
        Ok(Event {
            id: Some(id),
            date: parse_date(&date)?,
            name,
            kind: kind.parse()?,
            priority: priority.map(|p| p.parse()).transpose()?,
            sport: sport.map(|s| s.parse::<Sport>()).transpose()?,
            activity_id,
            group_id,
            notes,
        })
    })
    .collect()
}

pub fn upsert_event(conn: &Connection, athlete: AthleteId, e: &Event) -> Result<i64> {
    let priority = e.priority.map(|p| p.as_str());
    let sport = e.sport.map(|s| s.as_str());
    match e.id {
        Some(id) => {
            conn.execute(
                "UPDATE event SET date = ?2, name = ?3, kind = ?4, priority = ?5, sport = ?6, activity_id = ?7,
                   notes = ?8, group_id = ?9 WHERE id = ?1",
                params![id, e.date.to_string(), e.name, e.kind.as_str(), priority, sport, e.activity_id, e.notes, e.group_id],
            )?;
            Ok(id)
        }
        None => {
            conn.execute(
                "INSERT INTO event (athlete_id, date, name, kind, priority, sport, activity_id, notes, group_id)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![athlete, e.date.to_string(), e.name, e.kind.as_str(), priority, sport, e.activity_id, e.notes, e.group_id],
            )?;
            Ok(conn.last_insert_rowid())
        }
    }
}

pub fn delete_event(conn: &Connection, id: i64) -> Result<()> {
    conn.execute("DELETE FROM event WHERE id = ?1", [id])?;
    Ok(())
}

// ---- day notes ------------------------------------------------------------

pub fn day_notes(
    conn: &Connection,
    athlete: AthleteId,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
) -> Result<Vec<DayNote>> {
    let mut stmt = conn.prepare(
        "SELECT date, text, tags_json FROM day_note WHERE athlete_id = ?1 AND date >= ?2 AND date <= ?3
         ORDER BY date",
    )?;
    let (from, to) = bounds(from, to);
    let rows = stmt.query_map(params![athlete, from, to], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })?;
    rows.map(|row| {
        let (date, text, tags) = row?;
        Ok(DayNote {
            date: parse_date(&date)?,
            text,
            tags: serde_json::from_str(&tags)?,
        })
    })
    .collect()
}

/// Saves a day note; empty text and no tags deletes it.
pub fn upsert_day_note(conn: &Connection, athlete: AthleteId, n: &DayNote) -> Result<()> {
    if n.text.trim().is_empty() && n.tags.is_empty() {
        conn.execute(
            "DELETE FROM day_note WHERE athlete_id = ?1 AND date = ?2",
            params![athlete, n.date.to_string()],
        )?;
        return Ok(());
    }
    conn.execute(
        "INSERT INTO day_note (athlete_id, date, text, tags_json) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (athlete_id, date) DO UPDATE SET text = excluded.text, tags_json = excluded.tags_json",
        params![athlete, n.date.to_string(), n.text, serde_json::to_string(&n.tags)?],
    )?;
    Ok(())
}

// ---- search -----------------------------------------------------------------

/// A full-text search result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct SearchHit {
    /// "activity" or "day".
    pub kind: String,
    /// Activity id for activities; unused for days.
    pub activity_id: Option<i64>,
    pub date: NaiveDate,
    pub title: String,
    /// Matching text with matches wrapped in `[` `]`.
    pub snippet: String,
}

/// Searches library activities' names and notes and day notes. Each word
/// is matched as a prefix.
pub fn search(conn: &Connection, text: &str, limit: u32) -> Result<Vec<SearchHit>> {
    let query: String = text
        .split_whitespace()
        .map(|w| {
            w.chars()
                .filter(|c| c.is_alphanumeric())
                .collect::<String>()
        })
        .filter(|w| !w.is_empty())
        .map(|w| format!("\"{w}\"*"))
        .collect::<Vec<_>>()
        .join(" ");
    if query.is_empty() {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare(
        "SELECT kind, ref, date, title, snippet(search_fts, 4, '[', ']', '…', 12) FROM search_fts
         WHERE search_fts MATCH ?1
           AND NOT (kind = 'activity' AND ref IN (SELECT id FROM activity WHERE staged != 0))
         ORDER BY rank LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![query, limit], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
        ))
    })?;
    rows.map(|row| {
        let (kind, reference, date, title, snippet) = row?;
        let is_activity = kind == "activity";
        let title = if is_activity {
            title
        } else {
            let tags: Vec<String> = serde_json::from_str(&title).unwrap_or_default();
            if tags.is_empty() {
                "Day note".into()
            } else {
                format!("Day note · {}", tags.join(", "))
            }
        };
        Ok(SearchHit {
            activity_id: is_activity.then_some(reference),
            kind,
            date: parse_date(&date)?,
            title,
            snippet,
        })
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::activities::{self, ActivityPatch};
    use chrono::{TimeZone, Utc};
    use harrier_core::calendar::{EventKind, Priority, SeasonKind};

    fn d(m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2025, m, day).unwrap()
    }

    #[test]
    fn seasons_and_events() {
        let conn = crate::open_in_memory().unwrap();
        let s = Season {
            id: None,
            name: "2025".into(),
            kind: SeasonKind::Season,
            start_date: d(1, 1),
            end_date: d(12, 31),
            parent_id: None,
            colour: "#123456".into(),
            sort_order: 2,
        };
        let sid = upsert_season(&conn, 1, &s).unwrap();
        let block = Season {
            name: "Base".into(),
            kind: SeasonKind::Block,
            end_date: d(3, 31),
            parent_id: Some(sid),
            sort_order: 1,
            ..s.clone()
        };
        upsert_season(&conn, 1, &block).unwrap();
        let all = seasons(&conn, 1).unwrap();
        assert_eq!(all.len(), 2);
        // Ordered by sort_order first (1 before 2).
        assert_eq!(all[0].name, "Base");
        assert_eq!(all[1].name, "2025");

        let e = Event {
            id: None,
            date: d(6, 1),
            name: "Gran Fondo".into(),
            kind: EventKind::Race,
            priority: Some(Priority::A),
            sport: Some(Sport::Bike),
            activity_id: None,
            group_id: None,
            notes: String::new(),
        };
        let eid = upsert_event(&conn, 1, &e).unwrap();
        assert_eq!(
            events(&conn, 1, Some(d(5, 1)), Some(d(6, 30))).unwrap(),
            vec![Event { id: Some(eid), ..e }]
        );
        assert!(events(&conn, 1, Some(d(7, 1)), None).unwrap().is_empty());
        delete_season(&conn, sid).unwrap();
        assert_eq!(seasons(&conn, 1).unwrap()[0].parent_id, None);
    }

    #[test]
    fn day_notes_and_search() {
        let conn = crate::open_in_memory().unwrap();
        let start = Utc.with_ymd_and_hms(2025, 2, 3, 7, 0, 0).unwrap();
        let id = activities::insert(&conn, &activities::tests::sample(start, Sport::Bike)).unwrap();
        activities::update(
            &conn,
            id,
            &ActivityPatch {
                notes_md: Some("Legs felt heavy on the climbs".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let note = DayNote {
            date: d(2, 4),
            text: "Slept badly, sore throat".into(),
            tags: vec!["sick".into()],
        };
        upsert_day_note(&conn, 1, &note).unwrap();
        assert_eq!(day_notes(&conn, 1, None, None).unwrap(), vec![note.clone()]);

        let hits = search(&conn, "heav", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].activity_id, Some(id));
        assert!(hits[0].snippet.contains("[heavy]"), "{}", hits[0].snippet);
        assert_eq!(
            search(&conn, "morning", 10).unwrap().len(),
            1,
            "names are indexed"
        );
        let days = search(&conn, "throat", 10).unwrap();
        assert_eq!(
            (days[0].kind.as_str(), days[0].title.as_str()),
            ("day", "Day note · sick")
        );

        upsert_day_note(
            &conn,
            1,
            &DayNote {
                text: String::new(),
                tags: vec![],
                ..note
            },
        )
        .unwrap();
        assert!(day_notes(&conn, 1, None, None).unwrap().is_empty());
        assert!(search(&conn, "throat", 10).unwrap().is_empty());
        activities::delete(&conn, id).unwrap();
        assert!(search(&conn, "heavy", 10).unwrap().is_empty());
        assert!(search(&conn, "  ", 10).unwrap().is_empty());
    }
}
