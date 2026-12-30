//! What a page of a copy or a batch of this computer changes, in the same transaction.
use super::*;

/// The sessions that a change of keys makes, keeps or no longer lets be mixed.
pub(super) struct Suspects<'a> {
    pub all: &'a Index<'a>,
    /// Those that are mixed so far: `mixed`, or `mixing` for a copy that does not count yet.
    pub table: &'static str,
    /// Of the changed ones. Whatever has copies of their events follows them.
    pub changed: BTreeSet<u32>,
    pub near: BTreeSet<u32>,
}
impl<'a> Suspects<'a> {
    /// `keys` came to sessions or left them, and the indexes know that already.
    fn new(all: &'a Index, table: &'static str, mut keys: Vec<u64>) -> Result<Self> {
        let mut found = Self {
            all,
            table,
            changed: BTreeSet::new(),
            near: BTreeSet::new(),
        };
        keys.sort_unstable();
        keys.dedup();
        let mut holders = all.holders(&keys)?;
        holders.sort_unstable_by_key(|holder| holder.key);
        for same in holders.chunk_by(|a, b| a.key == b.key) {
            for holder in same {
                if same.len() > 1 || found.known(holder.session)? {
                    found.near.insert(holder.session);
                }
            }
        }
        Ok(found)
    }
    fn known(&self, session: u32) -> Result<bool> {
        let sql = format!("SELECT 1 FROM {} WHERE session=?", self.table);
        Ok(self.all.db.prepare_cached(&sql)?.exists([session])?)
    }
    /// Whether one of the changed sessions can be mixed, before or after the change. See
    /// `Replica::settled`.
    fn add(&mut self, session: u32, settled: bool) -> Result<bool> {
        let doubt = self.near.remove(&session)
            || !settled
            || self.known(session)?
            || self.all.parts(session)?.len() > 1;
        if doubt {
            self.changed.insert(session);
        }
        Ok(doubt)
    }
}

pub(super) fn refresh(tools: &mut Tools, suspects: Suspects) -> Result<()> {
    let Suspects {
        all,
        changed,
        mut near,
        ..
    } = suspects;
    for &session in &changed {
        near.extend(update(tools, all, session)?);
    }
    for session in near.difference(&changed) {
        update(tools, all, *session)?;
    }
    Ok(())
}

fn update(tools: &mut Tools, all: &Index, session: u32) -> Result<BTreeSet<u32>> {
    let db = tools.db;
    let old = assembled(db, session)?;
    let before = match old {
        Some(stamp) => mixed::days(db, stamp)?,
        None => BTreeMap::new(),
    };
    let found = mixed::assemble(tools, all, session)?;
    if let Some(stamp) = old {
        mixed::remove(db, stamp)?;
    }
    let Some(found) = found else {
        db.prepare_cached("DELETE FROM mixed WHERE session=?")?
            .execute([session])?;
        bump(db, 0, before.into_keys())?;
        for (book, _) in all.parts(session)? {
            if book != 1 {
                let mut ids = Ids::new();
                let days = replica::load(tools, book, session, &mut ids)?.store(tools, &ids)?;
                bump(db, book, days)?;
            }
        }
        return Ok(BTreeSet::new());
    };
    let stamp = tick(db)?;
    found.save(tools, stamp)?;
    db.prepare_cached("INSERT OR REPLACE INTO mixed VALUES(?,?,?)")?
        .execute(params![session, stamp, found.books()])?;
    let after = mixed::days(db, stamp)?;
    let mut days: BTreeSet<u32> = (before.keys().chain(after.keys()).copied())
        .filter(|day| before.get(day) != after.get(day))
        .collect();
    if old.is_none() {
        days.extend(plain_days(db, session)?);
        for &(book, _) in all.books.iter().filter(|book| book.0 != 1) {
            replica::remove(db, book, session)?;
        }
    }
    bump(db, 0, days)?;
    Ok(found.neighbors)
}

/// Lets sessions be assembled again that a copy will share once it counts.
pub(super) fn remix(
    tools: &mut Tools,
    all: &Index,
    sessions: &[u32],
    keys: Vec<u64>,
) -> Result<()> {
    let db = tools.db;
    let mut suspects = Suspects::new(all, "mixing", keys)?;
    for &session in sessions {
        suspects.add(session, true)?;
    }
    let Suspects {
        changed, mut near, ..
    } = suspects;
    for &session in &changed {
        if let Some(found) = mixed::assemble(tools, all, session)? {
            near.extend(found.neighbors);
        }
    }
    for session in changed.into_iter().chain(near) {
        discard(
            db,
            "SELECT stamp FROM mixing WHERE session=? AND stamp>0",
            session,
        )?;
        db.prepare_cached("INSERT OR REPLACE INTO mixing VALUES(?,NULL,NULL)")?
            .execute([session])?;
    }
    Ok(())
}

/// The sessions of this computer that the open transaction changed, with the keys that came,
/// moved or left. Their pending rows are already there, so an answer has them at once.
pub(crate) fn here(
    db: &Connection,
    owners: &BTreeMap<u64, Option<u32>>,
    sessions: &[u32],
    keys: Vec<u64>,
) -> Result<()> {
    if sessions.is_empty()
        || !present(db)?
        || !db
            .prepare_cached("SELECT EXISTS(SELECT 1 FROM derived WHERE book>0)")?
            .query_row([], |r| r.get(0))?
    {
        return Ok(());
    }
    changed(db, owners, sessions, keys)
}

fn changed(
    db: &Connection,
    owners: &BTreeMap<u64, Option<u32>>,
    sessions: &[u32],
    keys: Vec<u64>,
) -> Result<()> {
    let mut tools = Tools::new(db)?;
    let next = coming(db)?;
    let all = index(db, owners, None)?;
    if all.books.len() > 1 {
        let mut suspects = Suspects::new(&all, "mixed", keys.clone())?;
        for &session in sessions {
            suspects.add(session, true)?;
        }
        refresh(&mut tools, suspects)?;
    }
    let Some(next) = next else {
        return Ok(());
    };
    // Whether the copy can have the address of such a session in `block` depends on this book.
    for session in sessions {
        db.prepare_cached(
            "INSERT OR IGNORE INTO deriving
             SELECT book,session FROM part WHERE book=? AND session=?",
        )?
        .execute(params![next.book, session])?;
    }
    if next.state == INDEXING {
        return Ok(());
    }
    let all = index(db, owners, Some(&next))?;
    remix(&mut tools, &all, sessions, keys)
}

pub(in crate::history::derive) fn again(
    db: &Connection,
    owners: &BTreeMap<u64, Option<u32>>,
    session: u32,
) -> Result<()> {
    if !present(db)? {
        return Ok(());
    }
    let mut tools = Tools::new(db)?;
    // Only a session that one book has alone can be in `block` for a copy.
    let alone =
        assembled(db, session)?.is_none() && index(db, owners, None)?.parts(session)?.len() < 2;
    for Counted { id: book, .. } in counted(db)?.into_iter().filter(|book| book.id != 1) {
        let mut ids = Ids::new();
        let found = replica::load(&mut tools, book, session, &mut ids)?;
        found.save(&mut tools)?;
        replica::remove(db, book, session)?;
        if alone && !found.keys().is_empty() {
            found.store(&mut tools, &ids)?;
        }
    }
    here(db, owners, &[session], Vec::new())
}

/// The pending rows of a session of this computer are in its records now. That matters when its
/// last block went, or when a record knows more about its log than the pending rows did.
pub(crate) fn folded(db: &Connection, session: u32, emptied: bool) -> Result<()> {
    if !present(db)? {
        return Ok(());
    }
    let shared = || {
        db.prepare_cached(
            "SELECT 1 FROM mixed WHERE session=?1 UNION ALL SELECT 1 FROM mixing WHERE session=?1",
        )?
        .exists([session])
    };
    if emptied || shared()? {
        here(db, &read_runs(db)?, &[session], Vec::new())?;
    }
    Ok(())
}

#[derive(Default)]
pub(super) struct Moved {
    removed: Vec<u64>,
    added: Vec<u64>,
}

pub(crate) enum Held {
    Body(Option<Vec<u8>>),
    Damaged,
}

pub(crate) struct Changes<'a> {
    db: &'a Connection,
    pub(super) book: i64,
    /// None for a copy that is not complete.
    state: Option<i64>,
    /// Only a copy that counts needs to know the keys.
    tools: Option<Tools<'a>>,
    pub(super) sessions: BTreeMap<(u32, String), Moved>,
}
impl<'a> Changes<'a> {
    pub fn new(db: &'a Connection, book: i64) -> Result<Self> {
        let state = match present(db)? {
            true => db
                .prepare_cached("SELECT state FROM derived WHERE book=? AND book>1 AND rule=?")?
                .query_row([book, RULE], |r| r.get(0))
                .optional()?,
            false => None,
        };
        let tools = (state == Some(READY)).then(|| Tools::new(db)).transpose()?;
        Ok(Self {
            db,
            book,
            state,
            tools,
            sessions: BTreeMap::new(),
        })
    }

    pub fn held(&self, kind: i64, key: &[u8]) -> Result<Held> {
        if self.tools.is_none() || kind != Kind::Events as i64 {
            return Ok(Held::Body(None));
        }
        if !intact(self.db, self.book, kind, key)? {
            return Ok(Held::Damaged);
        }
        let body: Option<Option<Vec<u8>>> = self
            .db
            .prepare_cached(
                "SELECT body FROM record WHERE book=? AND kind=1 AND key=? AND format=1",
            )?
            .query_row(params![self.book, key], |r| r.get(0))
            .optional()?;
        Ok(Held::Body(body.flatten()))
    }

    /// A good record came in place of one whose bytes changed on the disk. Nobody can say what that
    /// one had. The index can still know its keys, or was made without them. A key that only the
    /// damaged record had stays there, and only makes its session a suspect once more.
    pub fn repaired(&mut self, kind: i64, key: &[u8], after: Option<&[u8]>) -> Result<()> {
        self.replaced(kind, key, None, None)?;
        let (Ok((session, day)), Some(body), Some(tools)) =
            (session::of_key(key), after, self.tools.as_mut())
        else {
            return Ok(());
        };
        let (codec, names) = (&mut tools.codec, &mut tools.names);
        let part = codec.decode(body, None, &session, day, &mut Ids::new(), names);
        let Some(part) = unread::known(part)? else {
            return Ok(());
        };
        let mut new: Vec<u64> = part.facts.iter().map(|fact| fact.key).collect();
        new.sort_unstable();
        new.dedup();
        let app = session.app.number();
        let own = number(self.db, &mut Dims::new(), app, &session.thread)?;
        let mut known = BTreeSet::new();
        keys::find(self.db, self.book, &new, |key, holder| {
            if holder == own {
                known.insert(key);
            }
        })?;
        new.retain(|key| !known.contains(key));
        let moved = self.sessions.entry((app, session.thread)).or_default();
        moved.added.extend(new);
        Ok(())
    }

    pub fn replaced(
        &mut self,
        kind: i64,
        key: &[u8],
        before: Option<&[u8]>,
        after: Option<&[u8]>,
    ) -> Result<()> {
        if self.state.is_none() || ![Kind::Events as i64, Kind::Session as i64].contains(&kind) {
            return Ok(());
        }
        let events = kind == Kind::Events as i64;
        let Ok(id) = unread::of_session(key) else {
            return Ok(());
        };
        let moved = self.sessions.entry(id).or_default();
        let Some(tools) = self.tools.as_mut().filter(|_| events) else {
            return Ok(());
        };
        let Ok((session, day)) = session::of_key(key) else {
            return Ok(());
        };
        let mut keys = |body: Option<&[u8]>| -> Result<Vec<u64>> {
            let Some(body) = body else {
                return Ok(Vec::new());
            };
            let (codec, names) = (&mut tools.codec, &mut tools.names);
            let part = codec.decode(body, None, &session, day, &mut Ids::new(), names);
            let facts = unread::known(part)?.map(|part| part.facts);
            Ok(facts.iter().flatten().map(|fact| fact.key).collect())
        };
        moved.removed.extend(keys(before)?);
        moved.added.extend(keys(after)?);
        Ok(())
    }

    pub fn judge(&self, kind: i64, key: &[u8], format: u32, body: Option<&[u8]>) -> Result<()> {
        if self.state.is_none() {
            return Ok(());
        }
        let unread = !unread::readable(kind, key, format, body);
        unread::set(self.db, self.book, kind, key, unread)
    }

    /// Derives the sessions of the page in its own transaction.
    pub fn derive(self) -> Result<()> {
        let (db, book) = (self.db, self.book);
        let mut dims = Dims::new();
        let mut moved = BTreeMap::new();
        for ((app, thread), keys) in self.sessions {
            moved.insert(number(db, &mut dims, app, &thread)?, keys);
        }
        let Some(mut tools) = self.tools else {
            for session in moved.into_keys() {
                enqueue(db, book, session)?;
            }
            return Ok(());
        };
        let sessions: Vec<u32> = moved.keys().copied().collect();
        let (mut gone, mut new) = (Vec::new(), Vec::new());
        for (session, Moved { removed, added }) in moved {
            let (removed, added) = difference(removed, added);
            gone.extend(removed.into_iter().map(|key| (key, session)));
            new.extend(added.into_iter().map(|key| (key, session)));
        }
        gone.sort_unstable();
        new.sort_unstable();
        keys::change(db, book, &gone, &new)?;
        let keys: Vec<u64> = gone.into_iter().chain(new).map(|pair| pair.0).collect();

        let owners = read_runs(db)?;
        let all = index(db, &owners, None)?;
        let mut suspects = Suspects::new(&all, "mixed", keys.clone())?;
        for &session in &sessions {
            let mut ids = Ids::new();
            let found = replica::load(&mut tools, book, session, &mut ids)?;
            found.save(&mut tools)?;
            if !suspects.add(session, found.settled(&mut tools)?)? {
                let days = found.store(&mut tools, &ids)?;
                bump(db, book, days)?;
            }
        }
        refresh(&mut tools, suspects)?;
        if let Some(next) = coming(db)?.filter(|next| next.state != INDEXING) {
            let all = index(db, &owners, Some(&next))?;
            remix(&mut tools, &all, &sessions, keys)?;
        }
        Ok(())
    }
}

/// What only one of two lists has. Equal keys count one by one.
pub(super) fn difference(mut before: Vec<u64>, mut after: Vec<u64>) -> (Vec<u64>, Vec<u64>) {
    before.sort_unstable();
    after.sort_unstable();
    let (mut removed, mut added) = (Vec::new(), Vec::new());
    let (mut old, mut new) = (before.into_iter().peekable(), after.into_iter().peekable());
    while let (Some(&a), Some(&b)) = (old.peek(), new.peek()) {
        match a.cmp(&b) {
            std::cmp::Ordering::Less => removed.extend(old.next()),
            std::cmp::Ordering::Greater => added.extend(new.next()),
            std::cmp::Ordering::Equal => {
                old.next();
                new.next();
            }
        }
    }
    removed.extend(old);
    added.extend(new);
    (removed, added)
}
