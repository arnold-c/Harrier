-- What an ignored file holds, so the list can be searched by date and
-- sport: its first activity's start, sport, name and length as JSON, saved
-- when the file is ignored, or read once from the stored original for
-- files ignored before (activity_read marks those looked at, readable or
-- not).
ALTER TABLE import_ignore ADD COLUMN activity_json TEXT;
ALTER TABLE import_ignore ADD COLUMN activity_read INTEGER NOT NULL DEFAULT 0;
