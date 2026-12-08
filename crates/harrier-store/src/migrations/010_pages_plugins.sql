-- Page layouts. Built-in pages are seeded from JSON shipped with the app;
-- editing one stores a user copy with `base_id` set, and deleting that
-- copy resets the page.
CREATE TABLE page (
  id TEXT PRIMARY KEY,
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  tab TEXT NOT NULL,
  name TEXT NOT NULL,
  ord INTEGER NOT NULL DEFAULT 0,
  spec_json TEXT NOT NULL,
  builtin INTEGER NOT NULL DEFAULT 0,
  base_id TEXT,
  schema_version INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE plugin (
  id TEXT PRIMARY KEY,
  version TEXT NOT NULL,
  manifest_json TEXT NOT NULL,
  enabled INTEGER NOT NULL DEFAULT 1,
  path TEXT NOT NULL
);

-- Small app settings: units, week start, map tiles, lifting scale.
CREATE TABLE setting (
  key TEXT PRIMARY KEY,
  value_json TEXT NOT NULL
);
