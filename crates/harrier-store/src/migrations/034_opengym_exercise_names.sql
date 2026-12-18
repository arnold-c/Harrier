-- openGym's catalogue names for the built-in lifts, as its exports name
-- them, become aliases of those lifts, so its squats count as back squats
-- (and so feed the back-squat strength capacity). Sets already imported
-- under those names move to the built-in lift, and the exercises they
-- made, left with no sets, go.
CREATE TEMP TABLE opengym_alias (key TEXT NOT NULL, alias TEXT NOT NULL, alias_key TEXT NOT NULL);
INSERT INTO opengym_alias (key, alias, alias_key) VALUES
  ('back-squat', 'Barbell Full Squat', 'barbell-full-squat'),
  ('front-squat', 'Barbell Front Squat', 'barbell-front-squat'),
  ('deadlift', 'Barbell Deadlift', 'barbell-deadlift'),
  ('romanian-deadlift', 'Barbell Romanian Deadlift', 'barbell-romanian-deadlift'),
  ('overhead-press', 'Barbell Standing Military Press', 'barbell-standing-military-press'),
  ('barbell-row', 'Barbell Bent Over Row', 'barbell-bent-over-row'),
  ('split-squat', 'Dumbbell Bulgarian Split Squat', 'dumbbell-bulgarian-split-squat');

UPDATE exercise
SET aliases_json = json_insert(aliases_json, '$[#]', (SELECT alias FROM opengym_alias a WHERE a.key = exercise.key))
WHERE key IN (SELECT key FROM opengym_alias);

UPDATE strength_set
SET exercise_id = (
  SELECT e.id FROM exercise e
  JOIN opengym_alias a ON a.key = e.key
  JOIN exercise o ON o.key = a.alias_key
  WHERE o.id = strength_set.exercise_id
)
WHERE exercise_id IN (SELECT o.id FROM exercise o JOIN opengym_alias a ON o.key = a.alias_key);

DELETE FROM exercise
WHERE key IN (SELECT alias_key FROM opengym_alias)
  AND NOT EXISTS (SELECT 1 FROM strength_set s WHERE s.exercise_id = exercise.id);

DROP TABLE opengym_alias;
