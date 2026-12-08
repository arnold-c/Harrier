CREATE TABLE athlete (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  sex TEXT,
  birth_year INTEGER,
  default_weight_kg REAL,
  units_pref TEXT NOT NULL DEFAULT 'metric'
);

INSERT INTO athlete (id, name) VALUES (1, 'Me');

CREATE TABLE activity (
  id INTEGER PRIMARY KEY AUTOINCREMENT, -- never reuse ids the UI may hold
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  start_utc INTEGER NOT NULL,          -- unix seconds
  tz_offset_s INTEGER NOT NULL DEFAULT 0,
  local_date TEXT NOT NULL,            -- YYYY-MM-DD in the activity's zone
  sport TEXT NOT NULL,
  sub_sport TEXT,
  name TEXT NOT NULL,
  duration_s REAL NOT NULL,
  moving_s REAL NOT NULL,
  distance_m REAL,
  ascent_m REAL,
  device TEXT,
  format TEXT NOT NULL,
  file_hash TEXT,
  source_path TEXT,
  rpe REAL,
  notes_md TEXT NOT NULL DEFAULT '',
  manual INTEGER NOT NULL DEFAULT 0,
  is_test INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX activity_athlete_start ON activity (athlete_id, start_utc);
CREATE INDEX activity_athlete_date ON activity (athlete_id, local_date);
CREATE UNIQUE INDEX activity_file_hash ON activity (athlete_id, file_hash)
  WHERE file_hash IS NOT NULL;

CREATE TABLE stream (
  activity_id INTEGER NOT NULL REFERENCES activity(id) ON DELETE CASCADE,
  channel TEXT NOT NULL,
  sample_hz REAL NOT NULL DEFAULT 1,
  codec TEXT NOT NULL,
  data BLOB NOT NULL,
  PRIMARY KEY (activity_id, channel)
);

CREATE TABLE lap (
  activity_id INTEGER NOT NULL REFERENCES activity(id) ON DELETE CASCADE,
  idx INTEGER NOT NULL,
  start_s REAL NOT NULL,
  end_s REAL NOT NULL,
  trigger TEXT,
  PRIMARY KEY (activity_id, idx)
);
