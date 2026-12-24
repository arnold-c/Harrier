-- Bikes become equipment (docs/adr/0003-equipment.md). Renaming a table
-- also renames it in the foreign keys that name it (activity.bike_id).
ALTER TABLE bike RENAME TO equipment;
ALTER TABLE equipment RENAME COLUMN bike_type TO equipment_type;

ALTER TABLE bike_rule RENAME TO equipment_rule;
ALTER TABLE equipment_rule RENAME COLUMN bike_id TO equipment_id;
DROP INDEX bike_rule_bike;
CREATE INDEX equipment_rule_equipment ON equipment_rule (equipment_id);
