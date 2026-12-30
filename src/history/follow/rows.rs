use super::*;

pub(super) const QUERY: &str = "SELECT kind,key,month,life,number,format,hash,body FROM record";
pub(super) fn read(r: &rusqlite::Row<'_>) -> rusqlite::Result<WireRow> {
    let body: Option<Vec<u8>> = r.get(7)?;
    Ok(WireRow {
        kind: r.get(0)?,
        key: r.get(1)?,
        month: r.get(2)?,
        life: r.get(3)?,
        number: r.get(4)?,
        format: r.get(5)?,
        hash: r.get(6)?,
        withdrawn: body.is_none(),
        body,
        bad: false,
        size: None,
    })
}
pub(super) fn lookup(db: &Connection, id: i64, kind: i64, key: &[u8]) -> Result<Option<WireRow>> {
    Ok(db
        .prepare_cached(&format!("{QUERY} WHERE book=? AND kind=? AND key=?"))?
        .query_row(params![id, kind, key], read)
        .optional()?)
}

/// Records damaged rows received from a sender so a good copy can be requested.
pub(super) fn note_bad(db: &Connection, id: i64, rows: &[WireRow]) -> Result<()> {
    for row in rows.iter().filter(|r| r.bad) {
        db.prepare_cached("INSERT OR IGNORE INTO missing VALUES(?,?,?,?,?,?,?,?)")?
            .execute(params![
                id, row.kind, row.key, row.month, row.life, row.number, row.format, row.hash
            ])?;
    }
    Ok(())
}

pub(super) fn missing(db: &Connection, id: i64, kind: i64, key: &[u8]) -> Result<bool> {
    Ok(db
        .prepare_cached("SELECT EXISTS(SELECT 1 FROM missing WHERE book=? AND kind=? AND key=?)")?
        .query_row(params![id, kind, key], |r| r.get(0))?)
}

/// Sums the headers again. True when a stored sum was wrong and is right now.
pub(super) fn reprove(db: &Connection, id: i64) -> Result<bool> {
    let mut sums = std::collections::BTreeMap::<(i64, i64), (i64, u128)>::new();
    let mut q = db.prepare_cached(
        "SELECT kind,month,hash FROM record r WHERE book=?1 AND NOT EXISTS(
           SELECT 1 FROM missing m WHERE m.book=r.book AND m.kind=r.kind AND m.key=r.key)
         UNION ALL SELECT kind,month,hash FROM missing WHERE book=?1",
    )?;
    let mut scan = q.query([id])?;
    while let Some(r) = scan.next()? {
        let sum = sums.entry((r.get(0)?, r.get(1)?)).or_default();
        sum.0 += 1;
        sum.1 = sum.1.wrapping_add(u128::from_le_bytes(r.get(2)?));
    }
    let right: Vec<Cell> = sums
        .into_iter()
        .map(|((kind, month), (rows, sum))| (kind, month, rows, sum.to_le_bytes()))
        .collect();
    if right == proofs(db, id)? {
        return Ok(false);
    }
    db.execute("DELETE FROM proof WHERE book=?", [id])?;
    let mut write = db.prepare_cached("INSERT INTO proof VALUES(?,?,?,?,?)")?;
    for (kind, month, rows, sum) in right {
        write.execute(params![id, kind, month, rows, sum])?;
    }
    Ok(true)
}

pub(super) fn proofs(db: &Connection, id: i64) -> Result<Vec<Cell>> {
    Ok(db
        .prepare_cached("SELECT kind,month,rows,sum FROM proof WHERE book=? ORDER BY kind,month")?
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<rusqlite::Result<_>>()?)
}
pub(super) fn total(db: &Connection, id: i64) -> Result<Id> {
    Ok(proofs(db, id)?
        .into_iter()
        .fold(0u128, |n, c| n.wrapping_add(u128::from_le_bytes(c.3)))
        .to_le_bytes())
}
fn adjust(db: &Connection, id: i64, kind: i64, month: i64, hash: Id, add: bool) -> Result<()> {
    let (rows, old): (i64, Id) = db
        .prepare_cached("SELECT rows,sum FROM proof WHERE book=? AND kind=? AND month=?")?
        .query_row(params![id, kind, month], |r| Ok((r.get(0)?, r.get(1)?)))
        .optional()?
        .unwrap_or_default();
    let (old, digest) = (u128::from_le_bytes(old), u128::from_le_bytes(hash));
    let (rows, sum) = if add {
        (rows + 1, old.wrapping_add(digest))
    } else {
        (rows - 1, old.wrapping_sub(digest))
    };
    ensure!(rows > 0 || (rows == 0 && sum == 0), "Invalid book proof");
    if rows == 0 {
        db.prepare_cached("DELETE FROM proof WHERE book=? AND kind=? AND month=?")?
            .execute(params![id, kind, month])?;
    } else {
        db.prepare_cached("INSERT OR REPLACE INTO proof VALUES(?,?,?,?,?)")?
            .execute(params![id, kind, month, rows, sum.to_le_bytes()])?;
    }
    Ok(())
}

/// A rejected version participates in the proof in place of its last readable predecessor.
pub(super) fn store(
    db: &Connection,
    id: i64,
    uid: &Id,
    r: &WireRow,
    force: bool,
) -> Result<Option<i64>> {
    let old:Option<(i64,i64,i64,Id,bool)>=db.prepare_cached(
        "SELECT month,life,number,hash,1 FROM missing WHERE book=?1 AND kind=?2 AND key=?3
         UNION ALL SELECT month,life,number,hash,0 FROM record WHERE book=?1 AND kind=?2 AND key=?3 LIMIT 1")?
        .query_row(params![id,r.kind,r.key],|row|Ok((row.get(0)?,row.get(1)?,row.get(2)?,row.get(3)?,row.get(4)?))).optional()?;
    let valid = r.valid(uid);
    if let Some((month, life, number, hash, missing)) = old {
        if !force
            && ((life, number) > (r.life, r.number)
                || (life, number) == (r.life, r.number) && !(missing && valid && hash == r.hash))
        {
            return Ok(None);
        }
        if missing && !valid && hash == r.hash {
            return Ok(None);
        }
        adjust(db, id, r.kind, month, hash, false)?;
    }
    adjust(db, id, r.kind, r.month, r.hash, true)?;
    if !valid {
        db.prepare_cached("INSERT OR REPLACE INTO missing VALUES(?,?,?,?,?,?,?,?)")?
            .execute(params![
                id, r.kind, r.key, r.month, r.life, r.number, r.format, r.hash
            ])?;
        return Ok(None);
    }
    db.prepare_cached("DELETE FROM missing WHERE book=? AND kind=? AND key=?")?
        .execute(params![id, r.kind, r.key])?;
    let rowid=db.prepare_cached(
        "INSERT INTO record(book,kind,key,month,life,number,format,hash,body) VALUES(?,?,?,?,?,?,?,?,?)
         ON CONFLICT(book,kind,key) DO UPDATE SET month=excluded.month,life=excluded.life,number=excluded.number,format=excluded.format,hash=excluded.hash,body=excluded.body RETURNING id")?
        .query_row(params![id,r.kind,r.key,r.month,r.life,r.number,r.format,r.hash,r.body],|row|row.get(0))?;
    Ok(Some(rowid))
}

pub(super) fn stamp(db: &Connection, id: i64, p: &Page) -> Result<()> {
    for (number, life, mark) in &p.marks {
        ensure!(
            (1..=p.to).contains(number) && (1..=p.life).contains(life),
            "Mark outside page"
        );
        db.prepare_cached("INSERT OR IGNORE INTO start VALUES(?,?,?,?)")?
            .execute(params![id, number, life, mark])?;
        let existing: Id = db
            .prepare_cached("SELECT mark FROM start WHERE book=? AND number=?")?
            .query_row(params![id, number], |r| r.get(0))?;
        ensure!(&existing == mark, "Conflicting history branch");
    }
    for (mark, upto) in &p.settled {
        db.prepare_cached("INSERT INTO settled VALUES(?,?,?) ON CONFLICT(book,mark) DO UPDATE SET upto=max(upto,excluded.upto)")?.execute(params![id,mark,upto])?;
    }
    Ok(())
}
pub(super) fn finish(db: &Connection, id: i64, p: &mut Page, complete: bool) -> Result<()> {
    p.marks=db.prepare_cached("SELECT number,life,mark FROM start WHERE book=? AND number>? AND number<=? ORDER BY number")?.query_map(params![id,p.from,p.to],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?.collect::<rusqlite::Result<_>>()?;
    p.settled = db
        .prepare_cached("SELECT mark,upto FROM settled WHERE book=? ORDER BY mark")?
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    if complete {
        p.last = true;
        p.total = Some(total(db, id)?);
        p.coverage = coverage::list(db, id, p.to)?;
    }
    Ok(())
}
