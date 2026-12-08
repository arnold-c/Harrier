CREATE TABLE activity_bounds (
  activity_id INTEGER PRIMARY KEY REFERENCES activity(id) ON DELETE CASCADE,
  min_lat REAL NOT NULL,
  min_lon REAL NOT NULL,
  max_lat REAL NOT NULL,
  max_lon REAL NOT NULL
);

CREATE TABLE segment (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  sport TEXT NOT NULL,
  geometry_json TEXT NOT NULL,   -- polyline, gates, bounds
  length_m REAL NOT NULL,
  gain_m REAL NOT NULL,
  created_at INTEGER NOT NULL
);

CREATE TABLE segment_effort (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  segment_id INTEGER NOT NULL REFERENCES segment(id) ON DELETE CASCADE,
  activity_id INTEGER NOT NULL REFERENCES activity(id) ON DELETE CASCADE,
  start_s REAL NOT NULL,
  end_s REAL NOT NULL,
  elapsed_s REAL NOT NULL,
  avg_speed REAL,
  avg_power REAL,
  avg_hr REAL,
  vam REAL
);

CREATE INDEX segment_effort_segment ON segment_effort (segment_id, elapsed_s);
CREATE INDEX segment_effort_activity ON segment_effort (activity_id);
