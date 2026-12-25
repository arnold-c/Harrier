-- Several athletes in one library: when each was last opened, so the app
-- opens on the athlete used most recently.
ALTER TABLE athlete ADD COLUMN last_used_at INTEGER;
