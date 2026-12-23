-- Bikes the rider keeps (Settings → Bikes), named across the bike
-- maintenance link by link_id (docs/adr/0002-bike-maintenance-link.md).
-- Times are unix seconds. A bike from bike maintenance waits for review;
-- link_synced_at is the updated_at last sent to or taken from it.
CREATE TABLE bike (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  link_id TEXT NOT NULL UNIQUE,
  name TEXT NOT NULL,
  bike_type TEXT NOT NULL DEFAULT '',
  purchased_at INTEGER,
  retired_at INTEGER,
  created_at INTEGER NOT NULL,
  updated_at INTEGER NOT NULL,
  review INTEGER NOT NULL DEFAULT 0,
  link_synced_at INTEGER
);

-- A bike claims bike rides recorded by a device or of a sub-sport from
-- valid_from (inclusive) until valid_until (exclusive); NULL leaves a side
-- open.
CREATE TABLE bike_rule (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  bike_id INTEGER NOT NULL REFERENCES bike(id) ON DELETE CASCADE,
  kind TEXT NOT NULL CHECK (kind IN ('device', 'sub_sport')),
  value TEXT NOT NULL,
  valid_from INTEGER,
  valid_until INTEGER,
  created_at INTEGER NOT NULL
);
CREATE INDEX bike_rule_bike ON bike_rule (bike_id);

-- An activity's bike, and when and by what it was set ('user', 'rule' or
-- 'link').
ALTER TABLE activity ADD COLUMN bike_id INTEGER REFERENCES bike(id) ON DELETE SET NULL;
ALTER TABLE activity ADD COLUMN bike_set_at INTEGER;
ALTER TABLE activity ADD COLUMN bike_set_by TEXT;

-- The link's record of an activity: bike maintenance's ID for it, and the
-- bike both apps last agreed on (a link ID, NULL for none, once
-- synced_known).
CREATE TABLE bike_link_activity (
  activity_id INTEGER PRIMARY KEY REFERENCES activity(id) ON DELETE CASCADE,
  peer_id TEXT NOT NULL DEFAULT '',
  synced_known INTEGER NOT NULL DEFAULT 0,
  synced_bike TEXT,
  force_send INTEGER NOT NULL DEFAULT 0,
  unmatched_at INTEGER
);

-- Activities whose bike differs from bike maintenance's, for review.
CREATE TABLE bike_link_conflict (
  activity_id INTEGER PRIMARY KEY REFERENCES activity(id) ON DELETE CASCADE,
  peer_bike TEXT,
  peer_set_at INTEGER NOT NULL,
  peer_set_by TEXT NOT NULL DEFAULT '',
  detected_at INTEGER NOT NULL
);

-- Bikes from bike maintenance dismissed in review, or bikes deleted
-- here, so the link does not bring them back.
CREATE TABLE bike_link_dismissed (
  link_id TEXT PRIMARY KEY,
  dismissed_at INTEGER NOT NULL
);
