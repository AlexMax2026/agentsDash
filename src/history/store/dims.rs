//! Rows that events refer to: names, profiles and sessions. Source files are in `files`.
use super::{
    Anchor, EMPTY, Fact, Ids, Kind, Linked, Profile, Profiles, Session,
    ids::{self, EventId},
    link, meta,
};
use crate::activity::adapters::{APPS, App, Event, Usage};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, Params, Row, params};
use std::{borrow::Borrow, collections::HashMap, hash::Hash, mem, sync::Arc};

/// Entries in one generation of a cache. Each cache holds at most two generations.
const GENERATION: usize = 1024;

/// A map that keeps what was used lately. When `young` is full it becomes `old`, and what nobody
/// used since the last time is dropped.
struct Recent<K, V> {
    young: HashMap<K, V>,
    old: HashMap<K, V>,
}
impl<K, V> Default for Recent<K, V> {
    fn default() -> Self {
        Self {
            young: HashMap::new(),
            old: HashMap::new(),
        }
    }
}
impl<K: Eq + Hash, V> Recent<K, V> {
    fn get<Q: Eq + Hash + ?Sized>(&mut self, key: &Q) -> Option<&mut V>
    where
        K: Borrow<Q>,
    {
        if !self.young.contains_key(key) {
            let (key, value) = self.old.remove_entry(key)?;
            self.put(key, value);
        }
        self.young.get_mut(key)
    }
    fn put(&mut self, key: K, value: V) {
        if self.young.len() >= GENERATION {
            self.old = mem::take(&mut self.young);
        }
        self.young.insert(key, value);
    }
}

/// Read-through caches of `name` and `profile`. A missing row is inserted at once in the caller's
/// transaction, so nothing is ever pending. The caches have a fixed upper size.
#[derive(Default)]
pub struct Dims {
    names: Recent<Arc<str>, u32>,
    texts: Recent<u32, Arc<str>>,
    profiles: Recent<Profile, u32>,
    fields: Recent<u32, Stored>,
}

struct Stored {
    profile: Profile,
    first: Option<i64>,
}

impl Dims {
    pub fn new() -> Self {
        Self::default()
    }

    /// Forgets everything. Call it after a rollback and when another connection has written.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn name(&mut self, db: &Connection, text: &str) -> Result<u32> {
        if text.is_empty() {
            return Ok(EMPTY);
        }
        if let Some(&mut id) = self.names.get(text) {
            return Ok(id);
        }
        let known = db
            .prepare_cached("SELECT id FROM name WHERE text=?")?
            .query_row([text], |r| r.get(0))
            .optional()?;
        let id = match known {
            Some(id) => id,
            None => insert(db, "INSERT INTO name(text) VALUES(?)", [text])?,
        };
        self.remember(id, text.into());
        Ok(id)
    }

    pub fn text(&mut self, db: &Connection, name: u32) -> Result<&str> {
        if self.texts.get(&name).is_none() {
            let text: String = db
                .prepare_cached("SELECT text FROM name WHERE id=?")?
                .query_row([name], |r| r.get(0))
                .optional()?
                .with_context(|| format!("Unknown name {name}"))?;
            self.remember(name, text.into());
        }
        let text = self.texts.get(&name).context("The name was just read")?;
        Ok(text)
    }

    fn remember(&mut self, id: u32, text: Arc<str>) {
        self.names.put(text.clone(), id);
        self.texts.put(id, text);
    }

    pub fn profiles<'a>(&'a mut self, db: &'a Connection) -> StoredProfiles<'a> {
        StoredProfiles { dims: self, db }
    }

    fn stored(&mut self, db: &Connection, id: u32) -> Result<&mut Stored> {
        if self.fields.get(&id).is_none() {
            let stored = db
                .prepare_cached(
                    "SELECT project,model,app,effort,requested,returned,observed,version,
                     provider,fingerprint,window,first FROM profile WHERE id=?",
                )?
                .query_row([id], |r| {
                    Ok(Stored {
                        profile: profile(r)?,
                        first: r.get(11)?,
                    })
                })
                .optional()?
                .with_context(|| format!("Unknown profile {id}"))?;
            self.fields.put(id, stored);
        }
        self.fields.get(&id).context("The profile was just read")
    }

    fn add_profile(&mut self, db: &Connection, profile: Profile) -> Result<u32> {
        if let Some(&mut id) = self.profiles.get(&profile) {
            return Ok(id);
        }
        let columns = columns(profile);
        let known = db
            .prepare_cached(
                "SELECT id FROM profile WHERE project=? AND model=? AND app=? AND effort=?
                 AND requested=? AND returned=? AND observed=? AND version=? AND provider=?
                 AND fingerprint=? AND window=?",
            )?
            .query_row(columns, |r| r.get(0))
            .optional()?;
        let id = match known {
            Some(id) => id,
            None => insert(
                db,
                "INSERT INTO profile(project,model,app,effort,requested,returned,observed,version,
                 provider,fingerprint,window) VALUES(?,?,?,?,?,?,?,?,?,?,?)",
                columns,
            )?,
        };
        self.profiles.put(profile, id);
        Ok(id)
    }

    /// An event at `time` carries this profile itself. Lowers `profile.first` and never raises it.
    pub fn seen(&mut self, db: &Connection, profile: u32, time: i64) -> Result<()> {
        let stored = self.stored(db, profile)?;
        if stored.first.is_none_or(|first| time < first) {
            db.prepare_cached("UPDATE profile SET first=? WHERE id=?")?
                .execute(params![time, profile])?;
            stored.first = Some(time);
        }
        Ok(())
    }

    /// Finds the session or adds a row for it. A new one has `next` 0. Fails when event IDs have no
    /// room for another session.
    pub fn session(&mut self, db: &Connection, app: App, thread: &str) -> Result<Session> {
        let known = db
            .prepare_cached(
                "SELECT id,parent,first,last,next,outcome FROM session WHERE app=? AND thread=?",
            )?
            .query_row(params![app.number(), thread], |r| {
                Ok(Session {
                    id: r.get(0)?,
                    app,
                    thread: thread.into(),
                    parent: r.get(1)?,
                    first: r.get(2)?,
                    last: r.get(3)?,
                    next: r.get(4)?,
                    outcome: r.get(5)?,
                })
            })
            .optional()?;
        if let Some(session) = known {
            return Ok(session);
        }
        let id = insert(
            db,
            "INSERT INTO session(app,thread,parent,first,last,next,outcome) VALUES(?,?,0,0,0,0,0)",
            params![app.number(), thread],
        )?;
        let first_event = EventId {
            day: 0,
            session: id,
            seq: 0,
        };
        first_event.pack()?;
        Ok(Session {
            id,
            app,
            thread: thread.into(),
            parent: EMPTY,
            first: 0,
            last: 0,
            next: 0,
            outcome: 0,
        })
    }

    /// Sets `session.parent` from an event. The first parent that is not empty stays. A different
    /// later one is only counted in `meta.parents`. The caller saves the session.
    pub fn parent(&mut self, db: &Connection, session: &mut Session, parent: &str) -> Result<()> {
        let parent = self.name(db, parent)?;
        if parent == EMPTY || parent == session.parent {
            return Ok(());
        }
        if session.parent == EMPTY {
            session.parent = parent;
            return Ok(());
        }
        let count = meta::int(db, "parents")?.unwrap_or(0);
        meta::set_int(db, "parents", count + 1)
    }

    /// The numbers of the sessions that name this one as their parent, one level down. They can be
    /// older than the session itself, and nothing in the logs rules out a circle.
    pub fn children(&self, db: &Connection, session: u32) -> Result<Vec<u32>> {
        // `parent>0` lets SQLite use the partial index `session_parent`.
        let children = db
            .prepare_cached(
                "SELECT child.id FROM session AS self
                 CROSS JOIN name ON name.text=self.thread
                 CROSS JOIN session AS child ON child.parent=name.id AND child.app=self.app
                 WHERE self.id=? AND child.parent>0 ORDER BY child.id",
            )?
            .query_map([session], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(children)
    }

    pub fn save(&mut self, db: &Connection, session: &Session) -> Result<()> {
        let Session {
            id,
            app: _,
            thread: _,
            parent,
            first,
            last,
            next,
            outcome,
        } = session;
        let changed = db
            .prepare_cached("UPDATE session SET first=?,last=?,next=?,outcome=? WHERE id=?")?
            .execute(params![first, last, next, outcome, id])?;
        ensure!(changed == 1, "Session {id} is not in the database");
        // Naming `parent` above would rewrite its index entry, one more page in every commit.
        db.prepare_cached("UPDATE session SET parent=?1 WHERE id=?2 AND parent<>?1")?
            .execute(params![parent, id])?;
        Ok(())
    }

    /// The stored form of a parsed event. `seq` is 0, and `link` has not run yet. `parent` is not
    /// part of it. Fails for a kind, day or line number that the format cannot hold, and for token
    /// usage on another kind than `Usage`.
    pub fn fact(
        &mut self,
        db: &Connection,
        event: &Event,
        file: i64,
        pos: i64,
        ids: &mut Ids,
    ) -> Result<Fact> {
        // Every field by name, so that a new one cannot be forgotten here.
        let Event {
            key,
            app,
            thread: _,
            parent: _,
            project,
            version,
            provider,
            turn,
            root_turn,
            request,
            response_id,
            linked_response,
            started_at_ms,
            turn_start,
            source_line,
            source_type,
            reported_total,
            blocks,
            source_session,
            call,
            kind,
            label,
            purpose,
            requested,
            returned,
            observed,
            model,
            evidence,
            effort,
            fingerprint,
            time,
            bytes,
            duration,
            first_token_ms,
            window,
            exit,
            usage,
        } = event;
        let kind = Kind::parse(kind).with_context(|| format!("Unknown event kind {kind:?}"))?;
        let app = APPS
            .into_iter()
            .find(|known| known.label() == app)
            .with_context(|| format!("Unknown app {app:?}"))?;
        ensure!(
            kind == Kind::Usage || *usage == Usage::default(),
            "An event of kind {:?} carries token usage",
            kind.label()
        );
        let profile = Profile {
            project: self.name(db, project)?,
            model: self.name(db, model)?,
            app: app.number(),
            effort: self.name(db, effort)?,
            requested: self.name(db, requested)?,
            returned: self.name(db, returned)?,
            observed: self.name(db, observed)?,
            version: self.name(db, version)?,
            provider: self.name(db, provider)?,
            fingerprint: self.name(db, fingerprint)?,
            window: self.name(db, window)?,
        };
        let own = self.add_profile(db, profile)?;
        Ok(Fact {
            seq: 0,
            time: *time,
            key: ids::key(key),
            kind,
            class: link::OTHER,
            purpose: *purpose,
            // Only the log line tells it.
            author: None,
            own,
            linked: Linked::One(own),
            anchor: Anchor {
                day: ids::day(*time)?,
                seq: 0,
            },
            speed: None,
            label: self.name(db, label)?,
            evidence: self.name(db, evidence)?,
            source_type: self.name(db, source_type)?,
            // In the order of `TURN` to `SOURCE_SESSION`.
            refs: [
                turn,
                root_turn,
                request,
                response_id,
                linked_response,
                call,
                source_session,
            ]
            .map(|id| ids.intern(id)),
            file,
            pos,
            line: source_line
                .map(u32::try_from)
                .transpose()
                .context("The line number is too large")?,
            bytes: *bytes,
            duration: *duration,
            first_token: *first_token_ms,
            exit: *exit,
            started: *started_at_ms,
            turn_start: turn_start.clone().map(Box::new),
            reported_total: *reported_total,
            blocks: blocks
                .iter()
                .map(|&size| u32::try_from(size))
                .collect::<Result<_, _>>()
                .context("A text block is too large")?,
            usage: (kind == Kind::Usage).then(|| Box::new(usage.clone())),
        })
    }

    /// The event again. `key` is the stored number as 14 hex digits and `parent` is the session's.
    /// Every other field is as parsed, with the profile that the client recorded, not the linked
    /// one.
    pub fn event(
        &mut self,
        db: &Connection,
        session: &Session,
        fact: &Fact,
        ids: &Ids,
    ) -> Result<Event> {
        let Fact {
            seq: _,
            time,
            key,
            kind,
            class: _,
            purpose,
            author: _,
            own,
            linked: _,
            anchor: _,
            speed: _,
            label,
            evidence,
            source_type,
            refs,
            file: _,
            pos: _,
            line,
            bytes,
            duration,
            first_token,
            exit,
            started,
            turn_start,
            reported_total,
            blocks,
            usage,
        } = fact;
        let Profile {
            project,
            model,
            app: _,
            effort,
            requested,
            returned,
            observed,
            version,
            provider,
            fingerprint,
            window,
        } = self.stored(db, *own)?.profile;
        let mut text = |name: u32| self.text(db, name).map(str::to_owned);
        let [
            turn,
            root_turn,
            request,
            response_id,
            linked_response,
            call,
            source_session,
        ] = refs.map(|id| ids.get(id).to_owned());
        Ok(Event {
            key: ids::key_text(*key),
            app: session.app.label().into(),
            thread: session.thread.clone(),
            parent: text(session.parent)?,
            project: text(project)?,
            version: text(version)?,
            provider: text(provider)?,
            turn,
            root_turn,
            request,
            response_id,
            linked_response,
            started_at_ms: *started,
            turn_start: turn_start.as_deref().cloned(),
            source_line: line.map(u64::from),
            source_type: text(*source_type)?,
            reported_total: *reported_total,
            blocks: blocks.iter().map(|&size| size as usize).collect(),
            source_session,
            call,
            kind: kind.label().into(),
            label: text(*label)?,
            purpose: *purpose,
            requested: text(requested)?,
            returned: text(returned)?,
            observed: text(observed)?,
            model: text(model)?,
            evidence: text(*evidence)?,
            effort: text(effort)?,
            fingerprint: text(fingerprint)?,
            time: *time,
            bytes: *bytes,
            duration: *duration,
            first_token_ms: *first_token,
            window: text(window)?,
            exit: *exit,
            usage: usage.as_deref().cloned().unwrap_or_default(),
        })
    }
}

pub struct StoredProfiles<'a> {
    pub dims: &'a mut Dims,
    pub db: &'a Connection,
}
impl Profiles for StoredProfiles<'_> {
    fn fields(&mut self, id: u32) -> Result<Profile> {
        Ok(self.dims.stored(self.db, id)?.profile)
    }
    fn add(&mut self, profile: Profile) -> Result<u32> {
        self.dims.add_profile(self.db, profile)
    }
}

fn insert(db: &Connection, sql: &str, values: impl Params) -> Result<u32> {
    db.prepare_cached(sql)?.execute(values)?;
    u32::try_from(db.last_insert_rowid()).context("The table has too many rows")
}

fn columns(profile: Profile) -> [u32; 11] {
    let Profile {
        project,
        model,
        app,
        effort,
        requested,
        returned,
        observed,
        version,
        provider,
        fingerprint,
        window,
    } = profile;
    [
        project,
        model,
        app,
        effort,
        requested,
        returned,
        observed,
        version,
        provider,
        fingerprint,
        window,
    ]
}

pub(super) fn profile(row: &Row) -> rusqlite::Result<Profile> {
    Ok(Profile {
        project: row.get(0)?,
        model: row.get(1)?,
        app: row.get(2)?,
        effort: row.get(3)?,
        requested: row.get(4)?,
        returned: row.get(5)?,
        observed: row.get(6)?,
        version: row.get(7)?,
        provider: row.get(8)?,
        fingerprint: row.get(9)?,
        window: row.get(10)?,
    })
}
