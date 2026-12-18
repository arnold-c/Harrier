-- A custom plan template saved over a built-in one names it here, and is
-- listed in its place until deleted.
ALTER TABLE plan_template ADD COLUMN replaces TEXT;
