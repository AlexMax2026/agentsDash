//! ```text
//! needed: a paired computer, a code on screen, or a pairing that is being stored
//!   not needed any more --> part:  port closed, last answers go out, end
//!   key is given up ------> close: pairing stored first, then everything ends at once
//! ```
use super::*;
use tokio::{
    sync::watch,
    task::{JoinHandle as Task, JoinSet},
    time::{Instant as At, timeout, timeout_at},
};

/// For the last answers of a listener that nobody needs any more.
const PART: Duration = Duration::from_secs(2);
/// How long the end of the app waits for a pairing that is being stored.
const STORE: Duration = Duration::from_secs(5);
/// The whole conversation with the computer that shows the code.
const TYPING: Duration = Duration::from_secs(30);

struct Active {
    engine: Engine,
    /// It owns the port and every connection that came in there.
    listener: Task<JoinSet<()>>,
    stop: Arc<Notify>,
    schedule: Task<()>,
}
impl Active {
    fn needed(&self) -> bool {
        let engine = &self.engine;
        !engine.peers().is_empty() || engine.invitation().is_some() || engine.saves.any()
    }
    /// The port is free afterwards.
    async fn stop(&mut self) -> Option<JoinSet<()>> {
        self.engine.cancel();
        self.stop.notify_one();
        (&mut self.listener).await.ok()
    }
    /// A computer that was just removed still hears it on its own connection.
    async fn part(mut self) {
        if let Some(mut open) = self.stop().await {
            tokio::spawn(async move {
                let _ = timeout(PART, async { while open.join_next().await.is_some() {} }).await;
            });
        }
    }
    /// No connection outlives the key that it was made with.
    async fn close(mut self) {
        self.engine.cancel();
        self.engine.saves.none().await;
        self.stop().await;
    }
}
impl Drop for Active {
    fn drop(&mut self) {
        self.engine.cancel();
        self.listener.abort();
        self.schedule.abort();
    }
}

async fn reap(service: &mut Option<Active>) {
    if let Some(active) = service.take_if(|active| !active.needed()) {
        active.part().await;
    }
}

/// What a conversation of a command may not outlast.
struct Limit {
    until: At,
    /// Closed when the app goes.
    life: watch::Receiver<()>,
}
impl Limit {
    async fn hold<T>(&self, talk: impl Future<Output = Result<T>>) -> Result<T> {
        let mut life = self.life.clone();
        tokio::select! {
            result = timeout_at(self.until, talk) => {
                result.context("The other computer did not answer in time")?
            }
            _ = life.changed() => bail!("Network stopped"),
        }
    }
}

/// Everything a listener needs that outlives it.
struct Host {
    paths: Paths,
    folder: Folder,
    writer: Arc<Queue>,
    publish: Publish,
    live: Arc<live::Live>,
    notices: channel::UnboundedSender<Notice>,
    /// What the user looks at. The apps say it once, also before a pairing.
    watched: Arc<Mutex<Seen>>,
}
/// Why no listener runs although computers are paired, and when to try again.
#[derive(Default)]
struct Idle {
    problem: Option<String>,
    retry: Option<At>,
    failures: u32,
}
impl Idle {
    /// A busy port or a slow disk passes. The pairing stays.
    fn postpone(&mut self, problem: String) {
        let wait = (5u64 << self.failures.min(6)).min(300);
        self.failures += 1;
        self.problem = Some(problem);
        self.retry = Some(At::now() + Duration::from_secs(wait));
    }
    async fn due(&self) {
        match self.retry {
            Some(at) => tokio::time::sleep_until(at).await,
            None => std::future::pending().await,
        }
    }
}

pub(super) async fn run(
    paths: Paths,
    folder: Folder,
    writer: Arc<Queue>,
    publish: Publish,
    (mut rx, life): (channel::Receiver<Command>, watch::Receiver<()>),
    live: Arc<live::Live>,
    restarting: Arc<AtomicBool>,
) {
    let (notices, mut refusals) = channel::unbounded_channel();
    let host = Host {
        paths,
        folder,
        writer,
        publish,
        live,
        notices,
        watched: Default::default(),
    };
    let mut service = None;
    let mut idle = Idle::default();
    host.open(&mut service, &mut idle).await;
    loop {
        let waiting = service.as_ref().map(|s| {
            let slot = s.engine.invitation.read();
            let invitation = slot.unwrap_or_else(std::sync::PoisonError::into_inner);
            (invitation.clone(), s.engine.saves.watch())
        });
        let command = tokio::select! {
            command=rx.recv()=>match command{Some(cmd)=>cmd,None=>break},
            _=ended(waiting)=>{
                if let Some(active)=service.as_ref() && active.engine.invitation().is_none(){
                    active.engine.cancel();
                }
                reap(&mut service).await;
                continue;
            }
            Some(notice)=refusals.recv()=>{
                if let Err(error)=host.refused(&mut service,notice).await {
                    eprintln!("Could not note a removed pairing: {error}");
                }
                continue;
            }
            _=idle.due(), if service.is_none()=>{
                host.open(&mut service,&mut idle).await;
                continue;
            }
        };
        let Command { op, data, answer } = command;
        let limit = Limit {
            until: At::now() + TYPING,
            life: life.clone(),
        };
        let mut result = host
            .handle(&mut service, &mut idle, &op, data.clone(), &limit)
            .await;
        // The computer that shows the code removed this one. The same code works
        // with a new key.
        if op == "type"
            && let Err(error) = &result
            && let Some(removal) = error.downcast_ref::<link::Removal>()
            && let Some(active) = service.as_ref()
        {
            let notice = Notice {
                key: active.engine.key.id(),
                peer: Id::default(),
                name: Some("another computer".into()),
                removal: removal.clone(),
            };
            result = match host.refused(&mut service, notice).await {
                Ok(()) => {
                    host.handle(&mut service, &mut idle, &op, data, &limit)
                        .await
                }
                Err(error) => Err(error),
            };
        }
        reap(&mut service).await;
        let _ = answer.send(result);
    }
    if let Some(active) = &service {
        active.engine.cancel();
        let _ = timeout(STORE, active.engine.saves.none()).await;
        let again = restarting.load(Ordering::Acquire);
        let bye = if again { Bye::Restarting } else { Bye::Closed };
        active.engine.leave(bye).await;
    }
}

/// The code is over, or the state of a pairing that is being stored has changed.
async fn ended(waiting: Option<(Option<Invitation>, watch::Receiver<usize>)>) {
    let Some((invitation, mut saves)) = waiting else {
        return std::future::pending().await;
    };
    let over = async {
        match invitation {
            Some(invitation) => invitation.expired().await,
            None => std::future::pending().await,
        }
    };
    tokio::select! {
        _ = over => {}
        _ = saves.changed() => {}
    }
}

impl Host {
    /// The listener of computers that are already paired.
    async fn open(&self, service: &mut Option<Active>, idle: &mut Idle) {
        let stored = self.folder.local_snapshot();
        match stored.and_then(|s| s.map(|db| db.peers()).transpose()) {
            Ok(Some(peers)) if !peers.is_empty() => {}
            Ok(_) => return *idle = Idle::default(),
            Err(_) => {
                idle.postpone("Could not read local computer settings".into());
                return (self.publish)(json!({"problem":idle.problem}));
            }
        }
        match self.start(false).await {
            Ok(active) => {
                *idle = Idle::default();
                *service = Some(active);
                reap(service).await;
            }
            Err(error) => {
                if error.is::<machine::Moved>() {
                    *idle = Idle {
                        problem: Some(error.to_string()),
                        ..Default::default()
                    };
                } else {
                    idle.postpone(format!("Could not start the connection: {error}"));
                }
                match settings::idle(&self.folder, &self.writer, idle.problem.as_deref()) {
                    Ok(state) => (self.publish)(state),
                    Err(_) => (self.publish)(json!({"problem":idle.problem,"peers":[],"books":[]})),
                }
            }
        }
    }
    /// Another computer refuses this key, on whichever connection it said so.
    async fn refused(&self, service: &mut Option<Active>, notice: Notice) -> Result<()> {
        // The notice can outlive its connection, but not the key it is about.
        if Key::load(&self.paths.state)?.is_none_or(|key| key.id() != notice.key) {
            return Ok(());
        }
        let mut local = self.folder.local()?;
        let peer = local.peers()?.into_iter().find(|p| p.id == notice.peer);
        let Some(name) = notice
            .name
            .or_else(|| peer.as_ref().map(|p| p.name.clone()))
        else {
            return Ok(());
        };
        if local
            .get::<settings::Dropped>(settings::REMOVED)?
            .is_none_or(|old| old.key != notice.key)
        {
            local.set(
                settings::REMOVED,
                &settings::Dropped {
                    key: notice.key,
                    name,
                    at: notice.removal.at,
                    successor: notice.removal.successor.clone(),
                },
            )?;
        }
        if let Some(peer) = peer {
            local.remove(peer.id, None)?;
        }
        if notice.removal.successor.is_some() {
            self.writer
                .request(|index| {
                    let db = &index.writer.db;
                    if claim::leaving(db)? {
                        return Ok(());
                    }
                    claim::Leave::Successor.save(db)
                })
                .await?;
        }
        if let Some(active) = service.as_ref() {
            active.engine.cancel();
            active.engine.saves.none().await;
            active.engine.announce().await?;
            if !active.engine.peers().is_empty() {
                return Ok(());
            }
        }
        if let Some(active) = service.take() {
            active.close().await;
        }
        (self.publish)(settings::idle(&self.folder, &self.writer, None)?);
        Ok(())
    }
    async fn handle(
        &self,
        service: &mut Option<Active>,
        idle: &mut Idle,
        op: &str,
        data: Value,
        limit: &Limit,
    ) -> Result<Value> {
        match op {
            "check" | "type" => {
                link::check_code(data["code"].as_str().context("Missing code")?)?;
                if op == "check" {
                    return Ok(json!(true));
                }
            }
            "watched" => {
                self.watched
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .watched = serde_json::from_value(data)?;
                if let Some(active) = service {
                    active.engine.wake.notify_one();
                }
                return Ok(Value::Null);
            }
            _ => {}
        }
        if matches!(op, "show" | "type") {
            let retired = service.as_ref().map(|active| {
                machine::retired(&self.folder, Some(&active.engine.key), active.engine.hint)
            });
            if retired.transpose()? == Some(true)
                && let Some(active) = service.take()
            {
                active.close().await;
            }
            if service.is_none() {
                *service = Some(self.start(true).await?);
                *idle = Idle::default();
            }
        }
        match op {
            "backup" => settings::backup(&self.folder, &self.writer, data.clone()).await?,
            "seen" => settings::seen(&self.writer).await?,
            "answer" => {
                // The key that the listener uses is about to be given up.
                let ends = matches!(data["id"].as_str(), Some("pair" | "copy"));
                let old = if ends { service.take() } else { None };
                let had = old.is_some();
                if let Some(active) = old {
                    active.close().await;
                }
                let result = self.answer(service.as_ref(), &data).await;
                if had && result.is_err() {
                    self.open(service, idle).await;
                }
                result?;
                if ends {
                    *idle = Idle::default();
                }
            }
            "live-words" if service.is_none() => {
                settings::edit(
                    &self.writer,
                    Choice::LiveWords,
                    vec![],
                    data["enabled"].clone(),
                )
                .await?
            }
            _ => {}
        }
        if matches!(op, "backup" | "answer" | "seen")
            && let Some(active) = service.as_ref()
        {
            active.engine.hurry(None);
            active.engine.wake.notify_one();
            active.engine.announce().await?;
            return active.engine.statements().await;
        }
        let Some(active) = service.as_ref() else {
            return match op {
                "statements" | "live-words" | "backup" | "answer" | "seen" => {
                    let state =
                        settings::idle(&self.folder, &self.writer, idle.problem.as_deref())?;
                    if op != "statements" {
                        (self.publish)(state.clone())
                    }
                    Ok(state)
                }
                "contacts" => Ok(json!([])),
                "cancel" => Ok(Value::Null),
                _ => bail!("No computer is paired"),
            };
        };
        active.engine.execute(op, data, limit).await
    }
    async fn answer(&self, service: Option<&Active>, data: &Value) -> Result<()> {
        let action = data["action"]
            .as_str()
            .context("Missing answer")?
            .to_owned();
        match data["id"].as_str() {
            Some("pair") => {
                let home = self.paths.clone();
                let device = machine::of(&self.folder)?;
                self.writer
                    .request(move |index| {
                        index.writer.maintain_history(true)?;
                        match action.as_str() {
                            "replace" => machine::replace(&home, &index.writer.db, device)?,
                            "additional" => machine::separate(&home, &index.writer.db, device)?,
                            _ => bail!("Unknown answer"),
                        }
                        index.release()
                    })
                    .await
            }
            Some("copy") => {
                ensure!(action == "own", "Unknown answer");
                self.writer
                    .request(|index| {
                        let db = &index.writer.db;
                        ensure!(
                            crate::history::store::meta::int(db, "copy")?.is_some(),
                            "This question is no longer pending"
                        );
                        claim::Leave::Copy.save(db)?;
                        db.execute("DELETE FROM meta WHERE key='copy'", [])?;
                        Ok(())
                    })
                    .await?;
                machine::renew(&self.paths)?;
                Ok(())
            }
            Some("place") => {
                let engine = &service
                    .context("This question is no longer pending")?
                    .engine;
                let own = engine.own()?;
                let peers: Vec<Id> = engine.peers().iter().map(|p| p.id).collect();
                self.writer
                    .request(move |index| {
                        index.writer.maintain_history(true)?;
                        own.answer(&index.writer.db, &action, &peers)?;
                        index.release()
                    })
                    .await
            }
            _ => settings::answer(&self.writer, data.clone()).await,
        }
    }

    async fn start(&self, pairing: bool) -> Result<Active> {
        // A copied installation must never resume the source computer's
        // authenticated sessions, even if it has a complete private key file.
        let hint = machine::of(&self.folder)?;
        let folder = &self.folder;
        let mut key = Key::load(&self.paths.state)?;
        if pairing && machine::retired(folder, key.as_ref(), hint)? {
            key = Some(machine::renew(&self.paths)?);
        }
        let key = match key {
            Some(key) => key,
            None if pairing => Key::for_pairing(&self.paths.state)?,
            None => bail!("Missing connection key"),
        };
        machine::check(folder, hint, &raw(key.public())?)?;
        let settings = folder.local()?;
        let listener = link::listen(settings.get("port")?).await?;
        let port = listener.local_addr()?.port();
        settings.set("port", &port)?;
        let engine = Engine {
            folder: folder.clone(),
            key,
            hint,
            writer: self.writer.clone(),
            port,
            peers: Default::default(),
            removed: Default::default(),
            contacts: Default::default(),
            notices: self.notices.clone(),
            invitation: Default::default(),
            saves: Default::default(),
            watched: self.watched.clone(),
            words: Default::default(),
            introduction: Arc::new(RwLock::new(Introduction {
                addresses: addresses()?,
                port,
                name: platform::hostname()?,
                hostname: true,
                system: std::env::consts::OS.into(),
            })),
            problems: Default::default(),
            lines: Default::default(),
            live: self.live.clone(),
            wake: self.live.wake.clone(),
            publish: self.publish.clone(),
        };
        engine.bind().await?;
        // Without the list of computers there is nothing to listen for. A full disk is no excuse
        // here, because only another start reads it again.
        engine.update().await?;
        engine.tell().await?;
        let incoming = engine.clone();
        let server = link::Server::new(engine.key.clone());
        let stop = Arc::new(Notify::new());
        let stopped = stop.clone();
        let listener = tokio::spawn(async move {
            let mut open = JoinSet::new();
            loop {
                let socket = tokio::select! {
                    _ = stopped.notified() => return open,
                    Some(_) = open.join_next() => continue,
                    socket = link::accept(&listener) => socket,
                };
                if incoming.lines.leaving().is_some() {
                    continue;
                }
                let handler = Incoming::new(&incoming);
                let server = server.clone();
                open.spawn(async move {
                    let _ = server.serve(socket, handler).await;
                });
            }
        });
        let schedule = tokio::spawn(wait::schedule(engine.clone()));
        Ok(Active {
            engine,
            listener,
            stop,
            schedule,
        })
    }
}

impl Engine {
    async fn execute(&self, op: &str, data: Value, limit: &Limit) -> Result<Value> {
        let id = || serde_json::from_value::<Id>(data["id"].clone()).context("Missing computer ID");
        match op {
            "show" => {
                self.cancel();
                let invite = Invitation::new(self.port, &addresses()?)?;
                let code = invite.code();
                *self
                    .invitation
                    .write()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(invite);
                return Ok(json!({"code":code,"expires":now()+600_000}));
            }
            "cancel" => self.cancel(),
            "type" => {
                let code = data["code"].as_str().context("Missing code")?;
                let pending = limit.hold(link::pair(&self.key, code)).await?;
                let public = pending.public().to_vec();
                let remote = Identity::received(pending.identity().clone())?;
                if let Some(removal) = self.refusal(&public) {
                    let mut local = self.describe().await?;
                    local.refused = Some(removal);
                    let _ = limit
                        .hold(pending.finish(serde_json::to_value(local)?))
                        .await;
                    bail!(
                        "{} was removed here, so it needs a new key. Show a new code on it and type that one.",
                        remote.name
                    );
                }
                let local = self.describe().await?;
                limit
                    .hold(pending.finish(serde_json::to_value(&local)?))
                    .await?;
                let stored = remote.words;
                self.save(public, remote, true).await?;
                // Only the first pairing of all computers sets it. A stored
                // value wins, whatever the checkbox said.
                if let Some(enabled) = data.get("liveWords").and_then(Value::as_bool)
                    && local.words.or(stored).is_none()
                {
                    self.set(Choice::LiveWords, vec![], json!(enabled)).await?;
                }
            }
            "live-words" => {
                self.set(Choice::LiveWords, vec![], data["enabled"].clone())
                    .await?
            }
            "sync" => self.sync(data.get("id").map(|_| id()).transpose()?),
            "compare" => {
                let peer = data.get("id").map(|_| id()).transpose()?;
                let books: Vec<Id> = self
                    .peers()
                    .into_iter()
                    .filter(|p| peer.is_none_or(|id| p.id == id))
                    .map(|p| p.book)
                    .collect();
                ensure!(!books.is_empty(), "Unknown computer");
                self.writer
                    .request(move |index| {
                        for book in books {
                            crate::history::follow::force_db(&index.writer.db, book)?;
                        }
                        Ok(())
                    })
                    .await?;
                self.sync(peer);
            }
            "remove" => {
                let id = id()?;
                let p = self
                    .peers()
                    .into_iter()
                    .find(|p| p.id == id)
                    .context("Unknown computer")?;
                let last = p.clone();
                let discard = data["discard"].as_bool().unwrap_or(false);
                let end = self
                    .writer
                    .request(move |index| crate::history::follow::end_db(&index.writer.db, p.book))
                    .await?;
                self.set(
                    Choice::Removed,
                    id.to_vec(),
                    json!({"book":p.book,"until":end.or(p.received).unwrap_or(p.paired)}),
                )
                .await?;
                self.end(id, "removed")?;
                self.folder
                    .local()?
                    .remove(id, discard.then_some(last.book))?;
                let own = self.own()?;
                let others = self.peers().iter().any(|p| p.id != id);
                self.writer
                    .request(move |index| {
                        index.writer.maintain_history(true)?;
                        own.forsake(&index.writer.db, others)?;
                        index.release()
                    })
                    .await?;
                if discard {
                    self.discard(p.book).await?;
                }
                self.lines.changed();
                let engine = self.clone();
                tokio::spawn(async move { engine.farewell(last).await });
            }
            "contacts" => return Ok(serde_json::to_value(self.folder.local()?.contacts(id()?)?)?),
            "statements" => {
                let state = self.statements().await?;
                if state["name"] == self.introduction().name {
                    return Ok(state);
                }
            }
            _ => bail!("Unknown computer command"),
        }
        self.announce().await?;
        self.statements().await
    }

    /// It hears of the removal now if it is connected, and otherwise from the
    /// next answer that it gets.
    async fn farewell(self, peer: Peer) -> Result<()> {
        let mut packet = Packet::default();
        packet.header.bye = Some(Bye::Removed(link::Removal {
            at: now(),
            successor: None,
        }));
        let last = async {
            let mut client = self.dial(&peer).await?;
            client.exchange(self.compose(&peer, packet).encode()?).await
        };
        tokio::time::timeout(Duration::from_secs(10), last).await??;
        Ok(())
    }
    async fn discard(&self, book: Id) -> Result<()> {
        self.writer
            .request(move |index| {
                crate::history::follow::discard_db(&index.writer.db, book)?;
                index.release()
            })
            .await
    }
    pub(super) async fn dial(&self, peer: &Peer) -> Result<link::Client> {
        let mut addresses = peer.addresses.clone();
        if let Some(ip) = &peer.last_address {
            addresses.retain(|a| a != ip);
            addresses.insert(0, ip.clone());
        }
        let result = link::connect(&self.key, &peer.public, &addresses, peer.port).await;
        // A computer that was just removed is only told so.
        if self.trusted(&peer.public).is_ok() {
            match &result {
                Ok(_) => self.tried(peer, None)?,
                Err(error) => {
                    if let Some(failed) = error.downcast_ref::<link::Unreachable>() {
                        self.tried(peer, Some(failed))?;
                    }
                }
            }
        }
        let mut client = result?;
        let (notices, key, peer) = (self.notices.clone(), self.key.id(), peer.id);
        client.on_removal(move |removal| {
            let _ = notices.send(Notice {
                key,
                peer,
                name: None,
                removal,
            });
        });
        Ok(client)
    }
}
