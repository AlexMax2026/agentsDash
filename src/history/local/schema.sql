-- This database never travels with a history page or backup.
CREATE TABLE setting(key TEXT PRIMARY KEY, value BLOB NOT NULL) STRICT, WITHOUT ROWID;
CREATE TABLE peer(
    id BLOB PRIMARY KEY CHECK(length(id)=16),
    public BLOB NOT NULL UNIQUE CHECK(length(public)=44),
    book BLOB NOT NULL CHECK(length(book)=16),
    name TEXT NOT NULL, system TEXT NOT NULL, addresses TEXT NOT NULL,
    port INTEGER NOT NULL CHECK(port BETWEEN 17460 AND 17475),
    last_address TEXT, caller INTEGER, paired INTEGER NOT NULL, received INTEGER,
    difference INTEGER
) STRICT, WITHOUT ROWID;
CREATE TABLE contact(
    id INTEGER PRIMARY KEY, peer BLOB NOT NULL CHECK(length(peer)=16),
    began INTEGER NOT NULL, ended INTEGER NOT NULL,
    caller INTEGER NOT NULL, address TEXT NOT NULL, rows_in INTEGER NOT NULL,
    rows_out INTEGER NOT NULL, bytes_in INTEGER NOT NULL, bytes_out INTEGER NOT NULL,
    difference INTEGER, result TEXT NOT NULL
) STRICT;
CREATE INDEX recent_contact ON contact(peer,id);
CREATE TABLE unwanted(book BLOB PRIMARY KEY CHECK(length(book)=16)) STRICT, WITHOUT ROWID;

CREATE TABLE job(
    id TEXT PRIMARY KEY, configuration BLOB NOT NULL, sealed_key BLOB, state TEXT NOT NULL,
    expires INTEGER, remaining INTEGER NOT NULL, previous INTEGER, reason TEXT, grader TEXT NOT NULL
) STRICT, WITHOUT ROWID;
CREATE TABLE preview(token BLOB PRIMARY KEY, digest BLOB NOT NULL, expires INTEGER NOT NULL) STRICT, WITHOUT ROWID;
CREATE TABLE answer(evaluation TEXT NOT NULL, question TEXT NOT NULL, brief TEXT, sealed BLOB,
    PRIMARY KEY(evaluation,question)) STRICT, WITHOUT ROWID;
CREATE TABLE asked(provider TEXT PRIMARY KEY, time INTEGER NOT NULL) STRICT, WITHOUT ROWID;
CREATE TABLE resource(key TEXT NOT NULL, time INTEGER NOT NULL, data BLOB NOT NULL,
    PRIMARY KEY(key,time)) STRICT, WITHOUT ROWID;
