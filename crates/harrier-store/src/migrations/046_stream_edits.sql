-- Samples edited by hand, kept beside the streams as read so those stay
-- as the file gave them. One row per stream and state: saved edits
-- (draft = 0) apply wherever the activity's streams load; a draft
-- (draft = 1) holds the editor's work until it is saved or discarded,
-- and is complete in itself (the saved edits and the new ones). `mask`
-- is 1 where a sample was edited, `data` its value there (NaN: a gap).
CREATE TABLE stream_edit (
  activity_id INTEGER NOT NULL REFERENCES activity(id) ON DELETE CASCADE,
  channel TEXT NOT NULL,
  draft INTEGER NOT NULL,
  codec TEXT NOT NULL,
  data BLOB NOT NULL,
  mask BLOB NOT NULL,
  PRIMARY KEY (activity_id, channel, draft)
);
