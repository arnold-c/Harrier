-- Equipment for every sport, several items per activity
-- (docs/adr/0003-equipment.md). An item belongs to a built-in sport and a
-- category (bike, shoes, skis, ...); existing bikes are bikes.
ALTER TABLE equipment ADD COLUMN sport TEXT NOT NULL DEFAULT 'bike';
ALTER TABLE equipment ADD COLUMN category TEXT NOT NULL DEFAULT 'bike';

-- An activity's equipment, one slot per category: the item in it (NULL
-- once cleared, or its item deleted), and when and by what it was set
-- ('user', 'rule' or 'link'), so the link can tell which change is newer.
CREATE TABLE activity_equipment (
  activity_id INTEGER NOT NULL REFERENCES activity(id) ON DELETE CASCADE,
  category TEXT NOT NULL,
  equipment_id INTEGER REFERENCES equipment(id) ON DELETE SET NULL,
  set_at INTEGER,
  set_by TEXT,
  PRIMARY KEY (activity_id, category)
);
CREATE INDEX activity_equipment_item ON activity_equipment (equipment_id);

-- Activities' bikes move into their bike slot. SQLite cannot drop a
-- column a foreign key uses, so activity.bike_id, bike_set_at and
-- bike_set_by stay, cleared and unused.
INSERT INTO activity_equipment (activity_id, category, equipment_id, set_at, set_by)
  SELECT id, 'bike', bike_id, bike_set_at, bike_set_by FROM activity
  WHERE bike_id IS NOT NULL OR bike_set_at IS NOT NULL;
UPDATE activity SET bike_id = NULL, bike_set_at = NULL, bike_set_by = NULL
  WHERE bike_id IS NOT NULL OR bike_set_at IS NOT NULL;
