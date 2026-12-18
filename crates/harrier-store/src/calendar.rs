//! Seasons, events, day notes and full-text search.

use chrono::NaiveDate;
use harrier_core::activity::local_date;
use harrier_core::calendar::{DayNote, Event, Season};
use harrier_core::{Activity, AthleteId, Sport};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::activities::{self, ActivityFilter};
use crate::{Result, StoreError, groups};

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

/// Searches library activities as the activity list's plain text does (see
/// [`ActivityFilter::text`]), and day notes. The newest come first.
pub fn search(
    conn: &Connection,
    athlete: AthleteId,
    text: &str,
    limit: u32,
) -> Result<Vec<SearchHit>> {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return Ok(Vec::new());
    }
    let filter = ActivityFilter {
        text: Some(text.into()),
        limit: Some(limit),
        ..Default::default()
    };
    let mut hits = activities::list(conn, athlete, &filter)?
        .into_iter()
        .map(|a| activity_hit(conn, a, &words))
        .collect::<Result<Vec<_>>>()?;
    hits.extend(search_day_notes(conn, athlete, text, limit)?);
    hits.sort_by(|a, b| b.date.cmp(&a.date));
    hits.truncate(limit as usize);
    Ok(hits)
}

fn activity_hit(conn: &Connection, a: Activity, words: &[&str]) -> Result<SearchHit> {
    let group = groups::name_of_member(conn, a.id)?;
    Ok(SearchHit {
        kind: "activity".into(),
        activity_id: Some(a.id),
        date: local_date(a.fields.start_utc, a.fields.tz_offset_s),
        snippet: activity_snippet(&a, group, words),
        title: a.fields.name,
    })
}

/// What matched besides the name, then the notes around the first match.
fn activity_snippet(a: &Activity, group: Option<String>, words: &[&str]) -> String {
    let f = &a.fields;
    let matched: Vec<String> = [f.workout_code.clone(), f.sub_sport.clone(), group]
        .into_iter()
        .flatten()
        .chain(f.places.iter().cloned())
        .chain(f.keywords.iter().cloned())
        .filter(|v| words.iter().any(|w| find(v, w).is_some()))
        .collect();
    let notes = excerpt(&f.notes_md, words);
    let notes = (matched.is_empty() || notes.1).then_some(notes.0);
    matched
        .into_iter()
        .chain(notes)
        .filter(|v| !v.is_empty())
        .map(|v| mark(&v, words))
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Where `word` first appears in `text`, ignoring ASCII case as `LIKE` does.
fn find(text: &str, word: &str) -> Option<usize> {
    text.to_ascii_lowercase().find(&word.to_ascii_lowercase())
}

/// A line of `text` around the first word found, and whether one was.
fn excerpt(text: &str, words: &[&str]) -> (String, bool) {
    const BEFORE: usize = 40;
    const LENGTH: usize = 120;
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let at = words.iter().filter_map(|w| find(&text, w)).min();
    let first = at.map_or(0, |i| text[..i].chars().count().saturating_sub(BEFORE));
    let total = text.chars().count();
    let body: String = text.chars().skip(first).take(LENGTH).collect();
    let lead = if first > 0 { "…" } else { "" };
    let tail = if first + LENGTH < total { "…" } else { "" };
    (format!("{lead}{body}{tail}"), at.is_some())
}

/// `text` with each appearance of the words wrapped in `[` `]`.
fn mark(text: &str, words: &[&str]) -> String {
    let lower = text.to_ascii_lowercase();
    let mut hit = vec![false; text.len()];
    for w in words.iter().map(|w| w.to_ascii_lowercase()) {
        for (i, _) in lower.match_indices(&w) {
            hit[i..i + w.len()].fill(true);
        }
    }
    let mut out = String::with_capacity(text.len() + 8);
    let mut open = false;
    for (i, c) in text.char_indices() {
        if hit[i] != open {
            open = hit[i];
            out.push(if open { '[' } else { ']' });
        }
        out.push(c);
    }
    if open {
        out.push(']');
    }
    out
}

/// Day notes of `athlete` whose text or tags hold every word as a prefix.
fn search_day_notes(
    conn: &Connection,
    athlete: AthleteId,
    text: &str,
    limit: u32,
) -> Result<Vec<SearchHit>> {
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
        "SELECT date, title, snippet(search_fts, 4, '[', ']', '…', 12) FROM search_fts
         WHERE search_fts MATCH ?1 AND kind = 'day'
           AND ref IN (SELECT rowid FROM day_note WHERE athlete_id = ?2)
         ORDER BY rank LIMIT ?3",
    )?;
    let rows = stmt.query_map(params![query, athlete, limit], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })?;
    rows.map(|row| {
        let (date, tags, snippet) = row?;
        let tags: Vec<String> = serde_json::from_str(&tags).unwrap_or_default();
        let title = if tags.is_empty() {
            "Day note".into()
        } else {
            format!("Day note · {}", tags.join(", "))
        };
        Ok(SearchHit {
            kind: "day".into(),
            activity_id: None,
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

        let hits = search(&conn, 1, "heav", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].activity_id, Some(id));
        assert_eq!(hits[0].snippet, "Legs felt [heav]y on the climbs");
        assert_eq!(
            search(&conn, 1, "morning", 10).unwrap().len(),
            1,
            "names are searched"
        );
        let days = search(&conn, 1, "throat", 10).unwrap();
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
        assert!(search(&conn, 1, "throat", 10).unwrap().is_empty());
        activities::delete(&conn, id).unwrap();
        assert!(search(&conn, 1, "heavy", 10).unwrap().is_empty());
        assert!(search(&conn, 1, "  ", 10).unwrap().is_empty());
    }

    #[test]
    fn search_matches_what_the_activity_list_does() {
        use harrier_core::{ActivityGroup, GroupMember, MemberRole};
        let conn = crate::open_in_memory().unwrap();
        let start = Utc.with_ymd_and_hms(2025, 2, 3, 7, 0, 0).unwrap();
        let mut a = activities::tests::sample(start, Sport::Bike);
        a.places = vec!["Toronto, Ontario, CA".into()];
        a.workout_code = Some("5x10min Z4".into());
        a.sub_sport = Some("gravel_cycling".into());
        a.notes_md = "Windy along the lake.".into();
        let id = activities::insert(&conn, &a).unwrap();
        let group = ActivityGroup {
            id: None,
            name: "Harbour Brick".into(),
            kind: "brick".into(),
            notes_md: String::new(),
            members: vec![GroupMember::recorded(MemberRole::Leg, id)],
            combined_id: None,
        };
        crate::groups::insert(&conn, 1, &group).unwrap();

        let snippet = |t: &str| -> Vec<String> {
            search(&conn, 1, t, 10)
                .unwrap()
                .into_iter()
                .map(|h| h.snippet)
                .collect()
        };
        assert_eq!(snippet("toronto"), ["[Toronto], Ontario, CA"]);
        assert_eq!(snippet("z4"), ["5x10min [Z4]"]);
        assert_eq!(snippet("gravel"), ["[gravel]_cycling"]);
        assert_eq!(snippet("harbour"), ["[Harbour] Brick"]);
        assert_eq!(
            snippet("brick lake"),
            ["Harbour [Brick] · Windy along the [lake]."],
            "words may match different fields"
        );
        assert!(snippet("toronto easy").is_empty(), "every word must match");
    }

    #[test]
    fn excerpts_long_notes_around_the_match() {
        let notes = format!("{} needle {}", "a".repeat(100), "b".repeat(100));
        let (line, found) = excerpt(&notes, &["needle"]);
        assert!(found);
        assert!(line.starts_with('…') && line.ends_with('…'), "{line}");
        assert!(line.contains("needle"));
        assert_eq!(excerpt("short", &["x"]), ("short".into(), false));
    }
}
