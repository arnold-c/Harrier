-- Where an observation came from: '' for those entered or derived as
-- before, 'planned:<id>' for a planned workout's target met or missed.
-- A planned workout's observations are replaced whenever it is matched
-- again.
ALTER TABLE observation ADD COLUMN source TEXT NOT NULL DEFAULT '';

CREATE INDEX observation_source ON observation (athlete_id, source);
CREATE INDEX planned_workout_activity ON planned_workout (activity_id);
