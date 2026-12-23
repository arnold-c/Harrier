-- For a merge made automatically on import (stacking a recording of the
-- same session onto a library activity), what was measured and decided.
ALTER TABLE merge_plan ADD COLUMN verdict_json TEXT;
