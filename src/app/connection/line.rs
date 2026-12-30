//! One line per paired computer: what waits for it, what it said of itself, and
//! the contact that is under way. The two connections of a line share it.
use super::{
    news::Cursor,
    state::{About, Reach, TRIED, VERSION},
    *,
};
use std::sync::atomic::AtomicU64;
use tokio::sync::watch;

/// An unchanged live record is repeated before the other computer calls it old.
const FRESH: Duration = Duration::from_secs(20);
/// The longest silence of a computer that is waiting for an answer from here.
pub(super) const SILENT: Duration = Duration::from_secs(35);
/// Between two notes of a contact that goes on.
const NOTE: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(super) struct Line {
    pub cadence: Cadence,
    pub cursor: Option<Cursor>,
    /// Books that it does not want from here.
    pub refused: Vec<Id>,
    /// The key of the own session that is open there.
    pub session: Option<Vec<u8>>,
    pub about: About,
    /// This computer called, and the other one answered.
    pub calling: bool,
    /// This computer called, and there is no answer yet.
    pub dialing: bool,
    /// Contacts of either side that ended since the last one that went well.
    pub failures: u32,
    /// Connections from there that are open, and the last waiting question on each.
    incoming: BTreeMap<u64, Option<Instant>>,
    /// What it already knows on this connection.
    introduced: Option<Introduction>,
    reach: Option<Try>,
    now: Option<Instant>,
    missed: bool,
    /// Ask it to send at once.
    hurry: bool,
    log: Option<Log>,
    /// Attempts without an answer are one row, until somebody answers.
    offline: Option<(Option<i64>, Contact)>,
}
struct Log {
    row: Option<i64>,
    contact: Contact,
    saved: Instant,
}
impl Line {
    pub fn called_until(&self) -> Option<Instant> {
        let last = self.incoming.values().flatten().max();
        last.map(|at| *at + SILENT)
            .filter(|until| *until > Instant::now())
    }
    pub fn connected(&self) -> bool {
        self.calling || self.called_until().is_some()
    }
    // The two directions share an introduction. A message queued on the one
    // that yielded may never arrive, so repeat it on the surviving connection.
    fn reintroduce(&mut self) {
        self.introduced = None;
        self.cadence.word();
    }
    /// A new connection knows nothing yet.
    pub fn forget(&mut self) {
        (self.introduced, self.reach, self.now) = (None, None, None);
    }
}

pub(super) struct Lines {
    all: Mutex<BTreeMap<Id, Line>>,
    changed: watch::Sender<u64>,
    /// A reason to call again before the next retry is due.
    redial: watch::Sender<u64>,
    leaving: RwLock<Option<Bye>>,
    /// Connections that are open now, in both directions.
    open: Count,
    numbers: AtomicU64,
}
impl Default for Lines {
    fn default() -> Self {
        Self {
            all: Default::default(),
            changed: watch::channel(0).0,
            redial: watch::channel(0).0,
            leaving: Default::default(),
            open: Count::default(),
            numbers: Default::default(),
        }
    }
}
impl Lines {
    pub fn changed(&self) {
        self.changed.send_modify(|v| *v = v.wrapping_add(1));
    }
    pub fn changes(&self) -> watch::Receiver<u64> {
        self.changed.subscribe()
    }
    pub fn redial(&self) {
        self.redial.send_modify(|v| *v = v.wrapping_add(1));
    }
    pub fn redials(&self) -> watch::Receiver<u64> {
        self.redial.subscribe()
    }
    pub fn leaving(&self) -> Option<Bye> {
        self.leaving
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
    pub fn every(&self, mut change: impl FnMut(&Id, &mut Line)) {
        let mut all = self
            .all
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for (id, line) in all.iter_mut() {
            change(id, line);
        }
    }
    pub fn retain(&self, peers: &[Peer]) {
        self.all
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .retain(|id, _| peers.iter().any(|p| p.id == *id));
    }
    pub fn open(&self) -> One {
        self.open.one()
    }
    /// Tells every connected computer, and waits until they hang up.
    pub async fn leave(&self, bye: Bye) {
        *self
            .leaving
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(bye);
        self.changed();
        let _ = tokio::time::timeout(Duration::from_secs(1), self.open.none()).await;
    }
}
#[derive(Clone)]
pub(super) struct Count(watch::Sender<usize>);
impl Default for Count {
    fn default() -> Self {
        Self(watch::channel(0).0)
    }
}
impl Count {
    pub fn one(&self) -> One {
        self.0.send_modify(|n| *n += 1);
        One(self.clone())
    }
    pub fn any(&self) -> bool {
        *self.0.borrow() > 0
    }
    pub fn watch(&self) -> watch::Receiver<usize> {
        self.0.subscribe()
    }
    pub async fn none(&self) {
        let _ = self.watch().wait_for(|n| *n == 0).await;
    }
}
pub(super) struct One(Count);
impl Drop for One {
    fn drop(&mut self) {
        self.0.0.send_modify(|n| *n -= 1);
    }
}
/// One connection that another computer opened. Whatever ends it, the end is
/// known at once and not only after a silence.
#[derive(Clone)]
pub(super) struct Incoming {
    pub engine: Engine,
    pub number: Arc<Number>,
}
pub(super) struct Number {
    engine: Engine,
    pub value: u64,
    _open: One,
}
impl Incoming {
    pub fn new(engine: &Engine) -> Self {
        let number = Number {
            engine: engine.clone(),
            value: engine.lines.numbers.fetch_add(1, Ordering::Relaxed),
            _open: engine.lines.open(),
        };
        Self {
            engine: engine.clone(),
            number: Arc::new(number),
        }
    }
}
impl Drop for Number {
    fn drop(&mut self) {
        if let Err(error) = self.engine.detached(self.value) {
            eprintln!("Could not note the end of a contact: {error}");
        }
    }
}

fn setting(name: &str, id: Id) -> String {
    format!("{name}/{:032x}", u128::from_be_bytes(id))
}

impl Engine {
    pub(super) fn line<T>(&self, id: Id, change: impl FnOnce(&mut Line) -> T) -> T {
        let mut all = self
            .lines
            .all
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        change(all.entry(id).or_default())
    }
    pub(super) fn recall(&self, peer: &Peer) -> Result<()> {
        let local = self.folder.local()?;
        let reach = local.get::<Reach>(&setting("reach", peer.id))?;
        let sent = local.get::<(i64, u64)>(&setting("sent", peer.id))?;
        let mut contacts = local.contacts(peer.id)?.into_iter();
        let last = contacts.find(|c| c.result != "offline");
        let left = last.and_then(|c| {
            matches!(c.result.as_str(), "closed" | "restarting")
                .then_some((c.ended, c.result == "restarting"))
        });
        self.line(peer.id, |l| {
            l.about.reach = reach.unwrap_or_default();
            l.about.left = left;
            l.about.difference = peer.difference;
            *l.cadence.traffic() = sent.unwrap_or_default();
        });
        Ok(())
    }
    /// The stored choice about the steps of sessions. The live record looks
    /// different with it, although no session did anything.
    pub(super) fn choose_words(&self, on: bool) {
        if self.words.swap(on, Ordering::AcqRel) != on {
            self.lines.every(|_, l| l.cadence.word());
            self.lines.changed();
        }
    }
    pub(super) fn hurry(&self, id: Option<Id>) {
        self.lines.every(|line, l| {
            if id.is_none_or(|id| id == *line) {
                l.cadence.hurry();
            }
        });
        self.lines.changed();
    }
    /// `Sync now` and `Compare`: the other side does not wait either.
    pub(super) fn sync(&self, id: Option<Id>) {
        self.lines.every(|line, l| {
            if id.is_none_or(|id| id == *line) {
                l.hurry = true;
            }
        });
        self.hurry(id);
        self.lines.redial();
    }

    /// Every message says who this computer is, if that is new, and what it is
    /// like. Only for a message that is sent right after it.
    pub(super) fn compose(&self, peer: &Peer, packet: Packet) -> Packet {
        let me = self.introduction();
        let words = self.words.load(Ordering::Acquire);
        let live = self.live.sending(peer.id, words);
        let watched = {
            let seen = self.watched();
            Watched {
                page: seen.watched.page,
                session: seen
                    .watched
                    .session
                    .filter(|_| seen.homes.contains(&peer.book)),
            }
        };
        let problem = self.problems();
        let mut header = packet::Header {
            v: VERSION,
            app: env!("CARGO_PKG_VERSION").into(),
            time: now(),
            watched,
            problem,
            now_have: self.live.position(peer.id, words),
            ..packet.header
        };
        self.line(peer.id, |l| {
            if l.introduced.as_ref() != Some(&me) {
                header.introduction = Some(me.clone());
                l.introduced = Some(me);
            }
            if l.reach != l.about.reach.out {
                header.reach = l.about.reach.out;
                l.reach = l.about.reach.out;
            }
            if let Some(message) = live
                && (message.is_news() || l.now.is_none_or(|at| at.elapsed() >= FRESH))
            {
                header.now = Some(message);
                l.now = Some(Instant::now());
            }
            header.missed.clone_from(&l.about.missed);
            l.missed = !l.about.missed.is_empty();
            header.hurry = std::mem::take(&mut l.hurry);
            l.cadence.spoken();
        });
        Packet {
            header,
            page: packet.page,
        }
    }

    /// Everything that a message says besides records. True when a page has to
    /// show something new.
    pub(super) fn absorb(
        &self,
        peer: &Peer,
        header: &packet::Header,
        difference: Option<i64>,
    ) -> Result<bool> {
        self.contacts().heard.insert(peer.id, Instant::now());
        let mut changed = false;
        if let Some(me) = &header.introduction {
            changed |= self.introduced(peer, me)?;
        }
        let (update, session) = self.line(peer.id, |l| {
            if std::mem::take(&mut l.missed) {
                l.about.missed.clear();
            }
            if !header.missed.is_empty() {
                l.about.theirs.clone_from(&header.missed);
            }
            let mut set = false;
            let app = Some(header.app.clone());
            if l.about.app != app || l.about.unsupported {
                (l.about.app, l.about.unsupported) = (app, false);
                set = true;
            }
            if l.about.problems != header.problem {
                l.about.problems.clone_from(&header.problem);
                set = true;
            }
            if let Some(reach) = header.reach
                && l.about.reach.into != Some(reach)
            {
                l.about.reach.into = Some(reach);
                set = true;
            }
            set |= l.about.left.take().is_some();
            if let Some(difference) = difference {
                let before = l.about.clock();
                l.about.difference = Some(difference);
                set |= match (before, l.about.clock()) {
                    (Some(a), Some(b)) => a.abs_diff(b) > 5_000,
                    (a, b) => a != b,
                };
            }
            l.cadence.watch(header.watched.page);
            if header.hurry {
                l.cadence.hurry();
            }
            let session = header.watched.key();
            let other = l.session != session;
            l.session = session;
            (set, other)
        });
        if update {
            self.keep(peer.id)?;
        }
        if session {
            self.wake.notify_one();
        }
        self.lines.changed();
        Ok(changed || update)
    }
    pub(super) fn hear(&self, peer: &Peer, header: &mut packet::Header) -> bool {
        self.live.hear(peer.id);
        let before = self.attention();
        let words = self.words.load(Ordering::Acquire);
        let times = [header.time, now()];
        self.live
            .receive(peer.id, times, header.now.take(), header.now_have, words);
        self.attention() != before
    }
    /// Since when each session of the other computers needs the user.
    pub(super) fn attention(&self) -> Vec<i64> {
        let mut all: Vec<i64> = self
            .live
            .heard(now())
            .into_iter()
            .filter(|computer| !computer.stale)
            .flat_map(|computer| computer.sessions)
            .filter_map(|record| record.asks())
            .collect();
        all.sort_unstable();
        all
    }
    fn introduced(&self, peer: &Peer, me: &Introduction) -> Result<bool> {
        let new = Peer {
            addresses: me.addresses.clone(),
            port: me.port,
            name: if me.hostname {
                me.name.clone()
            } else {
                peer.name.clone()
            },
            system: me.system.clone(),
            ..peer.clone()
        };
        if new.validate().is_err() {
            // A later app can have addresses that this one cannot use.
            return Ok(false);
        }
        let changed = self.folder.local()?.readdress(&new)?;
        if changed {
            let mut peers = self
                .peers
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(p) = peers.iter_mut().find(|p| p.id == peer.id) {
                (p.addresses, p.port, p.name, p.system) =
                    (new.addresses, new.port, new.name, new.system);
            }
        }
        Ok(changed)
    }
    fn keep(&self, id: Id) -> Result<()> {
        let reach = self.line(id, |l| l.about.reach);
        let local = self.folder.local();
        self.stored(local.and_then(|db| db.set(&setting("reach", id), &reach)))?;
        Ok(())
    }
    /// A full disk ends no connection. The other side hears about it.
    fn stored<T>(&self, result: Result<T>) -> Result<Option<T>> {
        match result {
            Ok(value) => Ok(Some(value)),
            Err(error) if self.writer.health.full(&error) => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub(super) fn tried(&self, peer: &Peer, failed: Option<&link::Unreachable>) -> Result<()> {
        let at = now();
        let changed = self.line(peer.id, |l| {
            let before = l.about.reach.out;
            if let Some(failed) = failed {
                let tried = failed.tried.iter().map(|(address, reason)| Missed {
                    at,
                    address: address.clone(),
                    reason: *reason,
                });
                l.about.missed.extend(tried);
                let extra = l.about.missed.len().saturating_sub(TRIED);
                l.about.missed.drain(..extra);
                if failed.silent() {
                    l.about.reach.out = Some(Try {
                        denied: failed.denied(),
                        ..Try::new(false)
                    });
                }
            } else {
                l.about.reach.out = Some(Try::new(true));
            }
            let state = |t: Option<Try>| t.map(|t| (t.works, t.denied));
            state(before) != state(l.about.reach.out)
        });
        if changed {
            self.keep(peer.id)?;
        }
        Ok(())
    }
    /// The called computer tries the other way, and tells the result.
    pub(super) async fn probe(&self, peer: &Peer) -> Result<()> {
        let result = self.dial(peer).await;
        self.line(peer.id, |l| {
            let denied = l.about.reach.out.is_some_and(|out| out.denied);
            let out = Try {
                denied: denied && result.is_err(),
                ..Try::new(result.is_ok())
            };
            l.about.reach.out = Some(out);
            l.about.reach.probed = Some(out.at);
            // A failed check is no missed contact.
            l.about.missed.clear();
            l.cadence.word();
        });
        self.keep(peer.id)?;
        self.lines.changed();
        self.announce().await
    }

    /// A connection that stays open is one row. It is also one when both
    /// computers call at the same time.
    pub(super) fn begin(&self, peer: &Peer, caller: bool, address: &str) -> Result<()> {
        if self.line(peer.id, |l| l.log.is_some() && !l.incoming.is_empty()) {
            return self.write(peer.id, |log| {
                log.contact.caller = caller;
                log.contact.address = address.into();
                true
            });
        }
        self.end(peer.id, "interrupted")?;
        let contact = Contact {
            peer: peer.id,
            began: now(),
            ended: now(),
            caller,
            address: address.into(),
            rows_in: 0,
            rows_out: 0,
            bytes_in: 0,
            bytes_out: 0,
            difference: None,
            result: "connected".into(),
        };
        let row = self.write_row(None, &contact, true)?;
        let saved = Instant::now();
        self.line(peer.id, |l| {
            (l.offline, l.about.left) = (None, None);
            l.log = Some(Log {
                row,
                contact,
                saved,
            });
            // Everything that could not be said since the last contact.
            l.cadence.hurry();
        });
        Ok(())
    }
    fn write_row(&self, row: Option<i64>, contact: &Contact, reached: bool) -> Result<Option<i64>> {
        let local = self.folder.local();
        self.stored(local.and_then(|mut db| db.record(row, contact, reached)))
    }
    pub(super) fn count(&self, id: Id, rows: (i64, i64), bytes: (usize, usize)) {
        self.line(id, |l| {
            if let Some(log) = &mut l.log {
                log.contact.rows_in += rows.0;
                log.contact.rows_out += rows.1;
                log.contact.bytes_in += bytes.0 as i64;
                log.contact.bytes_out += bytes.1 as i64;
            }
        });
    }
    /// The state of the contact that goes on. Written down at once only when it changed.
    pub(super) fn note(&self, id: Id, result: &str) -> Result<()> {
        self.write(id, |log| {
            let new = log.contact.result != result;
            log.contact.result = result.into();
            new
        })
    }
    /// This side called and stopped. The contact goes on when the other one called too.
    pub(super) fn turned(&self, id: Id) -> Result<()> {
        if self.line(id, |l| l.incoming.is_empty()) {
            return self.end(id, "interrupted");
        }
        self.line(id, Line::reintroduce);
        self.lines.changed();
        self.write(id, |log| {
            log.contact.caller = false;
            log.contact.address.clear();
            true
        })
    }
    pub(super) fn tick(&self, id: Id) -> Result<()> {
        self.write(id, |_| false)
    }
    fn write(&self, id: Id, change: impl FnOnce(&mut Log) -> bool) -> Result<()> {
        let due = self.line(id, |l| {
            let difference = l.about.difference;
            let log = l.log.as_mut()?;
            if !change(log) && log.saved.elapsed() < NOTE {
                return None;
            }
            log.saved = Instant::now();
            log.contact.ended = now();
            log.contact.difference = difference;
            Some((log.row, log.contact.clone(), *l.cadence.traffic()))
        });
        if let Some((row, contact, sent)) = due {
            let row = self.store(id, row, &contact, sent)?;
            self.line(id, |l| {
                if let Some(log) = &mut l.log {
                    log.row = row;
                }
            });
        }
        Ok(())
    }
    fn store(
        &self,
        id: Id,
        row: Option<i64>,
        contact: &Contact,
        sent: (i64, u64),
    ) -> Result<Option<i64>> {
        let row = self.write_row(row, contact, true)?.or(row);
        if sent.1 > 0 {
            let local = self.folder.local();
            self.stored(local.and_then(|db| db.set(&setting("sent", id), &sent)))?;
        }
        Ok(row)
    }
    pub(super) fn end(&self, id: Id, result: &str) -> Result<()> {
        let due = self.line(id, |l| {
            let mut log = l.log.take()?;
            log.contact.ended = now();
            log.contact.difference = l.about.difference;
            log.contact.result = result.into();
            Some((log.row, log.contact, *l.cadence.traffic()))
        });
        if let Some((row, contact, sent)) = due {
            self.store(id, row, &contact, sent)?;
        }
        Ok(())
    }
    /// Nobody answered. Attempts one after the other are one row.
    pub(super) fn missing(&self, peer: &Peer) -> Result<()> {
        let (row, contact) = self.line(peer.id, |l| match l.offline.take() {
            Some((row, contact)) => (
                row,
                Contact {
                    ended: now(),
                    ..contact
                },
            ),
            None => (
                None,
                Contact {
                    peer: peer.id,
                    began: now(),
                    ended: now(),
                    caller: true,
                    address: String::new(),
                    rows_in: 0,
                    rows_out: 0,
                    bytes_in: 0,
                    bytes_out: 0,
                    difference: None,
                    result: "offline".into(),
                },
            ),
        });
        let row = self.write_row(row, &contact, false)?.or(row);
        self.line(peer.id, |l| l.offline = Some((row, contact)));
        Ok(())
    }

    pub(super) fn is_away(&self, id: Id) -> bool {
        self.line(id, |l| l.about.left.is_some())
    }
    pub(super) async fn leave(&self, bye: Bye) {
        self.lines.leave(bye).await;
        for peer in self.peers() {
            if let Err(error) = self.end(peer.id, "left") {
                eprintln!("Could not note the end of a contact: {error}");
            }
        }
    }

    /// The other computer called, on either of its two connections.
    pub(super) fn called(&self, peer: &Peer, number: u64, header: &packet::Header) -> Result<bool> {
        let (new, open) = self.line(peer.id, |l| {
            let before = l.connected();
            let question = l.incoming.entry(number).or_default();
            if header.wait && question.replace(Instant::now()).is_some() {
                // It asks again only when nothing went wrong since the first question.
                l.failures = 0;
            }
            if header.introduction.is_some() {
                l.forget();
            }
            let new = l.log.is_none();
            let joined = l.connected() != before;
            let into = &mut l.about.reach.into;
            let open = !into.is_some_and(|t| t.works);
            if open {
                *into = Some(Try::new(true));
            }
            (new, open || joined)
        });
        if new {
            self.begin(peer, false, "")?;
        }
        if open {
            self.keep(peer.id)?;
        }
        Ok(new || open)
    }
    fn detached(&self, number: u64) -> Result<()> {
        let mut ended = None;
        self.lines.every(|id, l| {
            if l.incoming.remove(&number).is_some() && l.incoming.is_empty() {
                if l.calling || l.dialing {
                    l.reintroduce();
                } else {
                    ended = Some(*id);
                }
            }
        });
        self.lines.changed();
        match ended {
            // The end of the app writes its own.
            Some(id) if self.lines.leaving().is_none() => self.end(id, "interrupted"),
            _ => Ok(()),
        }
    }
    pub(super) fn left(&self, peer: &Peer, bye: &Bye) -> Result<()> {
        self.line(peer.id, |l| {
            l.incoming.clear();
            l.about.left = Some((now(), *bye == Bye::Restarting));
        });
        // Its rows are old from here on, and nothing there needs the user.
        self.live.bye(peer.id);
        self.contacts().heard.remove(&peer.id);
        self.end(peer.id, bye.code())?;
        self.lines.changed();
        // Its history now comes from any computer that has it.
        self.wake.notify_one();
        Ok(())
    }
}
