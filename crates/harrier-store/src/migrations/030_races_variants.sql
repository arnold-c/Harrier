-- A taper before an event shortens the work of the planned workouts in
-- the days before it by `taper_scale`, set (not multiplied) each time the
-- taper is applied. Workouts can be variants of another (indoor, outdoor,
-- treadmill): `variant_of` names the workout they vary, `variant` labels
-- them.
ALTER TABLE planned_workout ADD COLUMN taper_scale REAL NOT NULL DEFAULT 1.0;
ALTER TABLE workout ADD COLUMN variant_of TEXT;
ALTER TABLE workout ADD COLUMN variant TEXT;
