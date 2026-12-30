//! Derived rows that were damaged are rebuilt from records: one session at a
//! time, and for key indexes across all sessions, only the unreadable parts.
use super::{replica::Tools, *};
use crate::history::store::{identity, meta};
use rusqlite::types::ValueRef;

pub(crate) type Owners = BTreeMap<u64, Option<u32>>;

/// The day that stands for the rows of a session that belong to no day.
const WHOLE: u32 = u32::MAX;

/// A digest of everything that a session has in the derived tables, by book and day. Book 0 has
/// the mixed rows.
fn rows(db: &Connection, session: u32) -> Result<BTreeMap<(i64, u32), blake3::Hash>> {
    let mut found = BTreeMap::<(i64, u32), blake3::Hasher>::new();
    let mut add = |sql: &str, value: i64| -> Result<()> {
        let mut query = db.prepare_cached(sql)?;
        let columns = query.column_count();
        let mut rows = query.query([value])?;
        while let Some(row) = rows.next()? {
            let hash = found.entry((row.get(0)?, row.get(1)?)).or_default();
            hash.update(sql.as_bytes());
            for column in 2..columns {
                match row.get_ref(column)? {
                    ValueRef::Integer(n) => hash.update(&n.to_le_bytes()),
                    ValueRef::Text(data) | ValueRef::Blob(data) => {
                        hash.update(&(data.len() as u64).to_le_bytes()).update(data)
                    }
                    ValueRef::Null | ValueRef::Real(_) => hash.update(b"-"),
                };
            }
        }
        Ok(())
    };
    let id = i64::from(session);
    let whole = WHOLE;
    add(
        "SELECT book,day,id,number,start,t0,t1,n,data,packed FROM block WHERE session=? ORDER BY id",
        id,
    )?;
    add(
        &format!("SELECT book,{whole},first,last,outcome FROM part WHERE session=? ORDER BY book"),
        id,
    )?;
    let days = db
        .prepare_cached("SELECT DISTINCT day FROM block WHERE session=?")?
        .query_map([id], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<i64>>>()?;
    for day in days {
        add(
            "SELECT book,packed>>47,day,session,data,tiers FROM sum WHERE packed=?",
            sum_id(day, session)?,
        )?;
    }
    if db.table_exists(None, "mixed")? {
        let stamp = "stamp=(SELECT stamp FROM mixed WHERE session=?) ORDER BY id,variant";
        for columns in [
            "t0,t1,n,core,refs FROM mixed_block",
            "data,tiers FROM mixed_sum",
        ] {
            add(
                &format!("SELECT 0,id>>47,id,variant,{columns} WHERE {stamp}"),
                id,
            )?;
        }
        add(
            &format!(
                "SELECT 0,{whole},variant,owner,first,last,outcome,next FROM mixed_session
                 WHERE stamp=(SELECT stamp FROM mixed WHERE session=?) ORDER BY variant"
            ),
            id,
        )?;
    }
    let found = found.into_iter();
    Ok(found.map(|(at, hash)| (at, hash.finalize())).collect())
}
/// Where the sums of a day are. Also for a damaged day, which has none.
fn sum_id(day: i64, session: u32) -> Result<i64> {
    EventId {
        day: day.clamp(0, 65535) as u32,
        session,
        seq: 0,
    }
    .pack()
}

pub(crate) struct Fresh {
    pub changed: bool,
    /// The events of this computer. None when it never had the session.
    pub own: Option<View>,
}

/// Derives a session anew for every book that has it. The caller has set damaged records aside.
/// See `session::settle` for `elsewhere`. With `told`, a page may have shown it without the damaged
/// row, so its days count as changed even when equal rows are there again.
pub(crate) fn session(
    db: &Connection,
    owners: &Owners,
    codec: &mut Codec,
    id: u32,
    elsewhere: &HashSet<u64>,
    told: bool,
) -> Result<Fresh> {
    let before = rows(db, id)?;
    let own = own(db, codec, id, elsewhere)?;
    books::again(db, owners, id)?;
    let after = rows(db, id)?;

    let mut days = BTreeMap::<i64, BTreeSet<u32>>::new();
    for at in before.keys().chain(after.keys()) {
        if told || before.get(at) != after.get(at) {
            days.entry(at.0).or_default().insert(at.1);
        }
    }
    let changed = !days.is_empty();
    for (book, mut days) in days {
        if days.remove(&WHOLE) {
            let all = before.keys().chain(after.keys());
            days.extend(
                all.filter(|at| at.0 == book && at.1 != WHOLE)
                    .map(|at| at.1),
            );
        }
        if book == 1 {
            bump(db, days)?;
        } else {
            books::bump(db, book, days)?;
        }
    }
    Ok(Fresh { changed, own })
}

pub(crate) fn bump(db: &Connection, days: BTreeSet<u32>) -> Result<()> {
    let revision = meta::int(db, "revision")?.unwrap_or(0) + 1;
    meta::set_int(db, "revision", revision)?;
    for day in days {
        db.prepare_cached("INSERT OR REPLACE INTO day(day,revision) VALUES(?,?)")?
            .execute(params![day, revision])?;
    }
    Ok(())
}

fn held(db: &Connection, session: &Session) -> Result<bool> {
    let [first, end] = replica::span(session)?;
    Ok(db
        .prepare_cached(
            "SELECT 1 FROM record WHERE book=1 AND kind=1 AND key>=?1 AND key<?2
             UNION ALL SELECT 1 FROM pending WHERE book=1 AND session=?3
             UNION ALL SELECT 1 FROM block WHERE book=1 AND session=?3 LIMIT 1",
        )?
        .exists(params![first, end, session.id])?)
}

fn own(
    db: &Connection,
    codec: &mut Codec,
    id: u32,
    elsewhere: &HashSet<u64>,
) -> Result<Option<View>> {
    let header = session::header(db, id)?;
    if !held(db, &header)? {
        return Ok(None);
    }
    let (first, last, outcome) = (header.first, header.last, header.outcome);
    let days = db
        .prepare_cached("DELETE FROM block WHERE session=? AND book=1 RETURNING day")?
        .query_map([id], |r| r.get(0))?
        .collect::<rusqlite::Result<BTreeSet<i64>>>()?;
    for day in days {
        db.prepare_cached("DELETE FROM sum WHERE packed=? AND book=1")?
            .execute([sum_id(day, id)?])?;
    }
    let mut loaded = session::settle(db, header, codec, elsewhere)?;
    persist(db, codec, &mut loaded, false)?;
    db.prepare_cached("DELETE FROM pending WHERE book=1 AND session=?")?
        .execute([id])?;
    folded_to(db)?;
    let view = loaded.view;
    if view.facts().is_empty() {
        // Its damaged records still say when it was.
        db.prepare_cached("DELETE FROM part WHERE session=? AND book=1")?
            .execute([id])?;
        db.prepare_cached("UPDATE session SET first=?,last=?,outcome=? WHERE id=?")?
            .execute(params![first, last, outcome, id])?;
    } else {
        db.prepare_cached("UPDATE session SET next=max(next,?) WHERE id=?")?
            .execute([view.session.next, id])?;
    }
    Ok(Some(view))
}
pub(crate) fn folded_to(db: &Connection) -> Result<()> {
    db.prepare_cached(
        "UPDATE meta SET value=coalesce((SELECT min(id)-1 FROM pending),
         (SELECT head FROM book WHERE id=1)) WHERE key='folded'",
    )?
    .execute([])?;
    Ok(())
}

/// The parts of the key indexes that cannot be read, each from its first key to the next part.
#[derive(Default)]
pub(crate) struct Gaps(Vec<(i64, [u64; 2])>);
impl Gaps {
    pub fn find(db: &Connection) -> Result<Self> {
        let own = identity::damaged(db)?.into_iter();
        let mut all: Vec<_> = own.map(|range| (1, range)).collect();
        for book in books::indexed(db)? {
            let damaged = keys::damaged(db, book)?.into_iter();
            all.extend(damaged.map(|range| (book, range)));
        }
        Ok(Self(all))
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub fn gather(&self, db: &Connection, codec: &mut Codec, id: u32) -> Result<()> {
        db.execute_batch(
            "CREATE TEMP TABLE IF NOT EXISTS gathered(book,key,session,PRIMARY KEY(book,key,session))
             WITHOUT ROWID",
        )?;
        let books: BTreeSet<i64> = self.0.iter().map(|gap| gap.0).collect();
        for book in books {
            let keys = if book == 1 {
                let header = session::header(db, id)?;
                if !held(db, &header)? {
                    continue;
                }
                let view = session::load(db, header, codec)?.view;
                view.facts().iter().map(|fact| fact.key).collect()
            } else {
                replica::load(&mut Tools::new(db)?, book, id, &mut Ids::new())?.keys()
            };
            for key in keys {
                let inside =
                    |gap: &&(i64, [u64; 2])| gap.0 == book && (gap.1[0]..gap.1[1]).contains(&key);
                if self.0.iter().any(|gap| inside(&gap)) {
                    db.prepare_cached("INSERT OR IGNORE INTO gathered VALUES(?,?,?)")?
                        .execute(params![book, key as i64, id])?;
                }
            }
        }
        Ok(())
    }
    pub fn fill(&self, db: &Connection) -> Result<()> {
        for &(book, [first, end]) in &self.0 {
            let pairs = db
                .prepare_cached(
                    "SELECT key,session FROM gathered WHERE book=? AND key>=? AND key<? ORDER BY key,session",
                )?
                .query_map(params![book, first as i64, end as i64], |r| {
                    Ok((r.get::<_, i64>(0)? as u64, r.get(1)?))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            if book == 1 {
                identity::replace(db, first, &pairs)?;
            } else {
                keys::replace(db, book, first, &pairs)?;
            }
        }
        db.execute_batch("DELETE FROM gathered")?;
        Ok(())
    }
}

/// Earliest events by profile, which only all sessions together can tell.
#[derive(Default)]
pub(crate) struct Firsts(BTreeMap<u32, i64>);
impl Firsts {
    pub fn add(&mut self, view: &View) {
        for fact in view.facts() {
            let first = self.0.entry(fact.own).or_insert(fact.time);
            *first = fact.time.min(*first);
        }
    }
    pub fn check(&self, db: &Connection) -> Result<bool> {
        let mut wrong = db.execute(
            "DELETE FROM sum WHERE NOT EXISTS(SELECT 1 FROM block b
             WHERE b.session=sum.session AND b.day=sum.day AND b.book=sum.book)",
            [],
        )?;
        for (profile, time) in &self.0 {
            wrong += db
                .prepare_cached(
                    "INSERT INTO first VALUES(?,1,?)
                     ON CONFLICT(profile,book) DO UPDATE SET time=excluded.time WHERE time IS NOT excluded.time",
                )?
                .execute(params![profile, time])?;
            wrong += db
                .prepare_cached("UPDATE profile SET first=?2 WHERE id=?1 AND first IS NOT ?2")?
                .execute(params![profile, time])?;
        }
        let gone = db
            .prepare("SELECT profile FROM first WHERE book=1")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<u32>>>()?;
        for profile in gone.iter().filter(|profile| !self.0.contains_key(profile)) {
            wrong += db.execute("DELETE FROM first WHERE profile=? AND book=1", [profile])?;
            db.execute("UPDATE profile SET first=NULL WHERE id=?", [profile])?;
        }
        if db.table_exists(None, "seen")? {
            wrong += db.execute(
                "UPDATE first SET time=(SELECT min(time) FROM seen s WHERE s.book=first.book AND s.profile=first.profile)
                 WHERE book>1 AND time IS NOT (SELECT min(time) FROM seen s WHERE s.book=first.book AND s.profile=first.profile)",
                [],
            )?;
        }
        Ok(wrong > 0)
    }
}
