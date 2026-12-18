//! Repository for plan templates and plans in use (`029_plans.sql`).

use chrono::{NaiveDate, Utc};
use harrier_core::AthleteId;
use harrier_workout::{PlanSpec, PlanTemplate, plan::TrainingPlan};
use rusqlite::{Connection, OptionalExtension, params};

use crate::{Result, StoreError};

fn parse_date(s: &str) -> Result<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .map_err(|_| StoreError::Invalid(format!("bad date {s}")))
}

type TemplateRow = (i64, Option<String>, Option<String>, String);

const TEMPLATE_COLUMNS: &str = "id, derived_from, replaces, spec_json";

fn template_row(r: &rusqlite::Row) -> rusqlite::Result<TemplateRow> {
    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
}

fn to_template((id, derived_from, replaces, spec): TemplateRow) -> Result<PlanTemplate> {
    Ok(PlanTemplate {
        id: id.to_string(),
        builtin: false,
        derived_from,
        replaces,
        spec: serde_json::from_str(&spec)?,
    })
}

/// Custom templates by name; archived ones left out.
pub fn templates(conn: &Connection, athlete: AthleteId) -> Result<Vec<PlanTemplate>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {TEMPLATE_COLUMNS} FROM plan_template
         WHERE athlete_id = ?1 AND archived = 0 ORDER BY name COLLATE NOCASE"
    ))?;
    let rows = stmt
        .query_map([athlete], template_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter().map(to_template).collect()
}

pub fn template(conn: &Connection, athlete: AthleteId, id: i64) -> Result<Option<PlanTemplate>> {
    conn.query_row(
        &format!("SELECT {TEMPLATE_COLUMNS} FROM plan_template WHERE athlete_id = ?1 AND id = ?2"),
        params![athlete, id],
        template_row,
    )
    .optional()?
    .map(to_template)
    .transpose()
}

/// The custom template saved over built-in `builtin`, if any.
pub fn replacement(conn: &Connection, athlete: AthleteId, builtin: &str) -> Result<Option<i64>> {
    Ok(conn
        .query_row(
            "SELECT id FROM plan_template
             WHERE athlete_id = ?1 AND replaces = ?2 AND archived = 0
             ORDER BY id DESC LIMIT 1",
            params![athlete, builtin],
            |r| r.get(0),
        )
        .optional()?)
}

/// Adds a template, saved over built-in `replaces` when given, or
/// replaces custom template `id`; returns its id.
pub fn save_template(
    conn: &Connection,
    athlete: AthleteId,
    id: Option<i64>,
    derived_from: Option<&str>,
    replaces: Option<&str>,
    spec: &PlanSpec,
) -> Result<i64> {
    let json = serde_json::to_string(spec)?;
    let now = Utc::now().timestamp();
    match id {
        Some(id) => {
            let n = conn.execute(
                "UPDATE plan_template SET name = ?3, spec_json = ?4, archived = 0, updated_at = ?5
                 WHERE athlete_id = ?1 AND id = ?2",
                params![athlete, id, spec.name, json, now],
            )?;
            if n == 0 {
                return Err(StoreError::NotFound(format!("plan template {id}")));
            }
            Ok(id)
        }
        None => {
            conn.execute(
                "INSERT INTO plan_template (athlete_id, name, derived_from, replaces, spec_json, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![athlete, spec.name, derived_from, replaces, json, now],
            )?;
            Ok(conn.last_insert_rowid())
        }
    }
}

/// Built-in templates deleted from the list, by id.
pub fn hidden_templates(conn: &Connection, athlete: AthleteId) -> Result<Vec<String>> {
    let mut stmt = conn.prepare(
        "SELECT template_id FROM plan_template_hidden WHERE athlete_id = ?1 ORDER BY template_id",
    )?;
    let ids = stmt
        .query_map([athlete], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<String>>>()?;
    Ok(ids)
}

/// Leaves built-in template `id` out of the list.
pub fn hide_template(conn: &Connection, athlete: AthleteId, id: &str) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO plan_template_hidden (athlete_id, template_id) VALUES (?1, ?2)",
        params![athlete, id],
    )?;
    Ok(())
}

/// Lists every deleted built-in template again.
pub fn unhide_templates(conn: &Connection, athlete: AthleteId) -> Result<()> {
    conn.execute(
        "DELETE FROM plan_template_hidden WHERE athlete_id = ?1",
        [athlete],
    )?;
    Ok(())
}

pub fn archive_template(conn: &Connection, athlete: AthleteId, id: i64) -> Result<()> {
    conn.execute(
        "UPDATE plan_template SET archived = 1 WHERE athlete_id = ?1 AND id = ?2",
        params![athlete, id],
    )?;
    Ok(())
}

fn plan_row(
    r: &rusqlite::Row,
) -> rusqlite::Result<(i64, String, Option<String>, String, String, Option<i64>)> {
    Ok((
        r.get(0)?,
        r.get(1)?,
        r.get(2)?,
        r.get(3)?,
        r.get(4)?,
        r.get(5)?,
    ))
}

fn to_plan(
    (id, name, template_id, spec, start, event_id): (
        i64,
        String,
        Option<String>,
        String,
        String,
        Option<i64>,
    ),
) -> Result<TrainingPlan> {
    Ok(TrainingPlan {
        id: Some(id),
        name,
        template_id,
        spec: serde_json::from_str(&spec)?,
        start: parse_date(&start)?,
        event_id,
    })
}

/// Plans in use, the latest start first.
pub fn plans(conn: &Connection, athlete: AthleteId) -> Result<Vec<TrainingPlan>> {
    let mut stmt = conn.prepare(
        "SELECT id, name, template_id, spec_json, start_date, event_id FROM training_plan
         WHERE athlete_id = ?1 ORDER BY start_date DESC, id DESC",
    )?;
    let rows = stmt
        .query_map([athlete], plan_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter().map(to_plan).collect()
}

pub fn plan(conn: &Connection, athlete: AthleteId, id: i64) -> Result<Option<TrainingPlan>> {
    conn.query_row(
        "SELECT id, name, template_id, spec_json, start_date, event_id FROM training_plan
         WHERE athlete_id = ?1 AND id = ?2",
        params![athlete, id],
        plan_row,
    )
    .optional()?
    .map(to_plan)
    .transpose()
}

/// Adds or replaces a plan and returns its id.
pub fn save_plan(conn: &Connection, athlete: AthleteId, p: &TrainingPlan) -> Result<i64> {
    let spec = serde_json::to_string(&p.spec)?;
    match p.id {
        Some(id) => {
            let n = conn.execute(
                "UPDATE training_plan SET name = ?3, template_id = ?4, spec_json = ?5, start_date = ?6, event_id = ?7
                 WHERE athlete_id = ?1 AND id = ?2",
                params![athlete, id, p.name, p.template_id, spec, p.start.to_string(), p.event_id],
            )?;
            if n == 0 {
                return Err(StoreError::NotFound(format!("plan {id}")));
            }
            Ok(id)
        }
        None => {
            conn.execute(
                "INSERT INTO training_plan (athlete_id, name, template_id, spec_json, start_date, event_id, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    athlete,
                    p.name,
                    p.template_id,
                    spec,
                    p.start.to_string(),
                    p.event_id,
                    Utc::now().timestamp()
                ],
            )?;
            Ok(conn.last_insert_rowid())
        }
    }
}

/// Deletes a plan; its planned workouts keep their rows without it.
pub fn delete_plan(conn: &Connection, athlete: AthleteId, id: i64) -> Result<()> {
    conn.execute(
        "UPDATE planned_workout SET plan_id = NULL WHERE athlete_id = ?1 AND plan_id = ?2",
        params![athlete, id],
    )?;
    conn.execute(
        "DELETE FROM training_plan WHERE athlete_id = ?1 AND id = ?2",
        params![athlete, id],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use harrier_workout::builtin_template;

    #[test]
    fn stores_templates_and_plans() {
        let conn = crate::open_in_memory().unwrap();
        let t = builtin_template("builtin:run-10k-10").unwrap();
        let id = save_template(&conn, 1, None, Some(&t.id), None, &t.spec).unwrap();
        let saved = template(&conn, 1, id).unwrap().unwrap();
        assert_eq!(saved.spec, t.spec);
        assert_eq!(saved.derived_from.as_deref(), Some("builtin:run-10k-10"));
        assert_eq!(saved.replaces, None);
        assert_eq!(templates(&conn, 1).unwrap().len(), 1);
        assert_eq!(replacement(&conn, 1, &t.id).unwrap(), None);
        let over = save_template(&conn, 1, None, Some(&t.id), Some(&t.id), &t.spec).unwrap();
        assert_eq!(replacement(&conn, 1, &t.id).unwrap(), Some(over));
        assert_eq!(
            template(&conn, 1, over)
                .unwrap()
                .unwrap()
                .replaces
                .as_deref(),
            Some("builtin:run-10k-10")
        );
        archive_template(&conn, 1, id).unwrap();
        archive_template(&conn, 1, over).unwrap();
        assert!(templates(&conn, 1).unwrap().is_empty());
        assert_eq!(replacement(&conn, 1, &t.id).unwrap(), None);

        hide_template(&conn, 1, &t.id).unwrap();
        hide_template(&conn, 1, &t.id).unwrap();
        assert_eq!(hidden_templates(&conn, 1).unwrap(), vec![t.id.clone()]);
        unhide_templates(&conn, 1).unwrap();
        assert!(hidden_templates(&conn, 1).unwrap().is_empty());

        let p = TrainingPlan {
            id: None,
            name: "Spring 10k".into(),
            template_id: Some(t.id.clone()),
            spec: t.spec.clone(),
            start: NaiveDate::from_ymd_opt(2026, 3, 2).unwrap(),
            event_id: None,
        };
        let pid = save_plan(&conn, 1, &p).unwrap();
        let back = plan(&conn, 1, pid).unwrap().unwrap();
        assert_eq!((back.name.as_str(), back.start), ("Spring 10k", p.start));
        assert_eq!(plans(&conn, 1).unwrap().len(), 1);
        delete_plan(&conn, 1, pid).unwrap();
        assert!(plans(&conn, 1).unwrap().is_empty());
    }
}
