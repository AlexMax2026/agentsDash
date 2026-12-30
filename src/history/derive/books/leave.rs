use super::{
    change::{Suspects, refresh},
    *,
};

/// A comparison has built the same copy again beside the old one. What both have keeps its
/// derived rows, so the totals of a report do not jump.
pub(crate) fn replace(db: &Connection, old: i64, new: i64) -> Result<()> {
    if !present(db)?
        || !db
            .prepare_cached("SELECT 1 FROM derived WHERE book=? AND state=? AND rule=?")?
            .exists([old, READY, RULE])?
    {
        return Ok(());
    }
    let mut lost = Vec::new();
    let mut found = Vec::new();
    for (from, to, rows) in [(old, new, &mut lost), (new, old, &mut found)] {
        let mut query = db.prepare(
            "SELECT kind,key,CASE WHEN format=1 THEN body END FROM record a
             WHERE book=?1 AND kind IN(1,2) AND NOT EXISTS(SELECT 1 FROM record b
               WHERE b.book=?2 AND b.kind=a.kind AND b.key=a.key AND b.hash=a.hash)",
        )?;
        let different = query.query_map([from, to], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        rows.extend(different.collect::<rusqlite::Result<Vec<(i64, Vec<u8>, Option<Vec<u8>>)>>>()?);
    }
    // Nobody can say what a damaged record had. Then the new copy is derived on its own.
    for (kind, key, _) in &lost {
        if !intact(db, old, *kind, key)? {
            return Ok(());
        }
    }
    let mut changes = Changes::new(db, old)?;
    for (kind, key, body) in &lost {
        changes.replaced(*kind, key, body.as_deref(), None)?;
    }
    for (kind, key, body) in &found {
        changes.replaced(*kind, key, None, body.as_deref())?;
    }
    let mut dims = Dims::new();
    let mut days = BTreeSet::new();
    for (app, thread) in changes.sessions.keys() {
        days.extend(replica::remove(
            db,
            old,
            number(db, &mut dims, *app, thread)?,
        )?);
    }

    for group in 0..keys::GROUPS {
        keys::append(db, new, group, &keys::each(db, old, group)?)?;
    }
    db.execute(
        "DELETE FROM book_key WHERE id BETWEEN ? AND ?",
        keys::rows(old)?,
    )?;
    db.execute(
        "UPDATE block SET book=?2,id=(SELECT b.id FROM record a JOIN record b
           ON b.book=?2 AND b.kind=1 AND b.key=a.key WHERE a.id=block.id) WHERE book=?1",
        [old, new],
    )?;
    for (table, column) in [
        ("sum", "book"),
        ("part", "book"),
        ("first", "book"),
        ("about", "book"),
        ("seen", "book"),
        ("unread", "book"),
        ("book_day", "book"),
        ("derived", "book"),
        ("mixed_block", "variant"),
        ("mixed_sum", "variant"),
        ("mixed_session", "owner"),
        ("mixed_session", "variant"),
    ] {
        db.execute(
            &format!("UPDATE {table} SET {column}=?2 WHERE {column}=?1"),
            [old, new],
        )?;
    }
    mixed::rename(db, old, new)?;
    changes.book = new;
    for (kind, key, _) in &lost {
        unread::set(db, new, *kind, key, false)?;
    }
    for (kind, key, body) in &found {
        changes.judge(*kind, key, 1, body.as_deref())?;
    }
    unread::others(db, new)?;
    bump(db, new, days)?;
    unsettle(db)?;
    changes.derive()
}

/// The copy that gets ready has to look at every shared session again.
fn unsettle(db: &Connection) -> Result<()> {
    discard(db, "SELECT stamp FROM mixing WHERE stamp>?", 0)?;
    db.execute("UPDATE mixing SET stamp=NULL,books=NULL", [])?;
    Ok(())
}

/// Takes a copy out of every answer. Its records can be gone by now.
pub(crate) fn forget(db: &Connection, book: i64) -> Result<()> {
    if book < 2 || !present(db)? {
        return Ok(());
    }
    let state: Option<i64> = db
        .query_row("SELECT state FROM derived WHERE book=?", [book], |r| {
            r.get(0)
        })
        .optional()?;
    let Some(state) = state else {
        return Ok(());
    };
    // A copy that is not finished leaves out what this one has as well.
    db.execute(
        "INSERT OR IGNORE INTO deriving
         SELECT p.book,p.session FROM part p JOIN derived d ON d.book=p.book AND d.state<?
         WHERE p.book<>? AND p.session IN (SELECT session FROM part WHERE book=?)",
        [READY, book, book],
    )?;
    let mut shared: BTreeSet<u32> = db
        .prepare("SELECT m.session FROM mixed m JOIN part p ON p.session=m.session AND p.book=?")?
        .query_map([book], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let owners = read_runs(db)?;
    let mut others = index(db, &owners, None)?;
    others.books.retain(|other| other.0 != book);
    if state == READY && !shared.is_empty() && others.books.len() > 1 {
        let mut near = BTreeSet::new();
        for group in 0..keys::GROUPS {
            let pairs = keys::each(db, book, group)?.into_iter();
            let mut keys: Vec<u64> = pairs
                .filter(|pair| shared.contains(&pair.1))
                .map(|pair| pair.0)
                .collect();
            keys.dedup();
            near.extend(others.holders(&keys)?.iter().map(|holder| holder.session));
        }
        shared.extend(near);
    } else if state == READY && others.books.len() == 1 {
        // This computer has every event once, so nothing is mixed any more.
        let mut query = db.prepare("SELECT session FROM mixed")?;
        for session in query.query_map([], |r| r.get(0))? {
            shared.insert(session?);
        }
    }
    if state == READY {
        unsettle(db)?;
    } else {
        discard(db, "SELECT stamp FROM mixing WHERE stamp>?", 0)?;
        db.execute("DELETE FROM mixing", [])?;
    }
    db.execute(
        "DELETE FROM book_key WHERE id BETWEEN ? AND ?",
        keys::rows(book)?,
    )?;
    db.execute(
        "DELETE FROM key_run WHERE id>=? AND id<?",
        [run_id(book, 0), run_id(book + 1, 0)],
    )?;
    for table in [
        "block", "sum", "part", "first", "about", "seen", "unread", "book_day", "deriving",
        "derived",
    ] {
        db.execute(&format!("DELETE FROM {table} WHERE book=?"), [book])?;
    }
    if state == READY {
        let suspects = Suspects {
            all: &others,
            table: "mixed",
            changed: BTreeSet::new(),
            near: shared,
        };
        refresh(&mut Tools::new(db)?, suspects)?;
    }
    Ok(())
}

/// Every copy is derived again. For a rebuild, which replaces the shared tables whole.
pub(in crate::history::derive) fn reset(db: &Connection) -> Result<()> {
    if !present(db)? {
        return Ok(());
    }
    for table in [
        "deriving",
        "key_run",
        "book_key",
        "book_day",
        "about",
        "seen",
        "unread",
        "mixed",
        "mixing",
        "mixed_block",
        "mixed_sum",
        "mixed_session",
    ] {
        db.execute(&format!("DELETE FROM {table}"), [])?;
    }
    db.execute("DELETE FROM derived WHERE book>0", [])?;
    Ok(())
}
