-- Signature of the metric registry the cached values were computed with;
-- NULL or different means stale.
ALTER TABLE activity ADD COLUMN metrics_sig TEXT;

CREATE TABLE metric_value (
  activity_id INTEGER NOT NULL REFERENCES activity(id) ON DELETE CASCADE,
  metric_key TEXT NOT NULL,
  value REAL NOT NULL,
  metric_version INTEGER NOT NULL,
  PRIMARY KEY (activity_id, metric_key)
);

CREATE INDEX metric_value_key ON metric_value (metric_key);

CREATE TABLE mean_max (
  activity_id INTEGER NOT NULL REFERENCES activity(id) ON DELETE CASCADE,
  channel TEXT NOT NULL,
  codec TEXT NOT NULL,
  data BLOB NOT NULL,
  PRIMARY KEY (activity_id, channel)
);
