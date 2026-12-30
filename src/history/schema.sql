CREATE TABLE book(
  id INTEGER PRIMARY KEY,
  uid BLOB NOT NULL,
  role INTEGER NOT NULL,
  life INTEGER NOT NULL,
  head INTEGER NOT NULL,
  safe INTEGER NOT NULL,
  owner BLOB,
  hint BLOB
) STRICT;
CREATE UNIQUE INDEX book_uid ON book(uid, role) WHERE role < 5;
CREATE TABLE record(
  id INTEGER PRIMARY KEY,
  book INTEGER NOT NULL,
  kind INTEGER NOT NULL,
  key BLOB NOT NULL,
  month INTEGER NOT NULL,
  life INTEGER NOT NULL,
  number INTEGER NOT NULL,
  format INTEGER NOT NULL,
  hash BLOB NOT NULL,
  body BLOB,
  UNIQUE(book, kind, key)
) STRICT;
CREATE INDEX record_number ON record(book, number);
CREATE TABLE start(book INTEGER, number INTEGER, life INTEGER, mark BLOB, PRIMARY KEY(book, number)) STRICT, WITHOUT ROWID;
CREATE TABLE settled(book INTEGER, mark BLOB, upto INTEGER, PRIMARY KEY(book, mark)) STRICT, WITHOUT ROWID;
CREATE TABLE proof(book INTEGER, kind INTEGER, month INTEGER, rows INTEGER, sum BLOB,
  PRIMARY KEY(book, kind, month)) STRICT, WITHOUT ROWID;
CREATE TABLE missing(book INTEGER, kind INTEGER, key BLOB, month INTEGER, life INTEGER, number INTEGER,
  format INTEGER, hash BLOB, PRIMARY KEY(book, kind, key)) STRICT, WITHOUT ROWID;
CREATE TABLE coverage(book INTEGER, source TEXT, number INTEGER, format INTEGER, body BLOB,
  PRIMARY KEY(book, source)) STRICT, WITHOUT ROWID;
CREATE TABLE file(id INTEGER PRIMARY KEY,app,dir,name,size,stamp,offset,guard,parser,bad,flags,cursor,born,reason,converted INTEGER DEFAULT 0,reader INTEGER NOT NULL DEFAULT 7);
CREATE INDEX file_codex ON file(stamp) WHERE app=1;
CREATE VIEW log AS SELECT id,app,dir,name,size,stamp,offset,guard,reader,bad,flags,born,reason,cursor,converted FROM file;
CREATE TABLE place(id INTEGER PRIMARY KEY, data);
CREATE TABLE counter(thread TEXT PRIMARY KEY, state, own, unlogged, last);
CREATE TABLE name(id INTEGER PRIMARY KEY, text UNIQUE);
CREATE TABLE profile(id INTEGER PRIMARY KEY, app, project, model, effort, requested, returned, observed, version, provider, fingerprint, window,first,UNIQUE(project,model,app,effort,requested,returned,observed,version,provider,fingerprint,window));
CREATE TABLE first(profile, book, time, PRIMARY KEY(profile,book)) WITHOUT ROWID;
CREATE TABLE session(id INTEGER PRIMARY KEY, app,thread,parent,title,branch,folder,size,first,last,outcome,next INTEGER NOT NULL DEFAULT 0,UNIQUE(app,thread));
CREATE TABLE part(session,book,first,last,outcome,PRIMARY KEY(session,book)) WITHOUT ROWID;
CREATE TABLE block(id INTEGER PRIMARY KEY, number,day,session,book,start,t0,t1,n,data,packed INTEGER UNIQUE NOT NULL);
CREATE INDEX block_day ON block(day);
CREATE INDEX block_session ON block(session,day);
CREATE TABLE sum(day,session,book,data,tiers,packed INTEGER PRIMARY KEY);
CREATE TABLE identity(first INTEGER PRIMARY KEY, data BLOB NOT NULL) STRICT;
CREATE VIEW key AS SELECT 1 AS book,first,data FROM identity;
CREATE TABLE unitemized(book,run,model,input,output,read,write,write_1h,searches,PRIMARY KEY(book,run,model)) WITHOUT ROWID;
CREATE TABLE usual(book PRIMARY KEY,time,data);
CREATE TABLE day(day INTEGER PRIMARY KEY,revision INTEGER NOT NULL,book INTEGER NOT NULL DEFAULT 1);
CREATE TABLE meta(key TEXT PRIMARY KEY,value ANY) STRICT;
CREATE TABLE removals(at INTEGER NOT NULL, event BLOB NOT NULL, PRIMARY KEY(at,event)) WITHOUT ROWID;
CREATE TABLE pending(id INTEGER PRIMARY KEY, book INTEGER NOT NULL, session INTEGER NOT NULL, day INTEGER NOT NULL, start INTEGER NOT NULL, time INTEGER NOT NULL, payload BLOB NOT NULL, hash BLOB NOT NULL) STRICT;
CREATE INDEX pending_by_book ON pending(book, session,id);
CREATE TABLE run_key(id INTEGER PRIMARY KEY,data BLOB NOT NULL);

CREATE TABLE log_context(id INTEGER PRIMARY KEY, data BLOB NOT NULL);
CREATE TABLE source_state(name TEXT PRIMARY KEY, data BLOB NOT NULL) WITHOUT ROWID;
CREATE TABLE file_meta(id INTEGER PRIMARY KEY, title,branch,folder);
