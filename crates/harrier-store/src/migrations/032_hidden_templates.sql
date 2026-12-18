-- Built-in plan templates the athlete deleted: left out of the template
-- list until restored. Plans made from them keep their own copies.
CREATE TABLE plan_template_hidden (
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  template_id TEXT NOT NULL,
  PRIMARY KEY (athlete_id, template_id)
);
