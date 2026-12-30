-- Derived additions from complete books of other computers (`block`, `sum`, `part`, and
-- `first` hold them by `book`). A file without another computer never gets these tables.
-- Nothing here is needed to recover a book.
CREATE TABLE IF NOT EXISTS derived(
  -- `cursor` is what comes next in this state. A finished book has the number at which it began to
  -- count there. Row 0 is for all books: its cursor gives every change and assembly its number.
  book INTEGER PRIMARY KEY, state INTEGER NOT NULL, cursor INTEGER NOT NULL,
  rule INTEGER NOT NULL, revision INTEGER NOT NULL
) STRICT;
CREATE TABLE IF NOT EXISTS deriving(
  book INTEGER NOT NULL, session INTEGER NOT NULL, PRIMARY KEY(book,session)
) STRICT, WITHOUT ROWID;
-- Sorted keys of one session until the index of its book is complete.
CREATE TABLE IF NOT EXISTS key_run(id INTEGER PRIMARY KEY, data BLOB NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS book_key(id INTEGER PRIMARY KEY, data BLOB NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS book_day(
  book INTEGER NOT NULL, day INTEGER NOT NULL, revision INTEGER NOT NULL, PRIMARY KEY(book,day)
) STRICT, WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS about(
  book INTEGER NOT NULL, session INTEGER NOT NULL, next INTEGER NOT NULL, parent INTEGER NOT NULL,
  title TEXT, branch TEXT, folder TEXT, size INTEGER, PRIMARY KEY(book,session)
) STRICT, WITHOUT ROWID;
-- `first` by session, so a withdrawn event can raise it again.
CREATE TABLE IF NOT EXISTS seen(
  book INTEGER NOT NULL, session INTEGER NOT NULL, profile INTEGER NOT NULL, time INTEGER NOT NULL,
  PRIMARY KEY(book,session,profile)
) STRICT, WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS seen_profile ON seen(book,profile,time);
-- Records that this version stores and passes on, but cannot read.
CREATE TABLE IF NOT EXISTS unread(
  book INTEGER NOT NULL, kind INTEGER NOT NULL, key BLOB NOT NULL, PRIMARY KEY(book,kind,key)
) STRICT, WITHOUT ROWID;
-- Sessions with events of several books, or with a copy of an event elsewhere.
-- `books` are those with events of the session, in the order of their identifiers.
CREATE TABLE IF NOT EXISTS mixed(
  session INTEGER PRIMARY KEY, stamp INTEGER NOT NULL, books BLOB NOT NULL
) STRICT;
-- The same for the book that starts to count next.
CREATE TABLE IF NOT EXISTS mixing(session INTEGER PRIMARY KEY, stamp INTEGER, books BLOB) STRICT;
-- `variant` 0 has the events of all books, linked over all of them. Any other one is a book and
-- has the events that count for it, linked by themselves. A block never holds two books.
CREATE TABLE IF NOT EXISTS mixed_block(
  number INTEGER PRIMARY KEY, stamp INTEGER NOT NULL, variant INTEGER NOT NULL, id INTEGER NOT NULL,
  t0 INTEGER NOT NULL, t1 INTEGER NOT NULL, n INTEGER NOT NULL, core BLOB NOT NULL, refs BLOB NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS mixed_block_id ON mixed_block(variant,id);
CREATE INDEX IF NOT EXISTS mixed_block_stamp ON mixed_block(stamp);
CREATE TABLE IF NOT EXISTS mixed_sum(
  number INTEGER PRIMARY KEY, stamp INTEGER NOT NULL, variant INTEGER NOT NULL, id INTEGER NOT NULL,
  data BLOB NOT NULL, tiers BLOB NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS mixed_sum_id ON mixed_sum(variant,id);
CREATE INDEX IF NOT EXISTS mixed_sum_stamp ON mixed_sum(stamp);
CREATE TABLE IF NOT EXISTS mixed_session(
  stamp INTEGER NOT NULL, variant INTEGER NOT NULL, owner INTEGER NOT NULL, first INTEGER NOT NULL,
  last INTEGER NOT NULL, outcome INTEGER NOT NULL, next INTEGER NOT NULL, PRIMARY KEY(stamp,variant)
) STRICT, WITHOUT ROWID;
DROP VIEW IF EXISTS key;
CREATE VIEW key AS SELECT 1 AS book,first,data FROM identity
  UNION ALL SELECT id>>56,id&72057594037927935,data FROM book_key;
