use super::{
    facts::{Damaged, damage::blame},
    *,
};

pub(crate) struct Source {
    names: HashMap<u32, String>,
    profiles: HashMap<u32, [u32; 10]>,
    logs: HashMap<i64, Log>,
}
impl Source {
    pub fn new(db: &Connection, rows: &[Fact]) -> Result<Self> {
        Self::with_logs(db, rows, HashMap::new())
    }
    pub(crate) fn with_logs(
        db: &Connection,
        rows: &[Fact],
        mut logs: HashMap<i64, Log>,
    ) -> Result<Self> {
        let mut dims = Dims::new();
        let mut names = HashMap::new();
        let mut profiles = HashMap::new();
        for f in rows {
            if let std::collections::hash_map::Entry::Vacant(entry) = logs.entry(f.file) {
                let known: Option<(String, Option<i64>)> = db
                    .prepare_cached("SELECT name,born FROM file WHERE id=?")?
                    .query_row([f.file], |r| Ok((r.get(0)?, r.get(1)?)))
                    .optional()?;
                entry.insert(match known {
                    Some((name, born)) => Log {
                        hash: log_hash(&name)?,
                        born: born.unwrap_or_default().try_into()?,
                    },
                    // The log was never on this computer, or is gone since its history came back.
                    // The number is the hash of its name then, and nobody knows its age.
                    None => Log {
                        hash: f.file.to_le_bytes(),
                        born: 0,
                    },
                });
            }
            if let std::collections::hash_map::Entry::Vacant(entry) = profiles.entry(f.own) {
                let p = dims.profiles(db).fields(f.own)?;
                let ids = [
                    p.project,
                    p.model,
                    p.effort,
                    p.requested,
                    p.returned,
                    p.observed,
                    p.version,
                    p.provider,
                    p.fingerprint,
                    p.window,
                ];
                for n in ids {
                    if n != 0 {
                        names.insert(n, dims.text(db, n)?.to_owned());
                    }
                }
                entry.insert(ids);
            }
            for n in [f.label, f.source_type, f.evidence] {
                if n != 0
                    && let std::collections::hash_map::Entry::Vacant(entry) = names.entry(n)
                {
                    entry.insert(dims.text(db, n)?.to_owned());
                }
            }
        }
        Ok(Self {
            names,
            profiles,
            logs,
        })
    }
}
pub(crate) fn log_hash(name: &str) -> Result<[u8; 8]> {
    let name = name.strip_suffix(".zst").unwrap_or(name);
    Ok(blake3::hash(name.as_bytes()).as_bytes()[..8].try_into()?)
}
impl Catalog for Source {
    fn log(&self, id: i64) -> Result<Log> {
        self.logs.get(&id).copied().context("Missing log")
    }
    fn profile(&self, id: u32) -> Result<[u32; 10]> {
        self.profiles
            .get(&id)
            .copied()
            .context("Missing event profile")
    }
    fn text(&self, id: u32) -> Result<&str> {
        self.names
            .get(&id)
            .map(String::as_str)
            .context("Missing event name")
    }
}
pub(crate) struct Names<'a> {
    pub db: &'a Connection,
    pub dims: Dims,
}
impl<'a> Names<'a> {
    pub fn new(db: &'a Connection) -> Self {
        Self {
            db,
            dims: Dims::new(),
        }
    }
}
impl Profiles for Names<'_> {
    fn add(&mut self, p: Profile) -> Result<u32> {
        self.dims.profiles(self.db).add(p)
    }
    fn fields(&mut self, id: u32) -> Result<Profile> {
        self.dims.profiles(self.db).fields(id)
    }
}
impl Intern for Names<'_> {
    fn intern(&mut self, text: &str) -> Result<u32> {
        self.dims.name(self.db, text)
    }
}
impl events::Decoded {
    /// When the log of an event was created, 0 when nobody knows. For a block without its places.
    pub(super) fn born(&self, fact: &Fact) -> u64 {
        let hash = fact.file.to_le_bytes();
        let log = self.logs.iter().find(|log| log.hash == hash);
        log.map_or(0, |log| log.born)
    }
}

pub(crate) struct Loaded {
    pub view: View,
    pub extra: HashMap<u32, Extra>,
    /// The blocks to write again, each with its new number.
    pub versions: BTreeMap<(u32, u32), i64>,
}
/// Parses the session and day from an event record key; the returned `Session` has `id = 0`.
pub(crate) fn of_key(key: &[u8]) -> Result<(Session, u32)> {
    let (app, thread, day, _) = events::parse_key(key)?;
    let session = Session {
        id: 0,
        app: App::from_number(app).context("Unknown event client")?,
        thread: thread.into(),
        parent: 0,
        first: 0,
        last: 0,
        next: 0,
        outcome: 0,
    };
    Ok((session, day))
}
pub(crate) fn header(db: &Connection, id: u32) -> Result<Session> {
    let (app, thread, parent, first, last, next, outcome) = db
        .prepare_cached("SELECT app,thread,parent,first,last,next,outcome FROM session WHERE id=?")?
        .query_row([id], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
            ))
        })?;
    Ok(Session {
        id,
        app: App::from_number(app).context("Unknown client")?,
        thread,
        parent,
        first,
        last,
        next,
        outcome,
    })
}

pub(crate) fn load(db: &Connection, s: Session, codec: &mut Codec) -> Result<Loaded> {
    checked(db, s, codec, None)
}
/// Reads and links every session again, only in memory. It fails at the first record that does not give
/// the events that the reports have, and returns how many there are.
pub(crate) fn verify(db: &Connection) -> Result<usize> {
    let mut codec = Codec::new()?;
    let mut sessions = db.prepare("SELECT id FROM session WHERE next>0 ORDER BY id")?;
    let mut rows = sessions.query([])?;
    let mut count = 0;
    while let Some(row) = rows.next()? {
        count += load(db, header(db, row.get(0)?)?, &mut codec)?
            .view
            .facts()
            .len();
    }
    let known = store::meta::int(db, "events")?.unwrap_or(0);
    ensure!(
        i64::try_from(count)? == known,
        "The history has {count} events, and its index {known}"
    );
    Ok(count)
}
fn checked(
    db: &Connection,
    s: Session,
    codec: &mut Codec,
    births: Option<&mut Births>,
) -> Result<Loaded> {
    let what = Damaged::Session(s.id);
    let read = || Ok(read(db, s, codec, births, None)?.0);
    blame(read(), what)
}
/// The same after a repair. A row that came back late can have events that are in newer blocks by
/// now, or in other sessions, which `elsewhere` lists. Those count there, and its block goes on
/// without them.
pub(super) fn settle(
    db: &Connection,
    s: Session,
    codec: &mut Codec,
    elsewhere: &HashSet<u64>,
) -> Result<Loaded> {
    let what = Damaged::Session(s.id);
    let (mut loaded, changed) = blame(read(db, s, codec, None, Some(elsewhere)), what)?;
    for block in changed {
        if let std::collections::btree_map::Entry::Vacant(entry) = loaded.versions.entry(block) {
            let sql = "UPDATE book SET head=head+1 WHERE id=1 RETURNING head";
            entry.insert(db.prepare_cached(sql)?.query_row([], |r| r.get(0))?);
        }
    }
    Ok(loaded)
}
/// When the log of each event was created, as the records say it. `file` can know that better by
/// now, but then this computer and another one would choose different copies of an event.
type Births = HashMap<u64, u64>;
pub(super) fn load_with_births(
    db: &Connection,
    s: Session,
    codec: &mut Codec,
) -> Result<(Loaded, Births)> {
    let mut births = Births::new();
    let loaded = checked(db, s, codec, Some(&mut births))?;
    Ok((loaded, births))
}
/// A block that is decoded with its places no longer says which log an event is from.
fn note_births(
    births: &mut Option<&mut Births>,
    codec: &mut Codec,
    dict: &mut Names,
    body: &[u8],
    s: &Session,
    day: u32,
) -> Result<()> {
    if let Some(births) = births {
        let part = codec.decode(body, None, s, day, &mut Ids::new(), dict)?;
        births.extend(part.facts.iter().map(|fact| (fact.key, part.born(fact))));
    }
    Ok(())
}
/// `elsewhere` is only for `settle`. Then the blocks that have to be written again come back too.
fn read(
    db: &Connection,
    mut s: Session,
    codec: &mut Codec,
    mut births: Option<&mut Births>,
    elsewhere: Option<&HashSet<u64>>,
) -> Result<(Loaded, BTreeSet<(u32, u32)>)> {
    let mut all = HashMap::<u64, Fact>::new();
    let mut ids = Ids::new();
    let mut extra = HashMap::new();
    let mut starts = BTreeSet::new();
    // By event, the block that has it and the number of that.
    let mut places = HashMap::<u64, ((u32, u32), i64)>::new();
    let mut changed = BTreeSet::new();
    let mut dict = Names::new(db);
    let [prefix, ceiling] = replica::span(&s)?;
    let mut q=db.prepare_cached("SELECT r.key,r.month,r.life,r.number,r.format,r.hash,r.body,p.data,b.uid FROM record r JOIN book b ON b.id=r.book LEFT JOIN place p ON p.id=r.id WHERE r.book=1 AND r.kind=1 AND r.key>=? AND r.key<? AND r.body IS NOT NULL AND NOT EXISTS(SELECT 1 FROM missing m WHERE m.book=1 AND m.kind=1 AND m.key=r.key) ORDER BY r.key")?;
    let mut rows = q.query(params![prefix, ceiling])?;
    while let Some(r) = rows.next()? {
        let change = Change {
            kind: Kind::Events,
            key: r.get(0)?,
            month: r.get(1)?,
            format: r.get(4)?,
            body: r.get(6)?,
        };
        let record = facts::Record {
            change,
            life: r.get(2)?,
            number: r.get(3)?,
            hash: r.get(5)?,
        };
        record.verify(&r.get(8)?)?;
        let (_, _, day, start) = events::parse_key(&record.change.key)?;
        ensure!(
            record.change.format == 1,
            "Reduced data requires the reduced reader"
        );
        let body = record.change.body.as_deref().context("Missing body")?;
        note_births(&mut births, codec, &mut dict, body, &s, day)?;
        let decoded = codec.decode(
            body,
            Some(r.get_ref(7)?.as_blob()?),
            &s,
            day,
            &mut ids,
            &mut dict,
        )?;
        extra.extend(decoded.extra);
        for f in decoded.facts {
            let Some(elsewhere) = elsewhere else {
                ensure!(
                    all.insert(f.key, f).is_none(),
                    "Duplicate event in one book"
                );
                continue;
            };
            let block = (day, start);
            let newer = |held: &((u32, u32), i64)| held.1 > record.number;
            if elsewhere.contains(&f.key) || places.get(&f.key).is_some_and(newer) {
                extra.remove(&f.seq);
                changed.insert(block);
                continue;
            }
            changed.extend(
                places
                    .insert(f.key, (block, record.number))
                    .map(|old| old.0),
            );
            if let Some(old) = all.insert(f.key, f) {
                extra.remove(&old.seq);
            }
        }
        starts.insert((day, start));
    }
    // The numbers of a damaged block are taken, although nobody can read them.
    let mut taken =
        db.prepare_cached("SELECT key FROM missing WHERE book=1 AND kind=1 AND key>=? AND key<?")?;
    let mut rows = taken.query(params![prefix, ceiling])?;
    while let Some(r) = rows.next()? {
        let (_, _, _, start) = events::parse_key(r.get_ref(0)?.as_blob()?)?;
        s.next = s.next.max(start + store::SEGMENT as u32);
    }
    let mut versions = BTreeMap::new();
    let mut query = db.prepare_cached(
        "SELECT id,day,start,payload,hash FROM pending WHERE session=? AND book=1 ORDER BY id",
    )?;
    let mut rows = query.query([s.id])?;
    while let Some(r) = rows.next()? {
        let (number, day, start) = (r.get(0)?, r.get(1)?, r.get(2)?);
        let raw = r.get_ref(3)?.as_blob()?;
        ensure!(
            super::super::write::digest(s.id, day, start, number, raw)
                == r.get_ref(4)?.as_blob()?,
            "Invalid journal digest"
        );
        let mut input = Reader::new(raw);
        for _ in 0..input.count(65536) {
            let key = input.unsigned();
            let seq = input.number();
            if all.get(&key).is_some_and(|f| f.seq == seq)
                && let Some(old) = all.remove(&key)
            {
                extra.remove(&old.seq);
            }
        }
        let body = facts::take(&mut input)?;
        let place = facts::take(&mut input)?;
        facts::end(&input)?;
        if !body.is_empty() {
            note_births(&mut births, codec, &mut dict, body, &s, day)?;
            let part = codec.decode(body, Some(place), &s, day, &mut ids, &mut dict)?;
            extra.extend(part.extra);
            for f in part.facts {
                all.insert(f.key, f);
            }
        }
        versions.insert((day, start), number);
        starts.insert((day, start));
    }
    // A session without events counts from 0 again. A number below the start of a block that is
    // empty but not folded yet would belong to no block, and its event would never be recorded.
    let used = starts.iter().map(|&(_, start)| start + 1).max();
    s.next = s.next.max(used.unwrap_or(0));
    let mut view = View::new(s, ids, all.into_values().collect(), starts);
    // While a block was away, later events of its day went into the one before it.
    for (key, (block, _)) in places {
        let place = match view.get(key) {
            Some(fact) => view.segment(ids::day(fact.time)?, fact.seq),
            None => None,
        };
        if place.is_some_and(|place| place != block) {
            changed.extend([block].into_iter().chain(place));
        }
    }
    let count = view.ids.len();
    link::attribute(view.session.app, view.facts_mut(), count, &mut dict)?;
    let loaded = Loaded {
        view,
        extra,
        versions,
    };
    Ok((loaded, changed))
}

#[derive(Default)]
pub(crate) struct Metadata {
    pub parent: String,
    pub title: Option<String>,
    pub branch: Option<String>,
    pub folder: Option<String>,
    pub size: Option<i64>,
}
impl Metadata {
    pub fn read(body: Option<&[u8]>) -> Result<Self> {
        let fields = body.map(facts::Fields::decode).transpose()?;
        Self::new(&fields.unwrap_or_default())
    }
    fn new(fields: &facts::Fields) -> Result<Self> {
        let text = |tag| -> Result<Option<String>> {
            let bytes = fields.0.get(&tag);
            Ok(bytes
                .map(|bytes| std::str::from_utf8(bytes))
                .transpose()?
                .map(str::to_owned))
        };
        let size = fields.0.get(&5).map(|bytes| -> Result<i64> {
            let mut reader = Reader::new(bytes);
            let size = i64::try_from(reader.unsigned())?;
            facts::end(&reader)?;
            Ok(size)
        });
        Ok(Self {
            parent: text(1)?.unwrap_or_default(),
            title: text(2)?,
            branch: text(3)?,
            folder: text(4)?,
            size: size.transpose()?,
        })
    }
}

pub(crate) fn apply_metadata(
    tx: &Connection,
    dims: &mut Dims,
    s: &mut Session,
    fields: &facts::Fields,
) -> Result<()> {
    let known = Metadata::new(fields)?;
    dims.parent(tx, s, &known.parent)?;
    tx.prepare_cached("UPDATE session SET title=?,branch=?,folder=?,size=?,parent=? WHERE id=?")?
        .execute(params![
            known.title,
            known.branch,
            known.folder,
            known.size,
            s.parent,
            s.id
        ])?;
    Ok(())
}
