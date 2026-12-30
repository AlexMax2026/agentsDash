//! What the sessions of paired computers do now. Only direct connections exchange it,
//! and it stays in memory: nothing here is written to a file.
//!
//! ```text
//! look at the own logs --publish--> own records, numbered --sending(position)--> packet --> peer
//! packet of a peer --receive--> its records --heard--> badge, island, pages
//!                      `-> position, which the next packet tells the peer
//! ```
//! A packet has what changed since the position that the other side told. A peer that starts again, or
//! falls ten minutes behind, gets everything.
use super::*;
use crate::activity::reports::Record;
use std::{
    collections::{BTreeMap, VecDeque},
    sync::OnceLock,
};

/// Without a word for this long, nothing is known about the sessions of a computer.
const SILENT: Duration = Duration::from_secs(60);
/// A position older than this gets everything again.
const KEPT: Duration = Duration::from_secs(600);
/// More sessions than anybody runs in a day. Of more, the latest ones count.
const MOST: usize = 500;

type Session = (String, String);
fn session(record: &Record) -> Session {
    (record.client.clone(), record.session.clone())
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Message {
    /// Changes when agentsDash starts, and when the consent changes what a record tells.
    run: u64,
    /// What this adds to. Without `whole`, only somebody at this number or later can use it.
    from: u64,
    to: u64,
    /// The moment up to which the logs were read there.
    seen: i64,
    collecting: bool,
    sessions: Vec<Record>,
    gone: Vec<Session>,
    whole: bool,
}
impl Message {
    pub fn is_news(&self) -> bool {
        self.whole || self.from != self.to
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Position {
    run: u64,
    to: u64,
}

/// The sessions of this computer, each with the number of its last change.
#[derive(Default)]
struct Own {
    run: u64,
    to: u64,
    words: bool,
    seen: i64,
    collecting: bool,
    sessions: BTreeMap<Session, (u64, Record)>,
    gone: BTreeMap<Session, u64>,
    /// When each number was given, for ten minutes.
    given: VecDeque<(Instant, u64)>,
}
impl Own {
    fn publish(&mut self, seen: i64, collecting: bool, mut records: Vec<Record>) -> bool {
        records.retain_mut(|record| record.accept(true));
        records.sort_by_key(|record| std::cmp::Reverse(record.last));
        records.truncate(MOST);
        let next = self.to + 1;
        let mut changed = self.collecting != collecting || self.run == 0;
        if self.run == 0 {
            self.run = fastrand::u64(1..);
        }
        let mut before = std::mem::take(&mut self.sessions);
        for record in records {
            let id = session(&record);
            self.gone.remove(&id);
            let known = before.remove(&id).filter(|(_, old)| *old == record);
            changed |= known.is_none();
            self.sessions.insert(id, known.unwrap_or((next, record)));
        }
        changed |= !before.is_empty();
        self.gone.extend(before.into_keys().map(|id| (id, next)));
        (self.seen, self.collecting) = (seen, collecting);
        if changed {
            self.to = next;
            self.given.push_back((Instant::now(), next));
        }
        while self.given.len() > 1 && self.given[1].0.elapsed() > KEPT {
            self.given.pop_front();
        }
        let oldest = self.given.front().map_or(0, |given| given.1);
        self.gone.retain(|_, number| *number >= oldest);
        changed
    }

    fn message(&mut self, position: Option<Position>, words: bool) -> Option<Message> {
        if self.run == 0 {
            return None;
        }
        if self.words != words {
            self.words = words;
            self.run = fastrand::u64(1..);
        }
        let oldest = self.given.front().map_or(0, |given| given.1);
        let from = position
            .filter(|p| p.run == self.run && (oldest..=self.to).contains(&p.to))
            .map(|p| p.to);
        let since = from.unwrap_or(0);
        let new = self.sessions.values().filter(|(number, _)| *number > since);
        let mut sessions: Vec<_> = new.map(|(_, record)| record.clone()).collect();
        sessions.retain_mut(|record| record.accept(words));
        let gone = self.gone.iter().filter(|(_, number)| **number > since);
        Some(Message {
            run: self.run,
            from: since,
            to: self.to,
            seen: self.seen,
            collecting: self.collecting,
            sessions,
            gone: match from {
                Some(_) => gone.map(|(id, _)| id.clone()).collect(),
                None => Vec::new(),
            },
            whole: from.is_none(),
        })
    }
}

struct Remote {
    position: Position,
    /// The consent when these sessions arrived.
    words: bool,
    sessions: BTreeMap<Session, Record>,
    /// By the clock of this computer.
    as_of: i64,
    shift: i64,
    collecting: bool,
    closed: bool,
    /// By a clock that nobody can set, which can stop while the computer sleeps, and by the other one.
    heard: (Instant, i64),
}
impl Remote {
    fn silent(&self, at: i64) -> bool {
        self.heard.0.elapsed() >= SILENT || at - self.heard.1 >= SILENT.as_millis() as i64
    }
    fn stale(&self, at: i64) -> bool {
        self.closed || !self.collecting || self.silent(at)
    }
    /// Whether anything but the time is new.
    fn take(&mut self, message: Message, words: bool) -> bool {
        let Message {
            run,
            from,
            to,
            mut sessions,
            ..
        } = message;
        let known = self.position;
        if message.whole {
            if run == known.run && to < known.to {
                return false;
            }
            self.sessions.clear();
        } else if run != known.run || from > known.to || to < known.to {
            // Something between is missing, or this one was overtaken. The next packet says what
            // this computer has.
            return false;
        }
        (self.position, self.words) = (Position { run, to }, words);
        sessions.truncate(MOST);
        sessions.retain_mut(|record| record.accept(words));
        for id in &message.gone {
            self.sessions.remove(id);
        }
        let changed = message.whole || to != known.to;
        let sessions = sessions
            .into_iter()
            .map(|record| (session(&record), record));
        self.sessions.extend(sessions);
        changed
    }
}

#[derive(Debug)]
pub(crate) struct Heard {
    pub peer: Id,
    pub as_of: i64,
    /// The clock of this computer less the other one.
    pub shift: i64,
    pub stale: bool,
    pub closed: bool,
    pub sessions: Vec<Record>,
}

type Arrived = Box<dyn Fn() + Send + Sync>;

#[derive(Default)]
pub(crate) struct Live {
    own: Mutex<Own>,
    remote: Mutex<BTreeMap<Id, Remote>>,
    /// What each computer has of the own sessions, as it said last.
    told: Mutex<BTreeMap<Id, Position>>,
    arrived: OnceLock<Arrived>,
    pub(super) wake: Arc<Notify>,
}
fn lock<T>(value: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    value
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
impl Live {
    pub(super) fn new(wake: Arc<Notify>) -> Self {
        Self {
            wake,
            ..Default::default()
        }
    }
    /// Calls this whenever the sessions of another computer changed.
    pub fn follow(&self, arrived: Arrived) {
        let _ = self.arrived.set(arrived);
    }
    fn announce(&self) {
        if let Some(arrived) = self.arrived.get() {
            arrived();
        }
    }

    pub fn publish(&self, seen: i64, collecting: bool, records: Vec<Record>) {
        if lock(&self.own).publish(seen, collecting, records) {
            self.wake.notify_one();
        }
    }
    /// The collector stopped. The last records stay, and nobody counts them any more.
    pub fn pause(&self) {
        let mut own = lock(&self.own);
        if own.run != 0 && std::mem::take(&mut own.collecting) {
            own.to += 1;
            let to = own.to;
            own.given.push_back((Instant::now(), to));
            drop(own);
            self.wake.notify_one();
        }
    }
    /// Whether logs are read here, and what the sessions of this computer do.
    pub(super) fn own(&self) -> Option<(bool, Vec<Record>)> {
        let own = lock(&self.own);
        let records = own.sessions.values().map(|(_, record)| record.clone());
        (own.run != 0).then(|| (own.collecting, records.collect()))
    }
    /// For a packet to this computer. `words` is whether the user lets it see steps.
    pub(super) fn sending(&self, peer: Id, words: bool) -> Option<Message> {
        let position = lock(&self.told).get(&peer).copied();
        lock(&self.own).message(position, words)
    }
    /// None asks for everything, as after a change of the consent.
    pub(super) fn position(&self, peer: Id, words: bool) -> Option<Position> {
        let all = lock(&self.remote);
        let remote = all.get(&peer).filter(|remote| remote.words == words);
        remote.map(|remote| remote.position)
    }

    /// Any packet says that the computer is there.
    pub(super) fn hear(&self, peer: Id) {
        if let Some(remote) = lock(&self.remote).get_mut(&peer) {
            remote.heard = (Instant::now(), now());
        }
    }
    /// `sent` is when the packet left, by the clock there, and `received` when it came, by this one.
    pub(super) fn receive(
        &self,
        peer: Id,
        [sent, received]: [i64; 2],
        message: Option<Message>,
        have: Option<Position>,
        words: bool,
    ) {
        match have {
            Some(have) => lock(&self.told).insert(peer, have),
            None => lock(&self.told).remove(&peer),
        };
        let Some(message) = message else { return };
        let mut all = lock(&self.remote);
        let remote = all.entry(peer).or_insert_with(|| Remote {
            position: Position::default(),
            words,
            sessions: BTreeMap::new(),
            as_of: 0,
            shift: 0,
            collecting: false,
            closed: false,
            heard: (Instant::now(), received),
        });
        let before = remote.stale(received);
        remote.heard = (Instant::now(), received);
        remote.shift = received - sent;
        remote.as_of = received.min(message.seen.saturating_add(remote.shift));
        remote.collecting = message.collecting;
        remote.closed = false;
        let changed = remote.take(message, words) | (before != remote.stale(received));
        drop(all);
        if changed {
            self.announce();
        }
    }
    pub(super) fn bye(&self, peer: Id) {
        if let Some(remote) = lock(&self.remote).get_mut(&peer) {
            remote.closed = true;
        }
        lock(&self.told).remove(&peer);
        self.announce();
    }

    /// Forgets removed computers, and what the user no longer lets others see.
    pub(super) fn retain(&self, peers: &[Peer], words: bool) {
        let mut all = lock(&self.remote);
        let count = all.len();
        all.retain(|id, _| peers.iter().any(|p| p.id == *id));
        let mut changed = all.len() != count;
        let records = all
            .values_mut()
            .flat_map(|remote| remote.sessions.values_mut());
        for record in records.filter(|record| !words && !record.general) {
            record.accept(false);
            changed = true;
        }
        drop(all);
        if changed {
            self.announce();
        }
    }

    pub fn heard(&self, at: i64) -> Vec<Heard> {
        let all = lock(&self.remote);
        all.iter()
            .map(|(peer, remote)| Heard {
                peer: *peer,
                as_of: remote.as_of,
                shift: remote.shift,
                stale: remote.stale(at),
                closed: remote.closed,
                sessions: remote.sessions.values().cloned().collect(),
            })
            .collect()
    }
    /// How long until one of them has been silent for a minute.
    pub fn rest(&self, at: i64) -> Option<Duration> {
        let all = lock(&self.remote);
        let known = all.values().filter(|remote| !remote.stale(at));
        known
            .map(|remote| SILENT.saturating_sub(remote.heard.0.elapsed()))
            .min()
    }
}
