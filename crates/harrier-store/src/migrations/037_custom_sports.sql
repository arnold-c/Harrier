-- The user's own sport an activity is, by its key in the sports settings
-- (such as "kayak"); `sport` stays the built-in sport it counts as for
-- metrics, thresholds and zones. NULL for activities of a built-in sport.
ALTER TABLE activity ADD COLUMN custom_sport TEXT;
