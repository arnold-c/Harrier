-- What each activity read from a file recorded, as a hash of the activity
-- as read (see harrier_import::recording), so the same session in another
-- file is known: a lifting app's backup repeats its whole history each
-- time. Saved on import with the version of the readers that made it, and
-- worked out again from the original file, when first needed, for
-- activities imported before or by older readers.
CREATE TABLE activity_recording (
  activity_id INTEGER PRIMARY KEY REFERENCES activity(id) ON DELETE CASCADE,
  recording TEXT NOT NULL,
  reader_version INTEGER NOT NULL
);
CREATE INDEX activity_recording_by_hash ON activity_recording (recording);
