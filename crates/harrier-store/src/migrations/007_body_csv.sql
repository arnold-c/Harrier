-- Column mappings saved per CSV header layout, so a repeat export from the
-- same scale or app imports in one step.
CREATE TABLE body_csv_mapping (
  signature TEXT PRIMARY KEY,
  mapping_json TEXT NOT NULL,
  updated_at INTEGER NOT NULL
);
