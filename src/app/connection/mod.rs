//! The resident owns one network runtime. All changes to a history pass
//! through the collector's queue, never across a socket wait.
mod cadence;
mod claim;
mod line;
pub(crate) mod live;
pub(in crate::app) mod machine;
mod news;
mod packet;
mod runtime;
mod settings;
mod state;
mod wait;
pub(crate) use settings::{brake, problems};
use super::link::{self, Access, Handler, Invitation, Key, raw};
use crate::{
    history::{
        Folder,
        facts::{Choice, choices},
        follow,
        local::{Contact, Id, Peer, computer_name, hostname},
        write::queue::{Queue, Trouble, Worker},
    },
    infra::{now, paths::Paths, platform},
};
use anyhow::{Context, Result, bail, ensure};
use cadence::{Cadence, Due};
use claim::{Claim, Held, Identity, Own, Side, Verdict};
use line::{Count, Incoming, Lines};
use packet::Packet;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use state::{Bye, Introduction, Missed, Problem, Try, Watched};
use std::{
    collections::BTreeMap,
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use tokio::sync::{Notify, mpsc as channel, watch};
use wait::today;

type Publish = Arc<dyn Fn(Value) + Send + Sync>;
struct Command {
    op: String,
    data: Value,
    answer: mpsc::SyncSender<Result<Value>>,
}
pub struct Service {
    live: Arc<live::Live>,
    tx: Option<channel::Sender<Command>>,
    /// Dropped with `tx`. A command that waits for another computer ends with it.
    life: Option<watch::Sender<()>>,
    task: Option<JoinHandle<()>>,
    _worker: Option<Worker>,
    updates: Option<std::sync::Mutex<mpsc::Receiver<()>>>,
    restarting: Arc<AtomicBool>,
}
impl Drop for Service {
    fn drop(&mut self) {
        self.tx.take();
        self.life.take();
        if let Some(task) = self.task.take() {
            let _ = task.join();
        }
    }
}
impl Service {
    /// Standalone resident for an isolated pair of test homes.
    pub fn new(paths: Paths) -> Result<Self> {
        let writer = Arc::new(Queue::default());
        let lease = Folder::new(&paths.state)?.lease()?;
        let worker = writer
            .start(paths.clone(), lease, |_| {})
            .context("Cannot open history writer")?;
        let (send, receive) = mpsc::sync_channel(1);
        let mut service = Self::attach(
            paths,
            writer,
            Arc::new(move |_| {
                let _ = send.try_send(());
            }),
        )?;
        service.updates = Some(std::sync::Mutex::new(receive));
        service._worker = Some(worker);
        Ok(service)
    }
    pub(crate) fn attach(paths: Paths, writer: Arc<Queue>, publish: Publish) -> Result<Self> {
        let folder = Folder::new(&paths.state)?;
        let (tx, rx) = channel::channel(16);
        let (life, alive) = watch::channel(());
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let live = Arc::new(live::Live::new(writer.changed.clone()));
        let network = live.clone();
        let restarting = Arc::<AtomicBool>::default();
        let again = restarting.clone();
        let task = thread::Builder::new().name("link".into()).spawn(move || {
            rt.block_on(runtime::run(
                paths,
                folder,
                writer,
                publish,
                (rx, alive),
                network,
                again,
            ));
        })?;
        Ok(Self {
            live,
            tx: Some(tx),
            life: Some(life),
            task: Some(task),
            _worker: None,
            updates: None,
            restarting,
        })
    }
    /// Another copy of the app takes over. Other computers hear that this one is
    /// back in a moment, and not that it is closed.
    pub(crate) fn restarting(&self) {
        self.restarting.store(true, Ordering::Release);
    }
    /// Isolated control clients can wait for the resident's next status
    /// without a polling loop or keeping a read transaction open.
    pub fn wait_for_change(&self, remaining: Duration) -> Result<()> {
        self.updates
            .as_ref()
            .context("This host publishes its own status")?
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .recv_timeout(remaining)
            .context("No computer update in time")?;
        Ok(())
    }
    pub(crate) fn live(&self) -> &live::Live {
        &self.live
    }
    pub fn command(&self, op: &str, data: Value) -> Result<Value> {
        self.within(Duration::from_secs(45), op, data)
    }
    pub(crate) fn within(&self, limit: Duration, op: &str, data: Value) -> Result<Value> {
        let (answer, rx) = mpsc::sync_channel(1);
        self.tx
            .as_ref()
            .context("Network stopped")?
            .try_send(Command {
                op: op.to_owned(),
                data,
                answer,
            })
            .map_err(|_| anyhow::anyhow!("Computer service is busy or stopped"))?;
        rx.recv_timeout(limit)
            .context("No response from computer service")?
    }
}

/// A computer that answered within this time is connected.
const NEAR: Duration = Duration::from_secs(60);
/// The generation and number of each holder with a later state of the own book.
type Holders = BTreeMap<Id, (i64, i64)>;
/// Contact state expires on restart.
#[derive(Default)]
struct Contacts {
    heard: BTreeMap<Id, Instant>,
    owners: BTreeMap<Id, Id>,
    /// They wait for the highest one to answer since then.
    failing: Option<(Instant, Holders)>,
    /// The other copy that each book here is apart from, and whether that is certain.
    apart: BTreeMap<Id, (Id, follow::Apart, bool)>,
}
/// This computer was told that its key is removed.
struct Notice {
    key: Id,
    peer: Id,
    name: Option<String>,
    removal: link::Removal,
}

/// What the user looks at here, and the computers that the open session is from.
#[derive(Clone, Default)]
struct Seen {
    watched: Watched,
    homes: Vec<Id>,
}

#[derive(Default)]
struct Known {
    list: Vec<Problem>,
    /// Since when nothing is collected, as it is written down. Not read yet: none.
    stopped: Option<Option<i64>>,
}

#[derive(Clone)]
struct Engine {
    live: Arc<live::Live>,
    folder: Folder,
    key: Key,
    hint: Id,
    writer: Arc<Queue>,
    port: u16,
    peers: Arc<RwLock<Vec<Peer>>>,
    removed: Arc<RwLock<BTreeMap<Id, link::Removal>>>,
    contacts: Arc<Mutex<Contacts>>,
    notices: channel::UnboundedSender<Notice>,
    invitation: Arc<RwLock<Option<Invitation>>>,
    /// Pairings that another computer finished with the code, until they are stored.
    saves: Count,
    watched: Arc<Mutex<Seen>>,
    /// The stored choice whether the steps of sessions are shown elsewhere.
    words: Arc<AtomicBool>,
    introduction: Arc<RwLock<Introduction>>,
    problems: Arc<Mutex<Known>>,
    lines: Arc<Lines>,
    wake: Arc<Notify>,
    publish: Publish,
}

impl Engine {
    fn peers(&self) -> Vec<Peer> {
        self.peers
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
    fn trusted(&self, public: &[u8]) -> Result<Peer> {
        self.peers()
            .into_iter()
            .find(|p| p.public == public)
            .context("Unknown computer")
    }
    fn invitation(&self) -> Option<Invitation> {
        self.invitation
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
            .filter(Invitation::active)
    }
    fn cancel(&self) {
        if let Some(invite) = self
            .invitation
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
        {
            invite.cancel();
        }
    }
    fn watched(&self) -> Seen {
        self.watched
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
    fn introduction(&self) -> Introduction {
        self.introduction
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
    fn move_to(&self, addresses: Vec<String>) {
        self.introduction
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .addresses = addresses;
    }
    fn problems(&self) -> Vec<Problem> {
        self.problems
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .list
            .clone()
    }
    fn diagnose(&self) -> Result<Vec<Problem>> {
        const STOPPED: &str = "stopped";
        let time = now();
        let state = self.writer.health.read();
        let mut known = self
            .problems
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut stopped = None;
        if state.told {
            // It can have been stopped for longer than the app runs.
            let before = match known.stopped {
                Some(before) => before,
                None => self.folder.local()?.get(STOPPED)?,
            };
            let since = state.stopped.map(|at| before.unwrap_or(at));
            if since != before {
                let local = self.folder.local()?;
                match since {
                    Some(at) => local.set(STOPPED, &at)?,
                    None => local.clear(STOPPED)?,
                }
            }
            known.stopped = Some(since);
            stopped = since;
        }
        let list = Problem::of(&state, stopped, time);
        known.list.clone_from(&list);
        Ok(list)
    }
    /// The own history cannot be read or written at the moment.
    fn ailing(&self) -> bool {
        let state = self.writer.health.read();
        state.ended.is_some() || state.full(now()).is_some()
    }
    fn contacts(&self) -> std::sync::MutexGuard<'_, Contacts> {
        self.contacts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    /// Books whose own computers are connected to this one.
    fn near(&self) -> Vec<Id> {
        let contacts = self.contacts();
        self.peers()
            .iter()
            .filter(|p| {
                contacts
                    .heard
                    .get(&p.id)
                    .is_some_and(|t| t.elapsed() < NEAR)
            })
            .map(|p| p.book)
            .collect()
    }
    /// Books of which another copy went a way of its own, while nobody hears their owner.
    fn apart(&self) -> Vec<Id> {
        let near = self.near();
        let contacts = self.contacts();
        let certain = contacts.apart.iter().filter(|(_, (.., certain))| *certain);
        let books = certain.map(|(book, _)| *book);
        books.filter(|book| !near.contains(book)).collect()
    }
    fn own(&self) -> Result<Own> {
        Ok(Own {
            key: raw(self.key.public())?,
            hint: self.hint,
        })
    }
    async fn bind(&self) -> Result<()> {
        let own = self.own()?;
        self.writer
            .request(move |index| {
                let db = &index.writer.db;
                if claim::unsettled(db, &own.key)? {
                    follow::tables_db(db)
                } else {
                    follow::bind_db(db, own.key)
                }
            })
            .await
    }
    async fn update(&self) -> Result<()> {
        let mut store = self.folder.local()?;
        let known = store.peers()?;
        let before: Vec<Id> = known.iter().map(|p| p.id).collect();
        let own = self.own()?;
        let (allowed, removed, name, words) = self
            .writer
            .request(move |index| {
                let db = &index.writer.db;
                let mut list = Vec::new();
                for peer in known {
                    if choices::read(db, Choice::Removed, &peer.id)?.is_none() {
                        list.push(peer);
                    }
                }
                let ids: Vec<Id> = list.iter().map(|p| p.id).collect();
                if Claim::read(db)?.is_some_and(|claim| claim.abandoned(&ids)) {
                    index.writer.maintain_history(true)?;
                    own.forsake(&index.writer.db, !ids.is_empty())?;
                    index.release()?;
                }
                let db = &index.writer.db;
                let removed = removals(db, &list)?;
                let name = hostname(db)?;
                // Relay the owner's hostname through the existing history channel, only
                // after ownership is settled. Never rename the source of a copied book.
                if !list.is_empty() && !own.held_back(db)? {
                    let uid: Id =
                        db.query_row("SELECT uid FROM book WHERE id=1", [], |r| r.get(0))?;
                    if choices::published_name(db, &uid)?.as_ref() != Some(&name) {
                        let tx = db.unchecked_transaction()?;
                        choices::decide(&tx, Choice::Name, &uid, json!(name))?;
                        tx.commit()?;
                    }
                }
                let words = choices::read(db, Choice::LiveWords, b"")? == Some(json!(true));
                Ok((ids, removed, name, words))
            })
            .await?;
        self.choose_words(words);
        {
            let mut intro = self
                .introduction
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if intro.name != name {
                intro.name = name;
                drop(intro);
                self.lines.every(|_, line| line.cadence.word());
                self.lines.changed();
                self.wake.notify_one();
            }
        }
        // Pairings and announcements can arrive while the writer is busy.
        // Apply its removal decisions to the latest peer rows, never the old names.
        let mut peers = Vec::new();
        for p in store.peers()? {
            if before.contains(&p.id) && !allowed.contains(&p.id) {
                store.remove(p.id, None)?;
            } else {
                peers.push(p);
            }
        }
        *self
            .removed
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = removed;
        peers.sort_by_key(|p| p.id);
        let shown = self.peers();
        for peer in &peers {
            if !shown.iter().any(|known| known.id == peer.id) {
                self.recall(peer)?;
            }
        }
        let same = shown.iter().map(|p| p.id).eq(peers.iter().map(|p| p.id));
        *self
            .peers
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = peers;
        if !same {
            // Whoever waits for an answer from here hears of its removal at once.
            self.lines.changed();
        }
        Ok(())
    }
    async fn statements(&self) -> Result<Value> {
        let books = self.books().await?;
        let heard = self.contacts().heard.clone();
        let mut peers = Vec::new();
        for peer in self.peers() {
            let heard = heard
                .get(&peer.id)
                .map(|at| now() - at.elapsed().as_millis() as i64)
                .or(peer.received);
            let mut view = serde_json::to_value(&peer)?;
            view["link"] = self.line(peer.id, |l| l.about.view(l.connected(), heard, peer.paired));
            peers.push(view);
        }
        settings::statements(
            &self.folder,
            json!({"peers":peers,"books":books,"port":self.port,
                "problems":self.problems(),"attention":self.attention(),"ahead":self.apart()}),
        )
    }
    async fn announce(&self) -> Result<()> {
        if let Err(error) = self.update().await
            && !self.ailing()
        {
            return Err(error);
        }
        self.tell().await
    }
    async fn tell(&self) -> Result<()> {
        let status = self.statements().await?;
        self.live.retain(&self.peers(), status["liveWords"] == true);
        (self.publish)(status);
        Ok(())
    }
    /// Who this computer is and whose history it holds. Leaves only after proof
    /// of the one-time code.
    async fn describe(&self) -> Result<Identity> {
        let own = self.own()?;
        let near = self.near();
        let peers = self.peers();
        let local = self.folder.local_snapshot()?.context("No peer store")?;
        let (side, name, words, copies) = self
            .writer
            .request(move |index| {
                let db = &index.writer.db;
                let side = Side::read(db, own.key, own.hint, vec![])?;
                let mut copies = Vec::new();
                for h in follow::have_db(db)? {
                    if h.original || h.book == side.book {
                        continue;
                    }
                    let end = follow::end_db(db, h.book)?;
                    copies.push((
                        h.book,
                        h.owner,
                        h.life,
                        choices::published_name(db, &h.book)?,
                        end,
                    ));
                }
                let words = choices::read(db, Choice::LiveWords, b"")?;
                Ok((
                    side.clone(),
                    hostname(db)?,
                    words.and_then(|v| v.as_bool()),
                    copies,
                ))
            })
            .await?;
        let mut holds = Vec::new();
        for (book, owner, life, name, end) in copies {
            let peer = peers.iter().find(|p| p.book == book);
            let machine = local.machine(book)?;
            holds.push(Held {
                book,
                owner,
                life,
                name: peer
                    .map(|p| p.name.clone())
                    .or(name)
                    .unwrap_or_else(|| "another computer".into()),
                system: peer
                    .map(|p| p.system.clone())
                    .or_else(|| machine.as_ref().map(|m| m.system.clone()))
                    .unwrap_or_default(),
                hint: machine.and_then(|m| m.hint),
                connected: near.contains(&book),
                seen: peer
                    .and_then(|p| p.received)
                    .or(end)
                    .or(peer.map(|p| p.paired)),
            });
        }
        holds.sort_by_key(|h| std::cmp::Reverse(h.seen));
        holds.truncate(claim::HELD);
        Ok(Identity {
            hint: Some(self.hint),
            name,
            hostname: true,
            system: std::env::consts::OS.into(),
            book: side.book,
            port: self.port,
            addresses: addresses()?,
            owner: side.owner,
            life: side.life,
            shared: side.shared,
            leaving: side.leave.is_some(),
            words,
            holds,
            refused: None,
        })
    }
    async fn judge(&self, public: &[u8], other: &Identity, typed: bool) -> Result<Verdict> {
        let (own, near, key, other) = (self.own()?, self.near(), raw(public)?, other.clone());
        self.writer
            .request(move |index| {
                let side = Side::read(&index.writer.db, own.key, own.hint, near)?;
                Ok(claim::decide(&side, &other, key, typed))
            })
            .await
    }
    async fn save(&self, public: Vec<u8>, data: Identity, typed: bool) -> Result<()> {
        raw(&public)?;
        ensure!(
            self.key.public() != public,
            "Cannot pair a computer with itself"
        );
        let id = link::fingerprint(&public);
        ensure!(
            crate::history::local::valid_name(&data.name),
            "Invalid computer name"
        );
        let verdict = self.judge(&public, &data, typed).await?;
        let own = self.own()?;
        let other = data.clone();
        self.writer
            .request(move |index| {
                ensure!(
                    choices::read(&index.writer.db, Choice::Removed, &id)?.is_none(),
                    "Pair with a fresh key"
                );
                index.writer.maintain_history(true)?;
                own.settle(&index.writer.db, verdict, &other, id)
            })
            .await?;
        let mut local = self.folder.local()?;
        local.describe(
            id,
            &crate::history::local::Machine {
                hint: data.hint,
                system: data.system.clone(),
            },
        )?;
        local.pair(&Peer {
            id,
            public,
            book: data.book,
            name: data.name,
            system: data.system,
            addresses: data.addresses,
            port: data.port,
            paired: now(),
            last_address: None,
            caller: None,
            received: None,
            difference: None,
        })?;
        local.clear(settings::REMOVED)?;
        self.contacts().owners.remove(&id);
        self.announce().await?;
        self.hurry(None);
        self.wake.notify_one();
        Ok(())
    }
    async fn set(&self, choice: Choice, subject: Vec<u8>, value: Value) -> Result<()> {
        settings::edit(&self.writer, choice, subject, value).await?;
        self.wake.notify_one();
        Ok(())
    }
}

fn removals(db: &rusqlite::Connection, peers: &[Peer]) -> Result<BTreeMap<Id, link::Removal>> {
    let own: Id = db.query_row("SELECT uid FROM book WHERE id=1", [], |r| r.get(0))?;
    // Keep books in the outer loop so each lookup uses the (book, kind, key) index.
    let prefix = Choice::Removed as u8;
    let ids = db
        .prepare_cached(
            "SELECT DISTINCT substr(r.key,2) FROM book b CROSS JOIN record r ON b.id=r.book
             WHERE b.role IN(1,2,4) AND r.kind=? AND r.key>=? AND r.key<?
               AND length(r.key)=17 AND r.body IS NOT NULL",
        )?
        .query_map(
            rusqlite::params![
                crate::history::facts::Kind::Choice as i64,
                [prefix],
                [prefix + 1]
            ],
            |r| r.get::<_, Id>(0),
        )?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut list = BTreeMap::new();
    for id in ids {
        // One that this version cannot read counts nowhere.
        let Some((at, value)) = choices::dated(db, Choice::Removed, &id)? else {
            continue;
        };
        let mut successor = None;
        if value["until"].is_null() {
            let book: Id = serde_json::from_value(value["book"].clone())?;
            let peer = peers.iter().find(|p| p.book == book);
            successor = Some(computer_name(db, book, peer, book == own)?);
        }
        list.insert(id, link::Removal { at, successor });
    }
    Ok(list)
}

impl Engine {
    fn refusal(&self, public: &[u8]) -> Option<link::Removal> {
        self.removed
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&link::fingerprint(public))
            .cloned()
    }
}

impl Handler for Incoming {
    fn removal(&self, public: &[u8]) -> link::Removal {
        self.engine.refusal(public).unwrap_or_default()
    }
    fn access(&self, public: &[u8]) -> Access {
        if self.engine.refusal(public).is_some() {
            Access::Removed
        } else if self.engine.trusted(public).is_ok() {
            Access::Known
        } else {
            Access::Unknown
        }
    }
    fn invitation(&self) -> Option<Invitation> {
        self.engine.invitation()
    }
    async fn identity(&self) -> Result<Value> {
        Ok(serde_json::to_value(self.engine.describe().await?)?)
    }
    async fn paired(&self, public: Vec<u8>, identity: Value) -> Result<()> {
        // First of all, because the code counts as used by now and keeps no listener any more.
        let _save = self.engine.saves.one();
        let mut data = Identity::received(identity)?;
        if let Some(removal) = data.refused.take() {
            // The key was removed while this computer was off.
            let _ = self.engine.notices.send(Notice {
                key: self.engine.key.id(),
                peer: link::fingerprint(&public),
                name: Some(data.name),
                removal,
            });
            bail!("A new local connection key is required");
        }
        self.engine.save(public, data, false).await
    }
    async fn exchange(&self, public: Vec<u8>, bytes: Vec<u8>) -> Result<Vec<u8>> {
        self.engine.serve(self.number.value, &public, &bytes).await
    }
}

impl Engine {
    async fn serve(&self, number: u64, public: &[u8], bytes: &[u8]) -> Result<Vec<u8>> {
        let peer = self.trusted(public)?;
        let arrived = now();
        let mut request = Packet::decode(bytes)?;
        match request.header.bye.take() {
            Some(Bye::Removed(removal)) => {
                let _ = self.notices.send(Notice {
                    key: self.key.id(),
                    peer: peer.id,
                    name: None,
                    removal,
                });
                return self.compose(&peer, Packet::default()).encode();
            }
            Some(bye) => {
                self.left(&peer, &bye)?;
                self.announce().await?;
                return self.compose(&peer, Packet::default()).encode();
            }
            None => {}
        }
        // A call that arrives during the goodbye must not look like a running app.
        if let Some(bye) = self.lines.leaving() {
            let mut packet = Packet::default();
            packet.header.bye = Some(bye);
            return self.compose(&peer, packet).encode();
        }
        let (wait, word) = (request.header.wait, request.is_word());
        ensure!(!wait || word, "Invalid waiting request");
        let mut show = self.called(&peer, number, &request.header)?;
        let difference = arrived.saturating_sub(request.header.time);
        show |= self.absorb(&peer, &request.header, Some(difference))?;
        show |= self.hear(&peer, &mut request.header);
        if show {
            self.announce().await?;
        }
        let received = request.count();
        let reply = if wait {
            self.hold(&peer).await?
        } else if word {
            Packet::default()
        } else {
            match self.send(public, Some(request)).await {
                Ok(reply) => reply,
                Err(error) if !self.ailing() => return Err(error),
                // The other side hears why, and asks again later.
                Err(_) => {
                    self.line(peer.id, |l| l.cadence.postpone(Instant::now()));
                    Packet::default()
                }
            }
        };
        let reply = self.compose(&peer, reply);
        let out = reply.encode()?;
        self.count(peer.id, (received, reply.count()), (bytes.len(), out.len()));
        if !reply.is_word() {
            let done = reply.page.is_none() && received == 0;
            self.note(peer.id, if done { "equal" } else { "progress" })?;
            if done || received > 0 {
                self.announce().await?;
            }
        }
        Ok(out)
    }
}
fn addresses() -> Result<Vec<String>> {
    link::addresses()
}
