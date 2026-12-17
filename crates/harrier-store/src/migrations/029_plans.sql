-- Custom plan templates (built-ins live in code), and plans in use: each
-- keeps its own copy of the template it came from and a link to it.
-- Planned workouts a plan placed carry its id in planned_workout.plan_id.
CREATE TABLE plan_template (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  derived_from TEXT,
  spec_json TEXT NOT NULL,
  archived INTEGER NOT NULL DEFAULT 0,
  updated_at INTEGER NOT NULL
);

CREATE TABLE training_plan (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  template_id TEXT,
  spec_json TEXT NOT NULL,
  start_date TEXT NOT NULL,
  event_id INTEGER REFERENCES event(id) ON DELETE SET NULL,
  created_at INTEGER NOT NULL
);

CREATE INDEX planned_workout_plan ON planned_workout (plan_id);
