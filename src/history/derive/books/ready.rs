//! From a complete copy to one that counts, a transaction at a time.
use super::{
    change::{difference, remix},
    *,
};
use std::time::{Duration, Instant};

/// How long one transaction takes, except for a very long session.
const STEP: Duration = Duration::from_millis(30);

/// Works on copies that do not count yet, for about this long. True while there is more to do.
pub(crate) fn advance(db: &Connection, limit: Duration) -> Result<bool> {
    let begun = Instant::now();
    while waiting(db)? {
        let tx = db.unchecked_transaction()?;
        step(&tx, Instant::now() + limit.min(STEP))?;
        tx.commit()?;
        if begun.elapsed() >= limit {
            return waiting(db);
        }
    }
    Ok(false)
}

pub(crate) fn settle(db: &Connection) -> Result<()> {
    while advance(db, Duration::MAX)? {}
    Ok(())
}

fn step(db: &Connection, until: Instant) -> Result<()> {
    if !present(db)? || !db.table_exists(None, "unread")? {
        db.execute_batch(include_str!("schema.sql"))?;
        db.execute("INSERT OR IGNORE INTO derived VALUES(0,?,0,0,0)", [READY])?;
        // Copies had sums of their own here, which nothing reads.
        db.execute_batch("DROP TABLE IF EXISTS follow_block")?;
    }
    let outdated: Option<i64> = db
        .prepare_cached("SELECT book FROM derived WHERE book>0 AND rule<>? LIMIT 1")?
        .query_row([RULE], |r| r.get(0))
        .optional()?;
    if let Some(book) = outdated {
        return forget(db, book);
    }
    let Some(next) = coming(db)? else {
        return begin(db);
    };
    let mut tools = Tools::new(db)?;
    if queued(&mut tools, &next, until)? {
        return Ok(());
    }
    match next.state {
        INDEXING => merge_keys(db, &next),
        MATCHING => find_shared(db, &next),
        _ => mix(&mut tools, &next, until),
    }
}

fn begin(db: &Connection) -> Result<()> {
    let book: i64 = db.query_row(
        "SELECT id FROM book WHERE role=2 AND id NOT IN (SELECT book FROM derived)
         ORDER BY id LIMIT 1",
        [],
        |r| r.get(0),
    )?;
    db.execute(
        "INSERT INTO derived VALUES(?,?,0,?,0)",
        [book, INDEXING, RULE],
    )?;
    unread::others(db, book)?;
    let mut dims = Dims::new();
    let mut last = (0, String::new());
    let mut query = db.prepare("SELECT key FROM record WHERE book=? AND kind=1 ORDER BY key")?;
    let mut rows = query.query([book])?;
    while let Some(row) = rows.next()? {
        let key = row.get_ref(0)?.as_blob()?;
        let Ok((app, thread, ..)) = events::parse_key(key) else {
            unread::set(db, book, Kind::Events as i64, key, true)?;
            continue;
        };
        if App::from_number(app).is_none() {
            unread::set(db, book, Kind::Events as i64, key, true)?;
            continue;
        }
        if (last.0, last.1.as_str()) != (app, thread) {
            last = (app, thread.to_owned());
            enqueue(db, book, number(db, &mut dims, app, thread)?)?;
        }
    }
    Ok(())
}

/// Derives the listed sessions of a copy by themselves. False when none was left.
fn queued(tools: &mut Tools, next: &Coming, until: Instant) -> Result<bool> {
    let (db, book) = (tools.db, next.book);
    let mut select =
        db.prepare_cached("SELECT session FROM deriving WHERE book=? ORDER BY session LIMIT 1")?;
    let mut list =
        || -> Result<Option<u32>> { Ok(select.query_row([book], |r| r.get(0)).optional()?) };
    let Some(mut session) = list()? else {
        return Ok(false);
    };
    if next.state == INDEXING && next.cursor > 0 {
        // A page came between two groups of keys, and the finished ones can miss some of it.
        db.execute(
            "DELETE FROM book_key WHERE id BETWEEN ? AND ?",
            keys::rows(book)?,
        )?;
        move_to(db, book, INDEXING, 0)?;
    }
    let owners = read_runs(db)?;
    let all = index(db, &owners, Some(next))?;
    loop {
        let mut ids = Ids::new();
        let found = replica::load(tools, book, session, &mut ids)?;
        found.save(tools)?;
        let keys = found.keys();
        let id = run_id(book, session);
        let before: Option<Vec<u8>> = db
            .prepare_cached("SELECT data FROM key_run WHERE id=?")?
            .query_row([id], |r| r.get(0))
            .optional()?;
        if keys.is_empty() {
            db.prepare_cached("DELETE FROM key_run WHERE id=?")?
                .execute([id])?;
        } else {
            db.prepare_cached("INSERT OR REPLACE INTO key_run VALUES(?,?)")?
                .execute(params![id, keys::pack(&keys)])?;
        }
        // A session of two books has one address for both, so only one can be in `block`.
        let settled = found.settled(tools)?;
        if settled && all.parts(session)?.len() < 2 {
            found.store(tools, &ids)?;
        } else {
            replica::remove(db, book, session)?;
        }
        if !settled {
            db.prepare_cached("INSERT OR IGNORE INTO mixing VALUES(?,NULL,NULL)")?
                .execute([session])?;
        }
        if next.state != INDEXING {
            let before = keys::unpack(&before.unwrap_or_default())?;
            let (removed, added) = difference(before, keys);
            let pairs = |keys: &[u64]| keys.iter().map(|&key| (key, session)).collect::<Vec<_>>();
            keys::change(db, book, &pairs(&removed), &pairs(&added))?;
            let changed = [&removed[..], &added[..]].concat();
            remix(tools, &all, &[session], changed)?;
        }
        db.prepare_cached("DELETE FROM deriving WHERE book=? AND session=?")?
            .execute(params![book, session])?;
        if Instant::now() >= until {
            return Ok(true);
        }
        match list()? {
            Some(later) => session = later,
            None => return Ok(true),
        }
    }
}

/// Writes one group of the key index, so only that part of all keys is sorted in memory.
fn merge_keys(db: &Connection, next: &Coming) -> Result<()> {
    let mut pairs = Vec::<Pair>::new();
    let mut query = db.prepare_cached("SELECT id,data FROM key_run WHERE id>=? AND id<?")?;
    let mut rows = query.query([run_id(next.book, 0), run_id(next.book + 1, 0)])?;
    while let Some(row) = rows.next()? {
        let session = (row.get::<_, i64>(0)? - run_id(next.book, 0)) as u32;
        let keys = keys::unpack(row.get_ref(1)?.as_blob()?)?.into_iter();
        let here = keys.filter(|&key| keys::group(key) == next.cursor);
        pairs.extend(here.map(|key| (key, session)));
    }
    pairs.sort_unstable();
    keys::append(db, next.book, next.cursor, &pairs)?;
    if next.cursor + 1 < keys::GROUPS {
        return move_to(db, next.book, INDEXING, next.cursor + 1);
    }
    move_to(db, next.book, MATCHING, 0)
}

fn find_shared(db: &Connection, next: &Coming) -> Result<()> {
    let pairs = keys::each(db, next.book, next.cursor)?;
    let mut unique: Vec<u64> = pairs.iter().map(|pair| pair.0).collect();
    unique.dedup();
    let owners = read_runs(db)?;
    let others = index(db, &owners, None)?;
    let mut shared = BTreeSet::new();
    let mut sessions = BTreeSet::new();
    for holder in others.holders(&unique)? {
        shared.insert(holder.key);
        sessions.insert(holder.session);
    }
    for same in pairs.chunk_by(|a, b| a.0 == b.0) {
        if same.len() > 1 || shared.contains(&same[0].0) {
            sessions.extend(same.iter().map(|pair| pair.1));
        }
    }
    drop(others);
    if next.cursor + 1 < keys::GROUPS {
        move_to(db, next.book, MATCHING, next.cursor + 1)?;
    } else {
        let mut query = db.prepare(
            "SELECT p.session FROM part p WHERE p.book=?1 AND (
               EXISTS(SELECT 1 FROM session s WHERE s.id=p.session AND s.next>0)
               OR EXISTS(SELECT 1 FROM block b WHERE b.session=p.session AND b.book=1)
               OR EXISTS(SELECT 1 FROM part o WHERE o.session=p.session AND o.book NOT IN(1,?1)))",
        )?;
        for session in query.query_map([next.book], |r| r.get(0))? {
            sessions.insert(session?);
        }
        move_to(db, next.book, MIXING, 0)?;
    }
    for session in sessions {
        db.prepare_cached("INSERT OR IGNORE INTO mixing VALUES(?,NULL,NULL)")?
            .execute([session])?;
    }
    Ok(())
}

/// Assembles sessions for the time when the copy counts, and lets it count after the last one.
fn mix(tools: &mut Tools, next: &Coming, until: Instant) -> Result<()> {
    let db = tools.db;
    let owners = read_runs(db)?;
    let all = index(db, &owners, Some(next))?;
    let mut select = db.prepare_cached("SELECT session FROM mixing WHERE stamp IS NULL LIMIT 1")?;
    let mut some = false;
    while let Some(session) = select.query_row([], |r| r.get::<_, u32>(0)).optional()? {
        some = true;
        if let Some(found) = mixed::assemble(tools, &all, session)? {
            let stamp = tick(db)?;
            found.save(tools, stamp)?;
            db.prepare_cached("UPDATE mixing SET stamp=?,books=? WHERE session=?")?
                .execute(params![stamp, found.books(), session])?;
        } else {
            db.prepare_cached("DELETE FROM mixing WHERE session=?")?
                .execute([session])?;
            if all.parts(session)?.iter().any(|part| part.0 == next.book) {
                let mut ids = Ids::new();
                replica::load(tools, next.book, session, &mut ids)?.store(tools, &ids)?;
            }
        }
        if Instant::now() >= until {
            return Ok(());
        }
    }
    if some { Ok(()) } else { count(db, &all, next) }
}

/// The one step that a report can see.
fn count(db: &Connection, all: &Index, next: &Coming) -> Result<()> {
    let sessions = db
        .prepare("SELECT session,stamp FROM mixing")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<Vec<(u32, i64)>>>()?;
    let mut days = BTreeSet::new();
    for (session, stamp) in sessions {
        days.extend(mixed::days(db, stamp)?.into_keys());
        days.extend(plain_days(db, session)?);
        if let Some(old) = assembled(db, session)? {
            days.extend(mixed::days(db, old)?.into_keys());
            mixed::remove(db, old)?;
        }
        for &(book, _) in all.books.iter().filter(|book| book.0 != 1) {
            replica::remove(db, book, session)?;
        }
    }
    db.execute_batch(
        "INSERT OR REPLACE INTO mixed SELECT session,stamp,books FROM mixing;
         DELETE FROM mixing;",
    )?;
    bump(db, 0, days)?;
    let own: Vec<u32> = db
        .prepare("SELECT DISTINCT day FROM block WHERE book=?")?
        .query_map([next.book], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    move_to(db, next.book, READY, tick(db)?)?;
    bump(db, next.book, own)?;
    db.execute(
        "DELETE FROM key_run WHERE id>=? AND id<?",
        [run_id(next.book, 0), run_id(next.book + 1, 0)],
    )?;
    Ok(())
}
