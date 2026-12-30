use super::*;
use crate::history::History;
use store::{identity, meta};

pub(crate) fn begin_keys(db: &Connection) -> Result<()> {
    db.execute_batch("CREATE TEMP TABLE rebuilding_keys(event INTEGER PRIMARY KEY, session INTEGER NOT NULL) STRICT;")?;
    Ok(())
}
pub(crate) fn keys(db: &Connection, view: &View) -> Result<()> {
    let mut stmt = db.prepare_cached("INSERT INTO rebuilding_keys VALUES(?,?)")?;
    for f in view.facts() {
        stmt.execute(params![f.key as i64, view.session.id])?;
    }
    Ok(())
}
pub(crate) fn end_keys(db: &Connection) -> Result<usize> {
    let mut count = 0;
    let mut page = Vec::with_capacity(8192);
    {
        let mut q = db.prepare("SELECT event,session FROM rebuilding_keys ORDER BY event")?;
        let mut rows = q.query([])?;
        while let Some(r) = rows.next()? {
            page.push((r.get::<_, i64>(0)? as u64, r.get(1)?));
            count += 1;
            if page.len() == 8192 {
                identity::insert(db, &page)?;
                page.clear();
            }
        }
    }
    identity::insert(db, &page)?;
    db.execute_batch("DROP TABLE rebuilding_keys")?;
    meta::set_int(db, "events", count as i64)?;
    Ok(count)
}
impl History {
    /// SQLite readers keep their original schema and pages until the final commit.
    /// A cancelled rebuild rolls back the replacement tables and their indexes together.
    /// Copies of other computers follow in small steps, as after their first exchange.
    pub fn rebuild(&mut self) -> Result<usize> {
        self.fold_all()?;
        let tx = self.db.transaction()?;
        let n = build(&tx)?;
        tx.commit()?;
        books::settle(&self.db)?;
        Ok(n)
    }
}
/// Whether this computer ever had events of a session. Others can have it alone.
fn recorded(db: &Connection, session: &Session) -> Result<bool> {
    let [first, end] = replica::span(session)?;
    Ok(db
        .prepare_cached("SELECT 1 FROM record WHERE book=1 AND kind=1 AND key>=? AND key<?")?
        .exists([first, end])?)
}
pub(crate) fn build(tx: &Connection) -> Result<usize> {
    facts::verify(tx)?;
    books::reset(tx)?;
    tx.execute_batch(
        "DROP INDEX block_day; DROP INDEX block_session;
            ALTER TABLE block RENAME TO old_block;
            ALTER TABLE sum RENAME TO old_sum;
            ALTER TABLE first RENAME TO old_first;
            ALTER TABLE part RENAME TO old_part;
            DELETE FROM identity; DELETE FROM day; UPDATE profile SET first=NULL;",
    )?;
    for statement in include_str!("../schema.sql").split(';') {
        let sql = statement.trim();
        if [
            "CREATE TABLE block(",
            "CREATE INDEX block_",
            "CREATE TABLE sum(",
            "CREATE TABLE first(",
            "CREATE TABLE part(",
        ]
        .iter()
        .any(|p| sql.starts_with(p))
        {
            tx.execute_batch(sql)?;
        }
    }
    identity::start(tx)?;
    begin_keys(tx)?;
    let mut codec = Codec::new()?;
    let mut sessions = tx.prepare("SELECT id FROM session ORDER BY app,thread")?;
    let mut rows = sessions.query([])?;
    while let Some(row) = rows.next()? {
        let s = session::header(tx, row.get(0)?)?;
        if s.next == 0 && !recorded(tx, &s)? {
            continue;
        }
        let mut loaded = session::load(tx, s, &mut codec)?;
        let next = loaded
            .view
            .facts()
            .iter()
            .map(|f| f.seq + 1)
            .max()
            .unwrap_or(0);
        tx.execute(
            "UPDATE session SET next=max(next,?) WHERE id=?",
            params![next, loaded.view.session.id],
        )?;
        keys(tx, &loaded.view)?;
        persist(tx, &mut codec, &mut loaded, false)?;
    }
    drop(rows);
    drop(sessions);
    let n = end_keys(tx)?;
    tx.execute_batch("UPDATE meta SET value=value+1 WHERE key='revision';
            INSERT INTO day(day,revision) SELECT DISTINCT day,(SELECT value FROM meta WHERE key='revision') FROM block;
            DROP TABLE old_block;DROP TABLE old_sum;DROP TABLE old_first;DROP TABLE old_part;")?;
    Ok(n)
}
