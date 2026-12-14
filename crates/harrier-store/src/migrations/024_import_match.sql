-- Imported files matched to library activities by time and data.
--
-- `match_json` on the ignore list records why a file was left out because
-- it matched a library activity: the differences measured, the tolerances
-- used and what it added, so the user can find it and review it again.
ALTER TABLE import_ignore ADD COLUMN match_json TEXT;

-- The match measured for an activity waiting for review, so the review
-- list opens quickly. Stale once `existing_id` is no longer the activity
-- it matches by time.
CREATE TABLE import_match (
  activity_id INTEGER PRIMARY KEY REFERENCES activity(id) ON DELETE CASCADE,
  existing_id INTEGER NOT NULL,
  match_json TEXT NOT NULL
);
