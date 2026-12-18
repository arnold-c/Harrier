-- Activities done as one session in parts, such as a triathlon's legs and
-- transitions. Each recorded part stays an activity of its own; a group
-- lists its parts in order, times parts with no recording, and keeps a
-- combined activity built from the parts for its own page. The combined
-- activity waits outside the library (staged = 3), so nothing counts twice.
CREATE TABLE activity_group (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  kind TEXT NOT NULL,
  notes_md TEXT NOT NULL DEFAULT '',
  combined_id INTEGER REFERENCES activity(id) ON DELETE SET NULL
);

-- `role` is 'leg' or 'transition'. A part is a recorded activity, or takes
-- `duration_s` with no recording. An activity is part of one group at most.
CREATE TABLE activity_group_member (
  group_id INTEGER NOT NULL REFERENCES activity_group(id) ON DELETE CASCADE,
  position INTEGER NOT NULL,
  role TEXT NOT NULL,
  label TEXT,
  activity_id INTEGER REFERENCES activity(id) ON DELETE CASCADE,
  duration_s REAL,
  PRIMARY KEY (group_id, position),
  CHECK (activity_id IS NOT NULL OR duration_s IS NOT NULL)
);

CREATE UNIQUE INDEX activity_group_member_activity ON activity_group_member (activity_id)
  WHERE activity_id IS NOT NULL;

-- A race done in parts links to its group, as a single race links to its
-- activity.
ALTER TABLE event ADD COLUMN group_id INTEGER REFERENCES activity_group(id) ON DELETE SET NULL;
