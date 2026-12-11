-- Track which activity fields the user explicitly edited, so duplicate merges
-- give user edits on an existing activity precedence over an incoming import.
ALTER TABLE activity ADD COLUMN edited_fields_json TEXT NOT NULL DEFAULT '[]';
