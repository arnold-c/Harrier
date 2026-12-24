-- Pairs of activities the user has decided about, by merging them or
-- keeping them separate (or accepting one offered as a duplicate of the
-- other), so a duplicate scan does not offer them again. The lower id
-- comes first.
CREATE TABLE decided_pair (
  first_id INTEGER NOT NULL REFERENCES activity(id) ON DELETE CASCADE,
  second_id INTEGER NOT NULL REFERENCES activity(id) ON DELETE CASCADE,
  PRIMARY KEY (first_id, second_id),
  CHECK (first_id < second_id)
);
