CREATE TABLE body_metric (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  local_date TEXT NOT NULL,
  local_time TEXT,
  kind TEXT NOT NULL,
  value REAL NOT NULL,
  unit TEXT NOT NULL,
  source TEXT NOT NULL DEFAULT 'manual',
  UNIQUE (athlete_id, kind, local_date)
);

CREATE TABLE threshold (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  sport TEXT,                 -- NULL applies to every sport
  sub_sport TEXT,
  kind TEXT NOT NULL,
  value REAL NOT NULL,
  valid_from TEXT NOT NULL,
  source TEXT NOT NULL DEFAULT 'manual'
);

CREATE INDEX threshold_lookup ON threshold (athlete_id, kind, valid_from);

CREATE TABLE zone_set (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  sport TEXT,
  sub_sport TEXT,
  kind TEXT NOT NULL,
  anchor TEXT NOT NULL,
  bounds_json TEXT NOT NULL,
  names_json TEXT NOT NULL,
  valid_from TEXT NOT NULL,
  source TEXT NOT NULL DEFAULT 'manual'
);
