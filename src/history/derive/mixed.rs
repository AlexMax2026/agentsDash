//! A session that is not simply what one book says about it.
//!
//! ```text
//! every copy of its events -> one winner each, with the fullest usage
//!                          -> without counters that a response of any book answers
//!                          -> linked over all books, and over each book alone
//!                          -> blocks and sums that never hold two books
//! ```
//!
//! An event number has to stay the same whichever books a page selects. So each book gets an
//! equal share of the numbers of the session, in the order of the identifiers, and an event
//! keeps the number that its own computer gave it within that share. Events are ordered by
//! time and then number.
use super::{
    replica::{self, Block, Copy, Tools},
    *,
};
use crate::{activity::adapters::Usage, history::store::Kind as EventKind};
use std::cmp::Reverse;

type Owners = BTreeMap<u64, Option<u32>>;
/// A complete book: its number here and its identifier.
pub(super) type Book = (i64, [u8; 16]);

/// Numbers of one session in one book.
const NUMBERS: u32 = (EventId::LAST + 1) as u32;

/// The first of the numbers that a book has in a session with `count` books.
fn share(place: usize, count: usize) -> u32 {
    place as u32 * (NUMBERS / count.next_power_of_two() as u32)
}

/// The book of an event of a mixed session and its number there.
pub(crate) fn origin(books: &[u8], seq: u32) -> Result<(i64, u32)> {
    let books = unpack_books(books)?;
    let width = share(1, books.len());
    let book = books.get((seq / width) as usize);
    let book = *book.context("Unknown book of a mixed session")?;
    Ok((book, seq % width))
}
/// Each book of a mixed session with the first of its numbers there.
pub(crate) fn shares(books: &[u8]) -> Result<Vec<(i64, u32)>> {
    let books = unpack_books(books)?;
    let count = books.len();
    let first = |(place, book)| (book, share(place, count));
    Ok(books.into_iter().enumerate().map(first).collect())
}
fn unpack_books(data: &[u8]) -> Result<Vec<i64>> {
    let mut reader = Reader::new(data);
    let mut books = Vec::new();
    while !reader.is_empty() {
        books.push(reader.number().into());
    }
    reader.finish()?;
    ensure!(!books.is_empty(), "A mixed session without a book");
    Ok(books)
}

/// The indexes of the books that count.
pub(super) struct Index<'a> {
    pub db: &'a Connection,
    /// By identifier, this computer included.
    pub books: Vec<Book>,
    /// Keys of this computer that `identity` does not have yet.
    pub owners: &'a Owners,
}

pub(super) struct Holder {
    pub key: u64,
    pub book: i64,
    pub session: u32,
}

impl Index<'_> {
    /// Every session that has one of these keys. They ascend without duplicates.
    pub fn holders(&self, keys: &[u64]) -> Result<Vec<Holder>> {
        let mut found = Vec::new();
        for &(book, _) in &self.books {
            if book != 1 {
                keys::find(self.db, book, keys, |key, session| {
                    found.push(Holder { key, book, session })
                })?;
                continue;
            }
            for (&key, stored) in keys.iter().zip(store::identity::find(self.db, keys)?) {
                let session = self.owners.get(&key).copied().unwrap_or(stored);
                found.extend(session.map(|session| Holder { key, book, session }));
            }
        }
        Ok(found)
    }

    /// The books that have events of a session, by identifier. This computer is one of them until
    /// its last block is folded away, because only one book can have an address in `block`.
    pub fn parts(&self, session: u32) -> Result<Vec<Book>> {
        let mut found = Vec::new();
        for &(book, uid) in &self.books {
            let sql = if book == 1 {
                "SELECT 1 FROM session WHERE id=?2 AND next>0
                 UNION ALL SELECT 1 FROM block WHERE session=?2 AND book=?1"
            } else {
                "SELECT 1 FROM part WHERE session=?2 AND book=?1"
            };
            if self
                .db
                .prepare_cached(sql)?
                .exists(params![book, session])?
            {
                found.push((book, uid));
            }
        }
        Ok(found)
    }
}

/// The same events linked over some of the books.
struct Variant {
    /// 0 for all of them.
    number: i64,
    owner: i64,
    facts: Vec<Fact>,
}

pub(super) struct Mixed {
    session: Session,
    books: Vec<i64>,
    ids: Ids,
    variants: Vec<Variant>,
    /// Other sessions with copies of its events.
    pub neighbors: BTreeSet<u32>,
}

/// One copy of an event of the session, wherever it is.
struct Claim {
    /// Position among the books of the index.
    book: usize,
    session: u32,
    version: (i64, i64, i64),
    rank: (i64, bool, bool, u64),
    usage: Option<Box<Usage>>,
    bytes: Option<i64>,
}

/// None for a session that one book has alone, with every event once.
pub(super) fn assemble(tools: &mut Tools, index: &Index, session: u32) -> Result<Option<Mixed>> {
    let parts = index.parts(session)?;
    let mut ids = Ids::new();
    let mut here = Vec::new();
    for &(book, _) in &parts {
        here.push(copies(tools, book, session, &mut ids)?);
    }
    let settled = match &here[..] {
        [] => true,
        // This computer withdraws a counter in the batch that has the response.
        [part] => part.book == 1 || part.settled(tools)?,
        _ => false,
    };
    let mut keys: Vec<u64> = here.iter().flat_map(|part| part.keys()).collect();
    keys.sort_unstable();
    keys.dedup();
    let holders = index.holders(&keys)?;
    if settled && holders.len() == keys.len() {
        return Ok(None);
    }

    let mut claims = HashMap::<u64, Vec<Claim>>::new();
    let place = |book: i64| index.books.iter().position(|b| b.0 == book).unwrap_or(0);
    for part in &here {
        claim(&mut claims, part, place(part.book), |_| true);
    }
    let mut elsewhere = BTreeMap::<(i64, u32), HashSet<u64>>::new();
    for holder in holders.iter().filter(|holder| holder.session != session) {
        let shared = elsewhere.entry((holder.book, holder.session)).or_default();
        shared.insert(holder.key);
    }
    let neighbors = elsewhere.keys().map(|&(_, session)| session).collect();
    for ((book, other), shared) in elsewhere {
        let part = copies(tools, book, other, &mut Ids::new())?;
        claim(&mut claims, &part, place(book), |key| shared.contains(&key));
    }

    let mut picked = Vec::new();
    let mut answered = HashSet::new();
    for (at, part) in here.into_iter().enumerate() {
        let order = place(part.book);
        for Copy {
            mut fact, block, ..
        } in part.copies
        {
            let claims = &claims[&fact.key];
            // A book has one say about an event: that of its newest record.
            let newest = |book: usize| {
                let own = claims.iter().filter(move |claim| claim.book == book);
                own.max_by_key(|claim| claim.version)
            };
            let said: Vec<&Claim> = (0..index.books.len()).filter_map(newest).collect();
            let first = said.iter().min_by_key(|claim| (claim.rank, claim.book));
            let winner = first.context("An event without a copy")?;
            let version = part.blocks[block].version();
            if (winner.book, winner.session, winner.version) != (order, session, version) {
                continue;
            }
            match fact.kind {
                EventKind::Usage => {
                    let full = |claim: &&&Claim| {
                        let usage = claim.usage.as_deref();
                        let complete = usage.is_some_and(|usage| !usage.unfinished);
                        let total = usage.and_then(|usage| usage.total).unwrap_or(-1);
                        (complete, total, Reverse(claim.book))
                    };
                    let best = said.iter().max_by_key(full);
                    fact.usage = best.and_then(|claim| claim.usage.clone());
                    if fact.refs[store::RESPONSE] != 0 {
                        answered.insert(fact.refs[store::TURN]);
                    }
                }
                EventKind::ToolResult => {
                    fact.bytes = said.iter().filter_map(|claim| claim.bytes).max();
                }
                _ => {}
            }
            picked.push((at, fact));
        }
    }
    let session = session::header(tools.db, session)?;
    if session.app == App::Codex {
        let mut kept = Vec::with_capacity(picked.len());
        for (at, fact) in picked {
            let turn = fact.refs[store::TURN];
            if !answered.contains(&turn) || !replica::counter(tools, &fact)? {
                kept.push((at, fact));
            }
        }
        picked = kept;
    }
    for (at, fact) in &mut picked {
        let room = share(1, parts.len());
        ensure!(fact.seq < room, "A mixed session has too many events");
        fact.seq += share(*at, parts.len());
    }
    picked.sort_unstable_by_key(|(_, fact)| (fact.time, fact.seq));

    let mut variants = Vec::new();
    let alone = parts
        .iter()
        .enumerate()
        .map(|(at, book)| (book.0, Some(at)));
    for (number, only) in [(0, None)].into_iter().chain(alone) {
        let chosen = picked
            .iter()
            .filter(|(at, _)| only.is_none_or(|only| only == *at));
        let (from, mut facts): (Vec<usize>, Vec<Fact>) = chosen.cloned().unzip();
        let Some(&last) = from.last() else {
            continue;
        };
        link::attribute(session.app, &mut facts, ids.len(), &mut tools.names)?;
        variants.push(Variant {
            number,
            owner: parts[last].0,
            facts,
        });
    }
    Ok(Some(Mixed {
        session,
        books: parts.into_iter().map(|part| part.0).collect(),
        ids,
        variants,
        neighbors,
    }))
}

fn claim(
    claims: &mut HashMap<u64, Vec<Claim>>,
    part: &replica::Replica,
    book: usize,
    wanted: impl Fn(u64) -> bool,
) {
    for Copy { fact, block, born } in part.copies.iter().filter(|copy| wanted(copy.fact.key)) {
        let codex = part.session.app == App::Codex;
        claims.entry(fact.key).or_default().push(Claim {
            book,
            session: part.session.id,
            version: part.blocks[*block].version(),
            rank: (
                if codex { fact.time } else { 0 },
                born / 1000 > fact.time as u64,
                *born == 0,
                *born,
            ),
            usage: fact.usage.clone(),
            bytes: fact.bytes,
        });
    }
}

/// What a book says about a session. Of this computer that includes what is still pending.
fn copies(tools: &mut Tools, book: i64, session: u32, ids: &mut Ids) -> Result<replica::Replica> {
    if book != 1 {
        return replica::load(tools, book, session, ids);
    }
    let db = tools.db;
    let header = session::header(db, session)?;
    let (loaded, births) = session::load_with_births(db, header, &mut tools.codec)?;
    let mut copies = Vec::with_capacity(loaded.view.facts().len());
    for fact in loaded.view.facts() {
        let mut fact = fact.clone();
        for id in &mut fact.refs {
            *id = ids.intern(loaded.view.ids.get(*id));
        }
        let born = births.get(&fact.key).copied().unwrap_or(0);
        copies.push(Copy {
            fact,
            block: 0,
            born,
        });
    }
    Ok(replica::Replica {
        book,
        session: loaded.view.session,
        // The reader of the logs gives an event one place, so its version decides nothing.
        blocks: vec![Block::own()],
        copies,
        renumbered: false,
    })
}

impl Mixed {
    pub fn books(&self) -> Vec<u8> {
        let mut data = Vec::new();
        for &book in &self.books {
            store::codec::put(&mut data, book as u64);
        }
        data
    }

    /// Writes the rows under a number that no other assembly has.
    pub fn save(&self, tools: &mut Tools, stamp: i64) -> Result<()> {
        let db = tools.db;
        for Variant {
            number,
            owner,
            facts,
        } in &self.variants
        {
            let (Some(first), Some(last)) = (facts.first(), facts.last()) else {
                continue;
            };
            let next = facts.iter().map(|fact| fact.seq + 1).max();
            db.prepare_cached("INSERT INTO mixed_session VALUES(?,?,?,?,?,?,?)")?
                .execute(params![
                    stamp,
                    number,
                    owner,
                    first.time,
                    last.time,
                    link::outcome(last),
                    next
                ])?;
            for day in facts.chunk_by(|a, b| a.time / store::DAY == b.time / store::DAY) {
                let id = EventId {
                    day: ids::day(day[0].time)?,
                    session: self.session.id,
                    seq: 0,
                };
                let (data, tiers) = sums(id, day)?;
                db.prepare_cached(
                    "INSERT INTO mixed_sum(stamp,variant,id,data,tiers) VALUES(?,?,?,?,?)",
                )?
                .execute(params![stamp, number, id.pack()?, data, tiers])?;
                // An event is in the last block that starts at its number or before it.
                let mut day = day.to_vec();
                day.sort_unstable_by_key(|fact| fact.seq);
                let width = share(1, self.books.len());
                for part in day.chunk_by_mut(|a, b| a.seq / width == b.seq / width) {
                    self.save_blocks(tools, stamp, *number, id, part)?;
                }
            }
        }
        Ok(())
    }

    /// The events of one book on one day, by number.
    fn save_blocks(
        &self,
        tools: &mut Tools,
        stamp: i64,
        variant: i64,
        day: EventId,
        facts: &mut [Fact],
    ) -> Result<()> {
        for part in facts.chunks_mut(store::SEGMENT) {
            let id = EventId {
                seq: part[0].seq,
                ..day
            };
            part.sort_unstable_by_key(|fact| (fact.time, fact.seq));
            let packed = segment::encode(&mut tools.packer, &self.session, id, part, &self.ids)?;
            tools
                .db
                .prepare_cached(
                    "INSERT INTO mixed_block(stamp,variant,id,t0,t1,n,core,refs)
                     VALUES(?,?,?,?,?,?,?,?)",
                )?
                .execute(params![
                    stamp,
                    variant,
                    id.pack()?,
                    part[0].time,
                    part[part.len() - 1].time,
                    part.len() as i64,
                    packed.core,
                    packed.refs
                ])?;
        }
        Ok(())
    }
}

pub(super) fn rename(db: &Connection, old: i64, new: i64) -> Result<()> {
    let rows = db
        .prepare("SELECT session,books FROM mixed")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<Vec<(u32, Vec<u8>)>>>()?;
    for (session, books) in rows {
        let mut data = Vec::new();
        for book in unpack_books(&books)? {
            store::codec::put(&mut data, if book == old { new } else { book } as u64);
        }
        db.prepare_cached("UPDATE mixed SET books=? WHERE session=?")?
            .execute(params![data, session])?;
    }
    Ok(())
}

/// A digest of everything that a day of an assembly holds, by day.
pub(super) fn days(db: &Connection, stamp: i64) -> Result<BTreeMap<u32, [u8; 32]>> {
    let mut hashes = BTreeMap::<u32, blake3::Hasher>::new();
    for sql in [
        "SELECT id,variant,data,tiers FROM mixed_sum WHERE stamp=? ORDER BY id,variant",
        "SELECT id,variant,core,refs FROM mixed_block WHERE stamp=? ORDER BY id,variant",
    ] {
        let mut query = db.prepare_cached(sql)?;
        let mut rows = query.query([stamp])?;
        while let Some(row) = rows.next()? {
            let id: i64 = row.get(0)?;
            let hash = hashes.entry(EventId::unpack(id)?.day).or_default();
            for number in [id, row.get(1)?] {
                hash.update(&number.to_le_bytes());
            }
            for column in [2, 3] {
                let data = row.get_ref(column)?.as_blob()?;
                hash.update(&(data.len() as u64).to_le_bytes());
                hash.update(data);
            }
        }
    }
    let hashes = hashes.into_iter();
    Ok(hashes
        .map(|(day, hash)| (day, *hash.finalize().as_bytes()))
        .collect())
}

pub(super) fn remove(db: &Connection, stamp: i64) -> Result<()> {
    for table in ["mixed_session", "mixed_sum", "mixed_block"] {
        db.prepare_cached(&format!("DELETE FROM {table} WHERE stamp=?"))?
            .execute([stamp])?;
    }
    Ok(())
}
