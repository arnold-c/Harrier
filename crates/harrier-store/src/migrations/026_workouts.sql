-- Custom workouts in the library; the built-ins live in code. Archived
-- workouts leave the library but stay readable for planned workouts that
-- link to them.
CREATE TABLE workout (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  sport TEXT NOT NULL,
  version INTEGER NOT NULL DEFAULT 1,
  derived_from TEXT,
  tags_json TEXT NOT NULL DEFAULT '[]',
  workout_json TEXT NOT NULL,
  archived INTEGER NOT NULL DEFAULT 0,
  updated_at INTEGER NOT NULL
);

CREATE INDEX workout_athlete ON workout (athlete_id, archived, sport);
