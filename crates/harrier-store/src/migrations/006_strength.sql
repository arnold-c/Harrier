CREATE TABLE exercise (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  key TEXT NOT NULL UNIQUE,
  name TEXT NOT NULL,
  aliases_json TEXT NOT NULL DEFAULT '[]',
  primary_muscles_json TEXT NOT NULL DEFAULT '[]',
  equipment TEXT
);

INSERT INTO exercise (key, name, aliases_json, primary_muscles_json, equipment) VALUES
  ('back-squat', 'Back squat', '["Squat","Barbell Squat","Back Squat (Barbell)","Squat (Barbell)"]', '["quadriceps","glutes"]', 'barbell'),
  ('front-squat', 'Front squat', '["Front Squat (Barbell)"]', '["quadriceps"]', 'barbell'),
  ('deadlift', 'Deadlift', '["Conventional Deadlift","Deadlift (Barbell)"]', '["hamstrings","glutes","back"]', 'barbell'),
  ('romanian-deadlift', 'Romanian deadlift', '["RDL","Romanian Deadlift (Barbell)"]', '["hamstrings","glutes"]', 'barbell'),
  ('bench-press', 'Bench press', '["Bench","Barbell Bench Press","Bench Press (Barbell)"]', '["chest","triceps"]', 'barbell'),
  ('overhead-press', 'Overhead press', '["OHP","Military Press","Overhead Press (Barbell)","Press"]', '["shoulders","triceps"]', 'barbell'),
  ('barbell-row', 'Barbell row', '["Bent Over Row","Bent Over Row (Barbell)","Pendlay Row"]', '["back","biceps"]', 'barbell'),
  ('pull-up', 'Pull-up', '["Pullup","Pull Up","Chin Up","Chin-up"]', '["back","biceps"]', 'bodyweight'),
  ('hip-thrust', 'Hip thrust', '["Hip Thrust (Barbell)","Barbell Hip Thrust"]', '["glutes"]', 'barbell'),
  ('split-squat', 'Split squat', '["Bulgarian Split Squat","Bulgarian Split Squat (Dumbbell)"]', '["quadriceps","glutes"]', 'dumbbell');

CREATE TABLE strength_set (
  activity_id INTEGER NOT NULL REFERENCES activity(id) ON DELETE CASCADE,
  exercise_id INTEGER NOT NULL REFERENCES exercise(id),
  set_idx INTEGER NOT NULL,
  reps INTEGER,
  load_kg REAL,
  rpe REAL,
  rir REAL,
  warmup INTEGER NOT NULL DEFAULT 0,
  duration_s REAL,
  PRIMARY KEY (activity_id, set_idx)
);

CREATE INDEX strength_set_exercise ON strength_set (exercise_id);
