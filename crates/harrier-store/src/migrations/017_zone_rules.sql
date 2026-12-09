-- Zone bounds become rules: each percentage of the old anchor becomes
-- {"percent": p, "of": anchor}, and the anchor column goes.
UPDATE zone_set SET bounds_json = (
  SELECT json_group_array(json_object('percent', value, 'of', zone_set.anchor))
  FROM json_each(zone_set.bounds_json)
);
ALTER TABLE zone_set DROP COLUMN anchor;
