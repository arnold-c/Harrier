-- A pool swim's lengths: as read from the file (state 0), as edited and
-- saved (state 1), and the editor's draft (state 2), each with the pool's
-- length. Speed, distance and stroke rate come from the lengths in effect.
CREATE TABLE pool_swim (
  activity_id INTEGER NOT NULL REFERENCES activity(id) ON DELETE CASCADE,
  state INTEGER NOT NULL,
  pool_m REAL,
  lengths_json TEXT NOT NULL,
  PRIMARY KEY (activity_id, state)
);
