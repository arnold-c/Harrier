-- Add explicit sub-sport link and full-route flag to segments, plus permanent
-- route-proposal skip state on activities.

ALTER TABLE segment ADD COLUMN sub_sport TEXT;
ALTER TABLE segment ADD COLUMN is_route INTEGER NOT NULL DEFAULT 0;
ALTER TABLE activity ADD COLUMN route_proposal_skipped INTEGER NOT NULL DEFAULT 0;
