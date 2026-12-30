-- Read caches for the interval between an append and its compaction.
-- The journal owns their lifetime. No value here is used to recover a book.
CREATE TABLE IF NOT EXISTS previewed(
    number INTEGER PRIMARY KEY REFERENCES pending(id) ON DELETE CASCADE, hash BLOB NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS preview_event(
    id INTEGER PRIMARY KEY,t0,t1,n,core BLOB,refs BLOB,
    number INTEGER NOT NULL REFERENCES pending(id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS preview_event_number ON preview_event(number);
CREATE TABLE IF NOT EXISTS preview_sum(
    id INTEGER PRIMARY KEY,data BLOB,
    number INTEGER NOT NULL REFERENCES pending(id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS preview_sum_number ON preview_sum(number);
-- What of this file is being repaired, by session. 0 stands for the indexes of keys, and a
-- negative number for one record. `keys` are the events that only a damaged record had.
CREATE TABLE IF NOT EXISTS mend(
    subject INTEGER PRIMARY KEY, step INTEGER NOT NULL, since INTEGER NOT NULL,
    -- How often within a day, which begins with `first`.
    tries INTEGER NOT NULL, first INTEGER NOT NULL, keys BLOB
) STRICT;
