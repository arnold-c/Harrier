-- Settings of one athlete rather than the library: their watched folders,
-- food tracker, Garmin Connect sync, bike maintenance link and calendar
-- feed. The library's single athlete keeps what was set.
CREATE TABLE athlete_setting (
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  key TEXT NOT NULL,
  value_json TEXT NOT NULL,
  PRIMARY KEY (athlete_id, key)
);

INSERT INTO athlete_setting (athlete_id, key, value_json)
  SELECT (SELECT MIN(id) FROM athlete), key, value_json FROM setting
  WHERE key IN ('auto_import', 'watch_folder', 'food_tracker', 'garmin', 'garmin_state',
                'bike_link', 'bike_link_state', 'calendar_feed')
    AND EXISTS (SELECT 1 FROM athlete);

DELETE FROM setting
  WHERE key IN ('auto_import', 'watch_folder', 'food_tracker', 'garmin', 'garmin_state',
                'bike_link', 'bike_link_state', 'calendar_feed')
    AND EXISTS (SELECT 1 FROM athlete);
