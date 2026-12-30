//! One session of a book of another computer. While no other book has a part in it, it is
//! derived like a session of this computer: linked as a whole, with the local columns of each
//! block beside its record and one row of sums for each day.
use super::{facts::SOUND, *};
use crate::history::store::{Ids, codec::Packer};
use session::Names;

/// What the sessions of one transaction share.
pub(super) struct Tools<'a> {
    pub db: &'a Connection,
    pub names: Names<'a>,
    pub codec: Codec,
    pub packer: Packer,
}
impl<'a> Tools<'a> {
    pub fn new(db: &'a Connection) -> Result<Self> {
        Ok(Self {
            db,
            names: Names::new(db),
            codec: Codec::new()?,
            packer: Packer::new()?,
        })
    }
}

pub(super) struct Block {
    pub id: i64,
    pub life: i64,
    pub number: i64,
    day: u32,
    start: u32,
}
impl Block {
    /// Stands for all records of this computer.
    pub fn own() -> Self {
        Self {
            id: 0,
            life: 0,
            number: 0,
            day: 0,
            start: 0,
        }
    }
    /// A higher one replaces what a lower one says about the same event.
    pub fn version(&self) -> (i64, i64, i64) {
        (self.life, self.number, self.id)
    }
}
pub(super) struct Copy {
    pub fact: Fact,
    pub block: usize,
    /// When its log was created, 0 when nobody knows.
    pub born: u64,
}
pub(super) struct Replica {
    pub book: i64,
    pub session: Session,
    pub blocks: Vec<Block>,
    pub copies: Vec<Copy>,
    /// Some events have another number than in their record, see `Replica::number`.
    pub renumbered: bool,
}

pub(crate) fn span(session: &Session) -> Result<[Vec<u8>; 2]> {
    let first = events::key(session);
    let mut end = first.clone();
    while end.last() == Some(&255) {
        end.pop();
    }
    *end.last_mut().context("Empty session key")? += 1;
    Ok([first, end])
}

pub(super) fn load(tools: &mut Tools, book: i64, session: u32, ids: &mut Ids) -> Result<Replica> {
    let db = tools.db;
    let session = session::header(db, session)?;
    let [first, end] = span(&session)?;
    let mut damaged = Vec::new();
    let mut found = Replica {
        book,
        blocks: Vec::new(),
        copies: Vec::new(),
        session,
        renumbered: false,
    };
    let mut query = db.prepare_cached(
        "SELECT r.id,r.key,r.month,r.life,r.number,r.format,r.hash,r.body,b.uid
         FROM record r JOIN book b ON b.id=r.book
         WHERE r.book=? AND r.kind=1 AND r.key>=? AND r.key<?
         AND r.body IS NOT NULL AND NOT EXISTS(
           SELECT 1 FROM missing m WHERE m.book=r.book AND m.kind=r.kind AND m.key=r.key)
         ORDER BY r.key",
    )?;
    db.prepare_cached("DELETE FROM unread WHERE book=? AND kind=1 AND key>=? AND key<?")?
        .execute(params![book, first, end])?;
    let mut rows = query.query(params![book, first, end])?;
    while let Some(r) = rows.next()? {
        let (id, life, number) = (r.get(0)?, r.get(3)?, r.get(4)?);
        let key = r.get_ref(1)?.as_blob()?;
        let body = r.get_ref(7)?.as_blob()?;
        let row = facts::Row {
            kind: Kind::Events as i64,
            key,
            month: r.get(2)?,
            format: r.get(5)?,
            body: Some(body),
        };
        if row.verify(&r.get(8)?, life, number, r.get(6)?).is_err() {
            damaged.push(id);
            continue;
        }
        let mut read = || {
            ensure!(row.format == 1, "Unknown format");
            let (_, _, day, start) = events::parse_key(key)?;
            let (codec, names) = (&mut tools.codec, &mut tools.names);
            Ok((
                day,
                start,
                codec.decode(body, None, &found.session, day, ids, names)?,
            ))
        };
        let Some((day, start, part)) = books::unread::known(read())? else {
            books::unread::set(db, book, row.kind, key, true)?;
            continue;
        };
        let block = found.blocks.len();
        found.blocks.push(Block {
            id,
            life,
            number,
            day,
            start,
        });
        let copies = part.facts.iter().map(|fact| Copy {
            fact: Fact {
                file: 0,
                ..fact.clone()
            },
            block,
            born: part.born(fact),
        });
        found.copies.extend(copies);
    }
    // The next exchange asks for these again and then derives the session anew.
    for id in damaged {
        db.prepare_cached(
            "INSERT OR IGNORE INTO missing
             SELECT book,kind,key,month,life,number,format,hash FROM record WHERE id=?",
        )?
        .execute([id])?;
    }
    found.number();
    Ok(found)
}

/// Whether an event only repeats what a response of the same turn says, if there is one.
pub(super) fn counter(tools: &mut Tools, fact: &Fact) -> Result<bool> {
    Ok(fact.kind == store::Kind::Usage
        && fact.refs[store::RESPONSE] == 0
        && (tools.names.dims.text(tools.db, fact.evidence)?).starts_with(store::merge::COUNTER))
}

impl Replica {
    /// A book that went on from an older state gave numbers a second time. Until later pages
    /// settle that, an older record of a day can have another event with the number of a newer one.
    fn number(&mut self) {
        let mut order: Vec<usize> = (0..self.copies.len()).collect();
        order.sort_unstable_by_key(|&at| {
            let copy = &self.copies[at];
            (
                std::cmp::Reverse(self.blocks[copy.block].version()),
                copy.fact.seq,
            )
        });
        let mut next = self
            .copies
            .iter()
            .map(|copy| copy.fact.seq + 1)
            .max()
            .unwrap_or(0);
        let mut taken = HashMap::new();
        for at in order {
            let Copy { fact, block, .. } = &mut self.copies[at];
            let place = (self.blocks[*block].day, fact.seq);
            if *taken.entry(place).or_insert(fact.key) != fact.key {
                fact.seq = next;
                next += 1;
                self.renumbered = true;
            }
        }
    }

    /// Whether the session is simply what this book says. An event can be here twice, or a
    /// counter beside its response, while a later page still has to withdraw the older one.
    pub fn settled(&self, tools: &mut Tools) -> Result<bool> {
        if self.renumbered {
            return Ok(false);
        }
        if self.keys().windows(2).any(|pair| pair[0] == pair[1]) {
            return Ok(false);
        }
        if self.session.app != App::Codex {
            return Ok(true);
        }
        let usage = |copy: &&Copy| copy.fact.kind == store::Kind::Usage;
        let answered: HashSet<u32> = (self.copies.iter().filter(usage))
            .filter(|copy| copy.fact.refs[store::RESPONSE] != 0)
            .map(|copy| copy.fact.refs[store::TURN])
            .collect();
        for Copy { fact, .. } in self.copies.iter().filter(usage) {
            if answered.contains(&fact.refs[store::TURN]) && counter(tools, fact)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub fn keys(&self) -> Vec<u64> {
        let mut keys: Vec<u64> = self.copies.iter().map(|copy| copy.fact.key).collect();
        keys.sort_unstable();
        keys
    }

    /// Whatever does not depend on another book: when the session was, what it is called and
    /// when it had each profile first.
    pub fn save(&self, tools: &mut Tools) -> Result<()> {
        let (db, book, id) = (tools.db, self.book, self.session.id);
        let last = (self.copies.iter()).max_by_key(|copy| (copy.fact.time, copy.fact.seq));
        let Some(last) = last else {
            for table in ["part", "about"] {
                db.prepare_cached(&format!("DELETE FROM {table} WHERE book=? AND session=?"))?
                    .execute([book, id.into()])?;
            }
            return self.firsts(db);
        };
        let first = self.copies.iter().map(|copy| copy.fact.time).min();
        db.prepare_cached("INSERT OR REPLACE INTO part VALUES(?,?,?,?,?)")?
            .execute(params![
                id,
                book,
                first,
                last.fact.time,
                link::outcome(&last.fact)
            ])?;
        self.describe(tools)?;
        self.firsts(db)
    }

    fn describe(&self, tools: &mut Tools) -> Result<()> {
        let db = tools.db;
        let body: Option<Vec<u8>> = db
            .prepare_cached(&format!(
                "SELECT r.body FROM record r JOIN book b ON b.id=r.book
                 WHERE r.book=? AND r.kind=2 AND r.format=1 AND r.key=? AND {SOUND}"
            ))?
            .query_row(params![self.book, events::key(&self.session)], |r| r.get(0))
            .optional()?
            .flatten();
        let fields = match session::Metadata::read(body.as_deref()) {
            Ok(fields) => fields,
            Err(_) => session::Metadata::read(None)?,
        };
        let parent = tools.names.dims.name(db, &fields.parent)?;
        let next = self.copies.iter().map(|copy| copy.fact.seq + 1).max();
        db.prepare_cached("INSERT OR REPLACE INTO about VALUES(?,?,?,?,?,?,?,?)")?
            .execute(params![
                self.book,
                self.session.id,
                next,
                parent,
                fields.title,
                fields.branch,
                fields.folder,
                fields.size
            ])?;
        Ok(())
    }

    fn firsts(&self, db: &Connection) -> Result<()> {
        let mut now = BTreeMap::<u32, i64>::new();
        for Copy { fact, .. } in &self.copies {
            let time = now.entry(fact.own).or_insert(fact.time);
            *time = fact.time.min(*time);
        }
        let known = db
            .prepare_cached("SELECT profile,time FROM seen WHERE book=? AND session=?")?
            .query_map([self.book, self.session.id.into()], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
            .collect::<rusqlite::Result<BTreeMap<u32, i64>>>()?;
        let profiles: BTreeSet<u32> = known.keys().chain(now.keys()).copied().collect();
        for profile in profiles {
            let time = now.get(&profile);
            if time == known.get(&profile) {
                continue;
            }
            if let Some(time) = time {
                db.prepare_cached("INSERT OR REPLACE INTO seen VALUES(?,?,?,?)")?
                    .execute(params![self.book, self.session.id, profile, time])?;
            } else {
                db.prepare_cached("DELETE FROM seen WHERE book=? AND session=? AND profile=?")?
                    .execute(params![self.book, self.session.id, profile])?;
            }
            let first: Option<i64> = db
                .prepare_cached("SELECT min(time) FROM seen WHERE book=? AND profile=?")?
                .query_row(params![self.book, profile], |r| r.get(0))?;
            if let Some(first) = first {
                db.prepare_cached("INSERT OR REPLACE INTO first VALUES(?,?,?)")?
                    .execute(params![profile, self.book, first])?;
            } else {
                db.prepare_cached("DELETE FROM first WHERE profile=? AND book=?")?
                    .execute(params![profile, self.book])?;
            }
        }
        Ok(())
    }

    /// Links the session by itself and stores its blocks and sums. Every event must be there
    /// once. Returns the days whose rows are different now.
    pub fn store(self, tools: &mut Tools, ids: &Ids) -> Result<BTreeSet<u32>> {
        let (db, book, sid) = (tools.db, self.book, self.session.id);
        let mut copies = self.copies;
        copies.sort_unstable_by_key(|copy| (copy.fact.time, copy.fact.seq));
        let blocks: Vec<usize> = copies.iter().map(|copy| copy.block).collect();
        let mut facts: Vec<Fact> = copies.into_iter().map(|copy| copy.fact).collect();
        link::attribute(self.session.app, &mut facts, ids.len(), &mut tools.names)?;

        let mut rows = vec![Vec::new(); self.blocks.len()];
        for (at, block) in blocks.into_iter().enumerate() {
            rows[block].push(at);
        }
        let mut changed = BTreeSet::new();
        let mut old = Stored::read(db, book, sid)?;
        let mut days: BTreeSet<u32> = old.blocks.values().map(|(day, _)| *day).collect();
        for (block, rows) in self.blocks.iter().zip(rows) {
            days.insert(block.day);
            let part: Vec<Fact> = rows.into_iter().map(|at| facts[at].clone()).collect();
            let (Some(first), Some(last)) = (part.first(), part.last()) else {
                continue;
            };
            let data = local_columns(&mut tools.codec, ids, block.day, &part)?;
            let same = old.blocks.remove(&block.id);
            if same == Some((block.day, (block.number, data.clone()))) {
                continue;
            }
            changed.insert(block.day);
            let packed = EventId {
                day: block.day,
                session: sid,
                seq: block.start,
            };
            db.prepare_cached("INSERT OR REPLACE INTO block VALUES(?,?,?,?,?,?,?,?,?,?,?)")?
                .execute(params![
                    block.id,
                    block.number,
                    block.day,
                    sid,
                    book,
                    block.start,
                    first.time,
                    last.time,
                    part.len() as i64,
                    data,
                    packed.pack()?
                ])?;
        }
        for (id, (day, _)) in old.blocks {
            changed.insert(day);
            db.prepare_cached("DELETE FROM block WHERE id=?")?
                .execute([id])?;
        }
        for day in days {
            let range = facts.partition_point(|f| f.time / store::DAY < day.into())
                ..facts.partition_point(|f| f.time / store::DAY <= day.into());
            let id = EventId {
                day,
                session: sid,
                seq: 0,
            };
            if sum(db, book, id, &facts[range])? {
                changed.insert(day);
            }
        }
        Ok(changed)
    }
}

/// The rows that a session has in `block`: day, then number and columns, by record.
struct Stored {
    blocks: HashMap<i64, (u32, (i64, Vec<u8>))>,
}
impl Stored {
    fn read(db: &Connection, book: i64, session: u32) -> Result<Self> {
        let blocks = db
            .prepare_cached("SELECT id,day,number,data FROM block WHERE session=? AND book=?")?
            .query_map(params![session, book], |r| {
                Ok((r.get(0)?, (r.get(1)?, (r.get(2)?, r.get(3)?))))
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Self { blocks })
    }
}

/// Takes the blocks and sums of a session away, because it is stored as a mixed one or gone.
pub(super) fn remove(db: &Connection, book: i64, session: u32) -> Result<BTreeSet<u32>> {
    let days: BTreeSet<u32> = db
        .prepare_cached("DELETE FROM block WHERE session=? AND book=? RETURNING day")?
        .query_map(params![session, book], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for &day in &days {
        let id = EventId {
            day,
            session,
            seq: 0,
        };
        db.prepare_cached("DELETE FROM sum WHERE packed=? AND book=?")?
            .execute(params![id.pack()?, book])?;
    }
    Ok(days)
}
