-- What a merged activity was built from, so the merge can be undone and
-- built again. merge_plan holds the plan it was built with (saved with
-- its preview). merge_part lists the activities it was merged from, in
-- plan order, while they wait hidden (activity.staged = 4), with the
-- stage each had before.
CREATE TABLE merge_plan (
  activity_id INTEGER PRIMARY KEY REFERENCES activity(id) ON DELETE CASCADE,
  plan_json TEXT NOT NULL
);

CREATE TABLE merge_part (
  activity_id INTEGER NOT NULL REFERENCES activity(id) ON DELETE CASCADE,
  part_id INTEGER NOT NULL REFERENCES activity(id) ON DELETE CASCADE,
  position INTEGER NOT NULL,
  prior_stage INTEGER NOT NULL,
  PRIMARY KEY (activity_id, part_id)
);
CREATE INDEX merge_part_part ON merge_part (part_id);
