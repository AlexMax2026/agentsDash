//! Two standing connections per pair of computers. The caller keeps one with
//! a waiting question, which the other side answers when something is due
//! there. On the second one it asks for and sends records. No SQL snapshot
//! crosses a wait.
//!
//! ```text
//! caller                                   called
//!   wait? ------------------------------->  holds it for up to 25 s
//!         <------------ word, or "ready" --  something is due
//!   have, rows ---- other connection ---->
//!         <-------------------- have, rows   until both have everything
//! ```
use super::{
    cadence::{ANSWER, retry},
    line::SILENT,
    news::{Cursor, Reader, homes},
    *,
};
use crate::activity::reports::Record;
use std::collections::BTreeSet;

/// The side that connected last time calls first.
const FIRST: Duration = Duration::from_secs(4);
/// Between two looks at the own addresses.
const CHECK: Duration = Duration::from_secs(30);
/// A longer delay than planned means that this computer slept.
const SLEPT: i64 = 10_000;
/// How long the answer of an app that may be closing is waited for.
const LAST: Duration = Duration::from_secs(1);

enum Event {
    Due(Due),
    /// The other computer called as well, and its connection stays.
    Yield,
    Leave(Bye),
}
#[derive(Debug)]
enum End {
    Yielded,
    Slept,
    Left(Bye),
    /// This computer closes.
    Leaving,
}
impl std::fmt::Display for End {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for End {}

type Talk = Option<link::Client>;

impl Engine {
    async fn event(&self, peer: &Peer, deadline: Option<Instant>, caller: bool) -> Option<Event> {
        let mut changes = self.lines.changes();
        loop {
            changes.borrow_and_update();
            if self.trusted(&peer.public).is_err() {
                return None;
            }
            if let Some(bye) = self.lines.leaving() {
                return Some(Event::Leave(bye));
            }
            let time = Instant::now();
            let (next, called) = self.line(peer.id, |l| {
                (l.cadence.next(time, today()), l.called_until().is_some())
            });
            if caller && called && self.key.public() > peer.public.as_slice() {
                return Some(Event::Yield);
            }
            let until = match next {
                Some((at, due)) if at <= time => return Some(Event::Due(due)),
                next => next.map(|(at, _)| at).into_iter().chain(deadline).min(),
            };
            if deadline.is_some_and(|at| at <= time) {
                return None;
            }
            tokio::select! {
                _ = changes.changed() => {}
                _ = async {
                    match until {
                        Some(at) => tokio::time::sleep_until(at.into()).await,
                        None => std::future::pending().await,
                    }
                } => {}
            }
        }
    }

    /// The called side answers a waiting question.
    pub(super) async fn hold(&self, peer: &Peer) -> Result<Packet> {
        let event = self.event(peer, Some(Instant::now() + ANSWER), false).await;
        self.trusted(&peer.public)?;
        let mut packet = Packet::default();
        match event {
            Some(Event::Due(Due::Records)) => packet.header.ready = true,
            Some(Event::Leave(bye)) => packet.header.bye = Some(bye),
            _ => {}
        }
        self.tick(peer.id)?;
        Ok(packet)
    }

    /// One question and its answer on the second connection.
    async fn ask(&self, peer: &Peer, talk: &mut Talk, packet: Packet) -> Result<Packet> {
        self.trusted(&peer.public)?;
        let new = !talk.as_ref().is_some_and(link::Client::is_open);
        let client = if new {
            talk.insert(self.dial(peer).await?)
        } else {
            talk.as_mut().context("No connection")?
        };
        self.exchange(peer, client, packet, new).await
    }
    /// `first`: every connection begins with who is calling.
    async fn exchange(
        &self,
        peer: &Peer,
        client: &mut link::Client,
        packet: Packet,
        first: bool,
    ) -> Result<Packet> {
        let mut packet = self.compose(peer, packet);
        if first {
            packet.header.introduction = Some(self.introduction());
        }
        let rows = packet.count();
        let bytes = packet.encode()?;
        let sent = bytes.len();
        let start = now();
        let reply = client.exchange(bytes).await?;
        let mut packet = Packet::decode(&reply)?;
        let middle = start.saturating_add(now().saturating_sub(start) / 2);
        let difference = middle.saturating_sub(packet.header.time);
        self.count(peer.id, (packet.count(), rows), (reply.len(), sent));
        let mut show = self.absorb(peer, &packet.header, Some(difference))?;
        show |= self.hear(peer, &mut packet.header);
        if show {
            self.announce().await?;
        }
        if let Some(bye) = packet.header.bye.take() {
            bail!(End::Left(bye));
        }
        Ok(packet)
    }
    async fn word(&self, peer: &Peer, talk: &mut Talk, bye: Option<Bye>) -> Result<()> {
        let mut packet = Packet::default();
        packet.header.bye = bye;
        self.ask(peer, talk, packet).await?;
        self.tick(peer.id)
    }
    /// Asks and sends until both sides have everything that is due.
    async fn records(&self, peer: &Peer, talk: &mut Talk) -> Result<()> {
        let mut request = match self.send(&peer.public, None).await {
            Ok(packet) => packet,
            Err(error) => return self.excuse(peer, talk, error).await,
        };
        loop {
            let sent = request.page.is_some();
            let packet = self.ask(peer, talk, request).await?;
            if packet.is_word() {
                // Its history cannot be read or written now. It said why.
                self.line(peer.id, |l| l.cadence.postpone(Instant::now()));
                break;
            }
            let received = packet.page.is_some();
            request = match self.send(&peer.public, Some(packet)).await {
                Ok(packet) => packet,
                Err(error) => return self.excuse(peer, talk, error).await,
            };
            if received {
                self.note(peer.id, "progress")?;
                self.announce().await?;
            }
            if !received && !sent && request.page.is_none() {
                self.settle(peer.id);
                self.note(peer.id, "equal")?;
                break;
            }
        }
        // Without a single row there can still be a question or a comparison.
        self.announce().await
    }
    /// A full disk ends the exchange and not the connection. The other side hears why.
    async fn excuse(&self, peer: &Peer, talk: &mut Talk, error: anyhow::Error) -> Result<()> {
        if !self.ailing() {
            return Err(error);
        }
        self.line(peer.id, |l| l.cadence.postpone(Instant::now()));
        self.word(peer, talk, None).await
    }

    /// The calling side, until the connection ends.
    async fn contact(&self, peer: &Peer) -> Result<()> {
        let mut wait = self.dial(peer).await?;
        let _open = self.lines.open();
        self.line(peer.id, |l| {
            l.forget();
            l.dialing = true;
        });
        let result = async {
            // Only an answer proves that the other side takes this key.
            self.exchange(peer, &mut wait, Packet::default(), true)
                .await?;
            self.begin(peer, true, wait.address())?;
            self.line(peer.id, |l| l.calling = true);
            self.announce().await?;
            self.converse(peer, &mut wait).await
        }
        .await;
        self.line(peer.id, |l| (l.dialing, l.calling) = (false, false));
        let Err(error) = &result else { return result };
        if error.is::<link::Unsupported>() {
            self.line(peer.id, |l| l.about.unsupported = true);
        }
        match error.downcast_ref::<End>() {
            Some(End::Left(bye)) => self.left(peer, bye)?,
            Some(End::Leaving) => {}
            Some(End::Slept) => self.end(peer.id, "asleep")?,
            None if error.is::<link::Removal>() => self.end(peer.id, "removed")?,
            Some(End::Yielded) | None => self.turned(peer.id)?,
        }
        self.announce().await?;
        result
    }
    async fn converse(&self, peer: &Peer, wait: &mut link::Client) -> Result<()> {
        let mut talk = None;
        loop {
            self.trusted(&peer.public)?;
            let mut question = self.compose(peer, Packet::default());
            question.header.wait = true;
            let bytes = question.encode()?;
            let (start, mut busy, sent) = (now(), 0, bytes.len());
            let answer = wait.exchange(bytes);
            tokio::pin!(answer);
            let reply = loop {
                // The question goes out before anything else happens.
                let event = tokio::select! {
                    biased;
                    reply = &mut answer => break reply?,
                    event = self.event(peer, None, true) => event,
                };
                let begun = now();
                let done = match event {
                    Some(Event::Due(Due::Records)) => self.records(peer, &mut talk).await,
                    Some(Event::Due(Due::Word)) => self.word(peer, &mut talk, None).await,
                    Some(Event::Yield) => bail!(End::Yielded),
                    Some(Event::Leave(bye)) => {
                        self.word(peer, &mut talk, Some(bye)).await?;
                        bail!(End::Leaving);
                    }
                    None => bail!("Unknown computer"),
                };
                if let Err(error) = done {
                    // An app that closes takes no second connection. It says so on this one.
                    let reply = tokio::time::timeout(LAST, &mut answer).await;
                    if let Ok(Ok(reply)) = reply
                        && let Some(bye) = Packet::decode(&reply)?.header.bye
                    {
                        bail!(End::Left(bye));
                    }
                    return Err(error);
                }
                busy += now().saturating_sub(begun);
            };
            // The clock of the wall goes on while the computer sleeps.
            ensure!(
                now().saturating_sub(start).saturating_sub(busy)
                    < ANSWER.as_millis() as i64 + SLEPT,
                End::Slept
            );
            let mut packet = Packet::decode(&reply)?;
            self.count(peer.id, (0, 0), (reply.len(), sent));
            // An answer that waited says nothing about the other clock.
            let mut show = self.absorb(peer, &packet.header, None)?;
            show |= self.hear(peer, &mut packet.header);
            if show {
                self.announce().await?;
            }
            if let Some(bye) = packet.header.bye {
                bail!(End::Left(bye));
            }
            if packet.header.ready {
                self.records(peer, &mut talk).await?;
            }
            self.line(peer.id, |l| l.failures = 0);
            self.tick(peer.id)?;
        }
    }

    /// Keeps one computer connected, as the caller or as the called one.
    async fn follow(self, id: Id) {
        let mut redial = self.lines.redials();
        let mut changes = self.lines.changes();
        let Some(peer) = self.peers().into_iter().find(|p| p.id == id) else {
            return;
        };
        // Both sides wait after a contact that failed, whoever called. Otherwise an error that stays
        // would let each of them call as soon as the other one gave up.
        let rest = || {
            let watched = self.watched().watched.page;
            self.line(id, |l| {
                l.failures += 1;
                retry(l.failures - 1, watched, fastrand::f64())
            })
        };
        let mut pause = (peer.caller == Some(false)).then_some(FIRST);
        loop {
            // Whoever is called does nothing but look now and then.
            let mut called = false;
            while let Some(until) = self.line(id, |l| l.called_until()) {
                called = true;
                let Some(peer) = self.peers().into_iter().find(|p| p.id == id) else {
                    return;
                };
                let due = self.line(id, |l| l.about.reach.due(peer.paired, now()));
                if due && let Err(error) = self.probe(&peer).await {
                    eprintln!("Could not note the direction that works: {error}");
                }
                changes.borrow_and_update();
                tokio::select! {
                    _ = changes.changed() => {}
                    _ = tokio::time::sleep_until(until.into()) => {}
                }
                if self.lines.leaving().is_some() {
                    return;
                }
            }
            if called {
                if let Err(error) = self.lost(id).await {
                    eprintln!("Could not note the end of a contact: {error}");
                }
                pause = Some(rest());
            }
            // After a goodbye nobody is there to answer.
            let away = || self.is_away(id).then(|| retry(0, false, fastrand::f64()));
            if let Some(wait) = pause.take().or_else(away) {
                let until = tokio::time::sleep(wait);
                tokio::pin!(until);
                loop {
                    tokio::select! {
                        _ = &mut until => break,
                        _ = redial.changed() => break,
                        _ = changes.changed() => {
                            if self.line(id, |l| l.called_until()).is_some() { break }
                        }
                    }
                }
                if self.line(id, |l| l.called_until()).is_some() {
                    continue;
                }
            }
            if self.lines.leaving().is_some() {
                return;
            }
            let Some(peer) = self.peers().into_iter().find(|p| p.id == id) else {
                return;
            };
            let Err(error) = self.contact(&peer).await else {
                continue;
            };
            if self.lines.leaving().is_some() || self.trusted(&peer.public).is_err() {
                return;
            }
            match error.downcast_ref::<End>() {
                Some(End::Yielded) => continue,
                Some(End::Slept) => {
                    self.line(id, |l| l.failures = 0);
                    continue;
                }
                _ => {}
            }
            if error.is::<link::Unreachable>() {
                let noted = match self.missing(&peer) {
                    Ok(()) => self.announce().await,
                    failed => failed,
                };
                if let Err(error) = noted {
                    eprintln!("Could not note a missed contact: {error}");
                }
            }
            // `Sync now` during the failed contact still counts: it ends this pause at once, and only once.
            pause = Some(rest());
        }
    }
    /// The other computer stopped calling without a goodbye.
    async fn lost(&self, id: Id) -> Result<()> {
        self.end(id, "interrupted")?;
        self.wake.notify_one();
        self.announce().await
    }
}

/// What the last look at this computer saw.
#[derive(Default)]
struct Clerk {
    steps: Option<(bool, Vec<Record>)>,
    problems: Vec<Problem>,
    watched: Option<Watched>,
    near: Vec<Id>,
    addresses: Vec<String>,
}

fn urgent(records: &[Record]) -> BTreeSet<String> {
    records.iter().map(Record::urgency).collect()
}

impl Engine {
    /// Sorts what is new by when each computer hears it.
    async fn review(&self, clerk: &mut Clerk) -> Result<()> {
        let time = Instant::now();
        if let Some(new) = self.live.own() {
            let old = clerk.steps.replace(new.clone());
            let calls = urgent(&new.1);
            let step = match &old {
                Some(old) if old.0 == new.0 && urgent(&old.1) == calls => {
                    (*old != new).then_some(false)
                }
                _ => Some(true),
            };
            if let Some(urgent) = step {
                self.lines.every(|_, l| l.cadence.step(urgent, time));
            }
        }
        let problems = self.diagnose()?;
        if clerk.problems != problems {
            clerk.problems = problems;
            self.lines.every(|_, l| l.cadence.word());
            self.announce().await?;
        }
        let near = self.near();
        if clerk.near != near {
            clerk.near = near;
            // Who supplies the history of a third computer depends on nearby peers.
            if self.peers().len() > 1 {
                self.hurry(None);
            }
        }
        let seen = self.watched().watched;
        let turned = clerk.watched.as_ref() != Some(&seen);
        let mut readers = Vec::new();
        let peers = self.peers();
        self.lines.every(|id, l| {
            if l.connected()
                && let Some(peer) = peers.iter().find(|p| p.id == *id)
            {
                let reader = Reader {
                    book: peer.book,
                    refused: l.refused.clone(),
                    session: l.session.clone(),
                };
                readers.push((*id, l.cursor.clone(), reader));
            }
        });
        if readers.is_empty() && !turned {
            return Ok(());
        }
        let key = turned.then(|| seen.key()).flatten();
        let (found, news) = self
            .writer
            .request(move |index| {
                let db = &index.writer.db;
                let found = key.map(|key| homes(db, &key)).transpose()?;
                let mut news = Vec::new();
                for (id, cursor, reader) in readers {
                    news.push((id, Cursor::news(cursor.as_ref(), db, &reader)?));
                }
                Ok((found, news))
            })
            .await?;
        for (id, news) in news {
            self.line(id, |l| l.cadence.news(news, time));
        }
        if turned {
            let page = seen.page && !clerk.watched.as_ref().is_some_and(|old| old.page);
            self.watched
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .homes = found.unwrap_or_default();
            clerk.watched = Some(seen);
            self.lines.every(|_, l| l.cadence.word());
            if page {
                self.lines.redial();
            }
        }
        self.lines.changed();
        Ok(())
    }
}

pub(super) async fn schedule(engine: Engine) {
    let mut clerk = Clerk {
        addresses: engine.introduction().addresses,
        ..Clerk::default()
    };
    let mut active = BTreeMap::new();
    let mut tasks = tokio::task::JoinSet::new();
    let mut check = Instant::now() + Duration::from_secs(2);
    let mut planned = now() + 2_000;
    loop {
        let timer = tokio::select! {
            _ = engine.wake.notified() => false,
            _ = tokio::time::sleep_until(check.into()) => true,
        };
        if timer {
            if now().saturating_sub(planned) > SLEPT {
                engine.lines.redial();
            }
            check = Instant::now() + CHECK;
            planned = now() + CHECK.as_millis() as i64;
            if let Ok(name) = platform::hostname()
                && name != engine.introduction().name
                && let Err(error) = engine.announce().await
            {
                eprintln!("Could not refresh the hostname: {error}");
            }
            if let Ok(addresses) = addresses()
                && addresses != clerk.addresses
            {
                clerk.addresses.clone_from(&addresses);
                engine.move_to(addresses);
                engine.lines.every(|_, l| l.cadence.word());
                engine.lines.redial();
            }
        }
        if let Err(error) = engine.review(&mut clerk).await
            && !engine.ailing()
        {
            eprintln!("Could not look for something new to send: {error}");
        }
        while tasks.try_join_next().is_some() {}
        let peers = engine.peers();
        engine.lines.retain(&peers);
        active.retain(|id, job: &mut tokio::task::AbortHandle| {
            let keep = peers.iter().any(|p| p.id == *id);
            if !keep {
                job.abort();
            }
            keep && !job.is_finished()
        });
        for p in peers {
            active
                .entry(p.id)
                .or_insert_with(|| tasks.spawn(engine.clone().follow(p.id)));
        }
    }
}

pub(super) fn today() -> i64 {
    now().div_euclid(86_400_000)
}
const _: () = assert!(SILENT.as_secs() > ANSWER.as_secs());
