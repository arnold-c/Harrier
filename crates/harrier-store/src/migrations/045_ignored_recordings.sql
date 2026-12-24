-- Sessions whose activities went in the ignore list (skipped for good,
-- merged and deleted, or deleted), by what they recorded, so a file
-- repeating one, such as a later backup of a lifting app, leaves it alone
-- too. They go with their file's entry when it is allowed again.
CREATE TABLE ignored_recording (
  athlete_id INTEGER NOT NULL,
  recording TEXT NOT NULL,
  file_hash TEXT NOT NULL,
  PRIMARY KEY (athlete_id, recording),
  FOREIGN KEY (athlete_id, file_hash)
    REFERENCES import_ignore (athlete_id, file_hash) ON DELETE CASCADE
);
