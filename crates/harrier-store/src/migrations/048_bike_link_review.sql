-- Asking first on the bike maintenance link (docs/adr/0002-bike-maintenance-link.md):
-- an activity waits for review as a conflict, or as bike maintenance's
-- proposal while Harrier asks before taking changes; and a bike bike
-- maintenance holds for review (held_bike, NULL for none, once
-- held_known) is not sent again while the activity keeps it.
ALTER TABLE bike_link_conflict ADD COLUMN kind TEXT NOT NULL DEFAULT 'conflict'
  CHECK (kind IN ('conflict', 'proposal'));
ALTER TABLE bike_link_activity ADD COLUMN held_known INTEGER NOT NULL DEFAULT 0;
ALTER TABLE bike_link_activity ADD COLUMN held_bike TEXT;
