-- Track whether a CP fit has been explicitly saved (or used to save thresholds/zones)
-- so transient preview fits cached during a dialog session do not clutter "Previous fits".
ALTER TABLE cp_fit ADD COLUMN saved INTEGER NOT NULL DEFAULT 1;
