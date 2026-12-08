CREATE TABLE test_interval (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  activity_id INTEGER NOT NULL REFERENCES activity(id) ON DELETE CASCADE,
  start_s REAL NOT NULL,
  end_s REAL NOT NULL,
  duration_s REAL NOT NULL,
  avg_power REAL,
  avg_speed REAL
);

CREATE INDEX test_interval_activity ON test_interval (activity_id);

CREATE TABLE cp_fit (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  sport TEXT NOT NULL,
  sub_sport TEXT,
  season_id INTEGER,
  date_from TEXT,
  date_to TEXT,
  source_mode TEXT NOT NULL,     -- all or tests
  model TEXT NOT NULL,           -- two_param or three_param
  window_min_s REAL NOT NULL,
  window_max_s REAL NOT NULL,
  cp REAL NOT NULL,
  w_prime REAL NOT NULL,
  pmax REAL,
  r2 REAL NOT NULL,
  see REAL NOT NULL,
  fit_json TEXT NOT NULL,        -- the full CpFit, points included
  created_at INTEGER NOT NULL
);
