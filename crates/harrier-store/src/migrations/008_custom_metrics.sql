CREATE TABLE custom_metric (
  key TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  unit TEXT NOT NULL,
  sports_json TEXT NOT NULL DEFAULT '[]',
  script TEXT NOT NULL,
  version INTEGER NOT NULL DEFAULT 1
);
