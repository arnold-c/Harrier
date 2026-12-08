-- Fields kept from a file under its own names (running dynamics, Connect IQ
-- fields) are stream rows named `field:<key>`, with the file's unit.
-- `reader_version` records which version of the importer read an
-- activity's streams, so activities read by an older one are re-read from
-- their original files by a background job.
ALTER TABLE stream ADD COLUMN unit TEXT;
ALTER TABLE activity ADD COLUMN reader_version INTEGER NOT NULL DEFAULT 0;
