-- Activities fetched from an account (`provider`, such as 'garmin'), by
-- the account's own id, so a sync downloads each only once. What became
-- of the file is the auto-import's business: an activity skipped for
-- good or deleted is in the ignore list by its file's hash.
CREATE TABLE remote_activity (
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  provider TEXT NOT NULL,
  remote_id TEXT NOT NULL,
  start_utc INTEGER,
  fetched_at INTEGER NOT NULL,
  PRIMARY KEY (athlete_id, provider, remote_id)
);
