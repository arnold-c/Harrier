-- The training zone and one-line session plan the user gives an activity,
-- and the places its route passes as a JSON list of names. `places_json` is
-- NULL until the places are looked up, so older activities are filled in
-- by a background job.
ALTER TABLE activity ADD COLUMN workout_zone INTEGER;
ALTER TABLE activity ADD COLUMN workout_code TEXT;
ALTER TABLE activity ADD COLUMN places_json TEXT;
