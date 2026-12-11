-- Activity keywords (free-form tags) and segment confirmation state
-- (segments imported from GoldenCheetah start unconfirmed until the user
-- reviews their inferred sport).
ALTER TABLE activity ADD COLUMN keywords_json TEXT NOT NULL DEFAULT '[]';
ALTER TABLE segment ADD COLUMN confirmed INTEGER NOT NULL DEFAULT 1;
