-- The preceding copy stays readable while an interrupted comparison resumes.
CREATE TABLE IF NOT EXISTS follow_job(
  uid BLOB PRIMARY KEY, original INTEGER NOT NULL, stage INTEGER NOT NULL,
  action BLOB NOT NULL, target BLOB NOT NULL, cursor INTEGER NOT NULL,
  indexed INTEGER NOT NULL, settled INTEGER NOT NULL
) STRICT, WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS follow_need(
  stage INTEGER NOT NULL, kind INTEGER NOT NULL, key BLOB NOT NULL, hash BLOB NOT NULL,
  PRIMARY KEY(stage,kind,key)
) STRICT, WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS follow_recovery(at INTEGER NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS follow_state(
  book INTEGER PRIMARY KEY, remaining INTEGER NOT NULL, compared INTEGER NOT NULL DEFAULT 0
) STRICT;
-- A decision to keep the current row produces no new sequence. Remember the
-- exact version offered so a reconnect can still acknowledge that decision.
CREATE TABLE IF NOT EXISTS follow_seen(
  book INTEGER NOT NULL, hash BLOB NOT NULL, PRIMARY KEY(book,hash)
) STRICT, WITHOUT ROWID;
-- Last comparison with another holder of each replica. `difference` limits
-- mismatch-triggered comparisons to one a day; `forced` lifts that limit once.
CREATE TABLE IF NOT EXISTS follow_compared(
  uid BLOB PRIMARY KEY, difference INTEGER NOT NULL DEFAULT 0, forced INTEGER NOT NULL DEFAULT 0,
  at INTEGER, equal INTEGER, repaired INTEGER, repaired_at INTEGER, cells TEXT
) STRICT, WITHOUT ROWID;
-- Stages whose source changed on the way. They can hold rows that the last
-- source never had, and are then received once more from the start.
CREATE TABLE IF NOT EXISTS follow_moved(stage INTEGER PRIMARY KEY) STRICT;
