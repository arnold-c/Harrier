-- Where each part of a group lies in the group's combined activity, so its
-- pages can show the parts beside the parts' own laps, which the combined
-- activity keeps as its laps. Groups built before this are built again.
CREATE TABLE activity_part (
  activity_id INTEGER NOT NULL REFERENCES activity(id) ON DELETE CASCADE,
  idx INTEGER NOT NULL,
  start_s REAL NOT NULL,
  end_s REAL NOT NULL,
  name TEXT NOT NULL,
  role TEXT NOT NULL,
  part_activity_id INTEGER REFERENCES activity(id) ON DELETE SET NULL,
  sport TEXT,
  PRIMARY KEY (activity_id, idx)
);
