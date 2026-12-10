-- Release 5: Adaptive training planner, capacity state-space estimates,
-- epochs, device offsets, ML features/models, session templates, availability,
-- test schedules, goals, plan runs, and forecast-vs-actual predictions.

CREATE TABLE capacity (
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  key TEXT NOT NULL,
  name TEXT NOT NULL,
  sport TEXT NOT NULL,
  unit TEXT NOT NULL,
  model_kind TEXT NOT NULL,
  PRIMARY KEY (athlete_id, key)
);

CREATE TABLE capacity_estimate (
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  capacity TEXT NOT NULL,
  date TEXT NOT NULL,
  state_json TEXT NOT NULL,
  mean REAL NOT NULL,
  sd REAL NOT NULL,
  PRIMARY KEY (athlete_id, capacity, date)
);

CREATE TABLE epoch (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  capacity TEXT NOT NULL,
  start_date TEXT NOT NULL,
  source TEXT NOT NULL,
  probability REAL NOT NULL DEFAULT 1.0,
  status TEXT NOT NULL DEFAULT 'proposed'
);

CREATE INDEX epoch_capacity ON epoch (athlete_id, capacity, start_date);

CREATE TABLE capacity_history (
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  capacity TEXT NOT NULL,
  date TEXT NOT NULL,
  cp REAL NOT NULL,
  w_prime REAL NOT NULL,
  pmax REAL NOT NULL,
  sd_json TEXT NOT NULL,
  epoch_id INTEGER REFERENCES epoch(id) ON DELETE SET NULL,
  fit_run INTEGER NOT NULL DEFAULT 1,
  PRIMARY KEY (athlete_id, capacity, date, fit_run)
);

CREATE TABLE device_offset (
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  device_id TEXT NOT NULL,
  capacity TEXT NOT NULL,
  offset_mean REAL NOT NULL,
  offset_sd REAL NOT NULL,
  PRIMARY KEY (athlete_id, device_id, capacity)
);

CREATE TABLE observation (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  capacity TEXT NOT NULL,
  activity_id INTEGER REFERENCES activity(id) ON DELETE SET NULL,
  date TEXT NOT NULL,
  value REAL NOT NULL,
  kind TEXT NOT NULL,
  rpe REAL,
  rir REAL,
  noise_sd REAL
);

CREATE INDEX observation_capacity_date ON observation (athlete_id, capacity, date);

CREATE TABLE model_params (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  capacity TEXT NOT NULL,
  fitted_at TEXT NOT NULL,
  params_json TEXT NOT NULL,
  log_lik REAL NOT NULL,
  window TEXT NOT NULL DEFAULT '18m'
);

CREATE INDEX model_params_capacity ON model_params (athlete_id, capacity, fitted_at);

CREATE TABLE session_features (
  activity_id INTEGER PRIMARY KEY REFERENCES activity(id) ON DELETE CASCADE,
  features_json TEXT NOT NULL,
  version INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE forecast_model (
  id TEXT NOT NULL,
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  kind TEXT NOT NULL,
  target TEXT NOT NULL,
  version INTEGER NOT NULL DEFAULT 1,
  artifact_path TEXT NOT NULL DEFAULT '',
  backtest_json TEXT NOT NULL DEFAULT '{}',
  stack_weight REAL NOT NULL DEFAULT 0.0,
  PRIMARY KEY (athlete_id, id)
);

CREATE TABLE session_template (
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  id TEXT NOT NULL,
  name TEXT NOT NULL,
  sport TEXT,
  tags_json TEXT NOT NULL,
  length_min INTEGER NOT NULL,
  key INTEGER NOT NULL DEFAULT 0,
  test_of TEXT,
  contents_json TEXT NOT NULL,
  enabled INTEGER NOT NULL DEFAULT 1,
  expected_rpe REAL NOT NULL DEFAULT 5.0,
  intensity_factor REAL NOT NULL DEFAULT 0.70,
  sort_order INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (athlete_id, id)
);

CREATE TABLE availability (
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  weekday INTEGER NOT NULL,
  available INTEGER NOT NULL DEFAULT 1,
  max_minutes INTEGER NOT NULL DEFAULT 90,
  pinned_sport TEXT,
  second_slot INTEGER NOT NULL DEFAULT 0,
  preferred_long_day INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (athlete_id, weekday)
);

CREATE TABLE availability_override (
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  date TEXT NOT NULL,
  available INTEGER NOT NULL DEFAULT 0,
  max_minutes INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (athlete_id, date)
);

CREATE TABLE test_schedule (
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  capacity TEXT NOT NULL,
  spacing_days_min INTEGER NOT NULL DEFAULT 28,
  spacing_days_max INTEGER NOT NULL DEFAULT 42,
  preferred_weekday INTEGER,
  max_sd REAL,
  PRIMARY KEY (athlete_id, capacity)
);

CREATE TABLE goal (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  event_id INTEGER REFERENCES event(id) ON DELETE SET NULL,
  date TEXT,
  capacity TEXT NOT NULL,
  target_value REAL,
  weight REAL NOT NULL DEFAULT 1.0
);

CREATE INDEX goal_athlete ON goal (athlete_id);

CREATE TABLE plan_run (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  solved_at TEXT NOT NULL,
  horizon_start TEXT NOT NULL,
  objective REAL NOT NULL,
  model_version TEXT NOT NULL,
  notes_json TEXT NOT NULL DEFAULT '[]'
);

CREATE INDEX plan_run_athlete ON plan_run (athlete_id, solved_at);

CREATE TABLE plan_day (
  plan_run INTEGER NOT NULL REFERENCES plan_run(id) ON DELETE CASCADE,
  date TEXT NOT NULL,
  template_id TEXT NOT NULL,
  secondary_template_id TEXT,
  predicted_load_json TEXT NOT NULL,
  reasons_json TEXT NOT NULL,
  committed INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (plan_run, date)
);

CREATE TABLE prediction (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  capacity TEXT NOT NULL,
  made_on TEXT NOT NULL,
  for_date TEXT NOT NULL,
  mean REAL NOT NULL,
  sd REAL NOT NULL,
  actual REAL,
  kind TEXT NOT NULL DEFAULT 'exact',
  rpe REAL,
  model_id TEXT NOT NULL DEFAULT 'linear_ff'
);

CREATE INDEX prediction_capacity ON prediction (athlete_id, capacity, for_date);

CREATE TABLE planner_settings (
  athlete_id INTEGER PRIMARY KEY REFERENCES athlete(id) ON DELETE CASCADE,
  horizon_days INTEGER NOT NULL DEFAULT 14,
  min_sessions_per_week INTEGER NOT NULL DEFAULT 4,
  max_sessions_per_week INTEGER NOT NULL DEFAULT 6,
  max_ramp_pct REAL NOT NULL DEFAULT 1.15,
  target_weekly_load REAL NOT NULL DEFAULT 360.0,
  rpe_table TEXT NOT NULL DEFAULT 'tuchscherer_rts',
  tag_levels_json TEXT NOT NULL DEFAULT '{"none":0.0,"low":0.35,"medium":0.7,"high":1.0}',
  solver_mode TEXT NOT NULL DEFAULT 'milp'
);
