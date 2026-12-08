-- Activities can wait outside the library: `staged` is 0 for library
-- activities, 1 for files the auto-import read and the user has not yet
-- accepted, and 2 for a merge being previewed. Staged activities are real
-- rows so every page can show them, but lists, the calendar, search and
-- every aggregate leave them out.
ALTER TABLE activity ADD COLUMN staged INTEGER NOT NULL DEFAULT 0;
CREATE INDEX activity_staged ON activity (athlete_id, staged) WHERE staged != 0;

-- Files the auto-import does not offer again, by the hash of the whole
-- file: skipped for good, merged into another activity, or deleted after
-- import. Importing a file by hand ignores this list.
CREATE TABLE import_ignore (
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  file_hash TEXT NOT NULL,
  path TEXT,
  reason TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  PRIMARY KEY (athlete_id, file_hash)
);
