-- A plan's weeks now run from its start day rather than from the Monday of
-- its start's week. Plans already made move their start to that Monday,
-- so they stay laid out as they were.
UPDATE training_plan SET start_date = date(start_date, '-6 days', 'weekday 1');
