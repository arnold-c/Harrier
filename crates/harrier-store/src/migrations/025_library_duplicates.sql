-- Library activities a duplicate scan moved to the review list: each
-- matches another library activity by time but not closely enough to
-- stack onto it, so it waits outside the library until the user accepts
-- it back, merges it or skips it. The review list tags and filters them.
CREATE TABLE library_duplicate (
  activity_id INTEGER PRIMARY KEY REFERENCES activity(id) ON DELETE CASCADE
);
