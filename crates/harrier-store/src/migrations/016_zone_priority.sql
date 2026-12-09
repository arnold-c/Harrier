-- The athlete's zone priorities, as JSON: [{sport, sub_sport, kinds}].
ALTER TABLE athlete ADD COLUMN zone_priority_json TEXT NOT NULL DEFAULT '[]';
