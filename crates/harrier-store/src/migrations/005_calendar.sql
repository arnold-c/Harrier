CREATE TABLE season (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  name TEXT NOT NULL,
  kind TEXT NOT NULL,
  start_date TEXT NOT NULL,
  end_date TEXT NOT NULL,
  parent_id INTEGER REFERENCES season(id) ON DELETE SET NULL,
  colour TEXT NOT NULL DEFAULT '#4e79a7'
);

CREATE TABLE event (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  date TEXT NOT NULL,
  name TEXT NOT NULL,
  kind TEXT NOT NULL,
  priority TEXT,
  sport TEXT,
  activity_id INTEGER REFERENCES activity(id) ON DELETE SET NULL,
  notes TEXT NOT NULL DEFAULT ''
);

CREATE INDEX event_date ON event (athlete_id, date);

CREATE TABLE day_note (
  athlete_id INTEGER NOT NULL REFERENCES athlete(id) ON DELETE CASCADE,
  date TEXT NOT NULL,
  text TEXT NOT NULL,
  tags_json TEXT NOT NULL DEFAULT '[]',
  PRIMARY KEY (athlete_id, date)
);

-- Full-text search over activity names and notes and day notes. `kind` is
-- 'activity' (ref = activity id) or 'day' (ref = day_note rowid).
CREATE VIRTUAL TABLE search_fts USING fts5(
  kind UNINDEXED, ref UNINDEXED, date UNINDEXED, title, body,
  tokenize = 'porter unicode61'
);

INSERT INTO search_fts (kind, ref, date, title, body)
  SELECT 'activity', id, local_date, name, notes_md FROM activity;

CREATE TRIGGER activity_fts_insert AFTER INSERT ON activity BEGIN
  INSERT INTO search_fts (kind, ref, date, title, body)
  VALUES ('activity', new.id, new.local_date, new.name, new.notes_md);
END;

CREATE TRIGGER activity_fts_update AFTER UPDATE OF name, notes_md, local_date ON activity BEGIN
  DELETE FROM search_fts WHERE kind = 'activity' AND ref = old.id;
  INSERT INTO search_fts (kind, ref, date, title, body)
  VALUES ('activity', new.id, new.local_date, new.name, new.notes_md);
END;

CREATE TRIGGER activity_fts_delete AFTER DELETE ON activity BEGIN
  DELETE FROM search_fts WHERE kind = 'activity' AND ref = old.id;
END;

CREATE TRIGGER day_note_fts_insert AFTER INSERT ON day_note BEGIN
  INSERT INTO search_fts (kind, ref, date, title, body)
  VALUES ('day', new.rowid, new.date, new.tags_json, new.text);
END;

CREATE TRIGGER day_note_fts_update AFTER UPDATE ON day_note BEGIN
  DELETE FROM search_fts WHERE kind = 'day' AND ref = old.rowid;
  INSERT INTO search_fts (kind, ref, date, title, body)
  VALUES ('day', new.rowid, new.date, new.tags_json, new.text);
END;

CREATE TRIGGER day_note_fts_delete AFTER DELETE ON day_note BEGIN
  DELETE FROM search_fts WHERE kind = 'day' AND ref = old.rowid;
END;
