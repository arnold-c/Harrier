-- Workouts placed on the calendar. A row follows its library workout
-- (`workout_id`, scaled by `volume_scale` and `intensity_scale`) while
-- `own_json` is NULL, and keeps its own copy once edited for that day.
CREATE TABLE planned_workout (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  date TEXT NOT NULL,
  time TEXT,
  workout_id TEXT,
  workout_version INTEGER,
  own_json TEXT,
  volume_scale REAL NOT NULL DEFAULT 1.0,
  intensity_scale REAL NOT NULL DEFAULT 1.0,
  notes TEXT NOT NULL DEFAULT '',
  status TEXT NOT NULL DEFAULT 'planned',
  activity_id INTEGER REFERENCES activity(id) ON DELETE SET NULL,
  source TEXT NOT NULL DEFAULT 'manual',
  plan_id INTEGER,
  created_at INTEGER NOT NULL
);

CREATE INDEX planned_workout_date ON planned_workout (athlete_id, date);
CREATE INDEX planned_workout_link ON planned_workout (athlete_id, workout_id);
