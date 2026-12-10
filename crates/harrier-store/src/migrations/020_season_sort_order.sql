-- Explicit display order for seasons, blocks and phases so users can rearrange
-- their hierarchy without being locked to chronological insertion order.
ALTER TABLE season ADD COLUMN sort_order INTEGER NOT NULL DEFAULT 0;
