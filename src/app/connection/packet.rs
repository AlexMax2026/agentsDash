//! Bounded exchange envelope. The page body already carries its wire encoding.
use super::{
    news::{Cursor, Reader},
    *,
};
use crate::history::follow::{self, Have, Page};
use std::collections::HashSet;

const HEADER: usize = 4 << 20;
/// How long the first holder of a later state waits for the others.
const GRACE: Duration = Duration::from_secs(10);

/// A question and an answer look the same. Unknown fields are skipped.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub(super) struct Header {
    pub v: u32,
    pub app: String,
    pub time: i64,
    #[serde(rename = "self", skip_serializing_if = "Option::is_none")]
    pub introduction: Option<Introduction>,
    /// A question that is answered when there is something new.
    #[serde(skip_serializing_if = "is_default")]
    pub wait: bool,
    /// The answer to it when records are due. They follow on the other connection.
    #[serde(skip_serializing_if = "is_default")]
    pub ready: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub watched: Watched,
    /// `Sync now`: do not wait for more records first.
    #[serde(skip_serializing_if = "is_default")]
    pub hurry: bool,
    /// Empty in a message without records.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub have: Vec<Have>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub now: Option<live::Message>,
    /// What this computer has of the live state of the other one. Without it, it needs everything.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub now_have: Option<live::Position>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub problem: Vec<Problem>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub missed: Vec<Missed>,
    /// Whether the sender can call the receiver.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reach: Option<Try>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bye: Option<Bye>,
}
fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}
#[derive(Default)]
pub(super) struct Packet {
    pub header: Header,
    pub page: Option<Page>,
}

impl Packet {
    pub fn count(&self) -> i64 {
        self.page.as_ref().map_or(0, |p| p.rows.len() as i64)
    }
    /// Wire layout: the header length, the header, and the page as one stream.
    pub fn encode(&self) -> Result<Vec<u8>> {
        let mut frame = vec![0; 4];
        serde_json::to_writer(&mut frame, &self.header)?;
        let header = frame.len() - 4;
        ensure!(header <= HEADER, "Too many history descriptors");
        frame[..4].copy_from_slice(&(header as u32).to_le_bytes());
        if let Some(p) = &self.page {
            frame.append(&mut p.frame()?);
        }
        ensure!(frame.len() <= link::MAX_FRAME, "Exchange is too large");
        Ok(zstd::bulk::compress(&frame, 3)?)
    }
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let frame = crate::history::facts::decompress(bytes)?;
        ensure!(frame.len() <= link::MAX_FRAME, "Exchange is too large");
        let (len, rest) = frame.split_at_checked(4).context("Short exchange")?;
        let len = u32::from_le_bytes(len.try_into()?) as usize;
        ensure!(len <= HEADER, "Too many history descriptors");
        let (header, body) = rest.split_at_checked(len).context("Short exchange")?;
        let header: Header = serde_json::from_slice(header)?;
        ensure!(header.v == state::VERSION, link::Unsupported);
        let mut books = HashSet::new();
        ensure!(
            header.have.len() <= 1024
                && header.have.iter().all(|h| books.insert(h.book))
                && header.missed.len() <= state::TRIED
                && header.problem.len() <= 16
                && header.app.len() <= 64,
            "Invalid exchange header"
        );
        let page = if body.is_empty() {
            None
        } else {
            Some(Page::parse(body)?)
        };
        ensure!(
            page.is_none() || !header.have.is_empty(),
            "Unadvertised history"
        );
        Ok(Self { header, page })
    }
    /// Only what a computer says of itself.
    pub fn is_word(&self) -> bool {
        self.header.have.is_empty()
    }
    /// Bytes of own records, for the limit of a day.
    fn records(&self, book: Id) -> u64 {
        let page = self.page.iter().filter(|p| p.book == book);
        page.flat_map(|p| &p.rows)
            .filter_map(|r| r.body.as_ref())
            .map(|body| body.len() as u64)
            .sum()
    }
}

impl Engine {
    pub(super) async fn books(&self) -> Result<Vec<Have>> {
        let books = self
            .writer
            .request(|index| follow::have_db(&index.writer.db))
            .await;
        if books.is_err() && self.ailing() {
            let snapshot = self.folder.snapshot()?.context("No history")?;
            return follow::have_db(&snapshot.db);
        }
        books
    }
    pub(super) async fn send(&self, public: &[u8], incoming: Option<Packet>) -> Result<Packet> {
        let peer = self.trusted(public)?;
        let peers = self.peers();
        let received = now();
        let owner = raw(&peer.public)?;
        let own = self.own()?;
        let silent = {
            let contacts = self.contacts();
            peers.iter().any(|p| !contacts.heard.contains_key(&p.id))
        };
        let (flows, session) = self.line(peer.id, |l| {
            (l.cadence.flows(Instant::now(), today()), l.session.clone())
        });
        let near = self.near();
        let contacts = self.contacts.clone();
        let unwanted = self
            .folder
            .local_snapshot()?
            .context("No peer store")?
            .unwanted()?;
        let id = peer.id;
        let answer = self
            .writer
            .request(move |index| {
                let before = standing(&index.writer.db)?;
                // No outstanding key run or journal delta may be acknowledged.
                let pending: bool = index.writer.db.query_row(
                    "SELECT EXISTS(SELECT 1 FROM pending) OR EXISTS(SELECT 1 FROM book WHERE id=1 AND role=4)",
                    [],
                    |r| r.get(0),
                )?;
                if pending {
                    index.writer.maintain_history(true)?;
                }
                let db = &index.writer.db;
                ensure!(
                    choices::read(db, Choice::Removed, &peer.id)?.is_none(),
                    "Removed computer"
                );
                let mut answer = Answer::default();
                if let Some(mut request) = incoming {
                    let other = &mut request.header.have;
                    let reader = Reader {
                        book: peer.book,
                        refused: other.iter().filter(|h| !h.want).map(|h| h.book).collect(),
                        session,
                    };
                    let mut originals = other.iter().filter(|b| b.original);
                    let original = originals.next().context("Computer identity changed")?;
                    ensure!(originals.next().is_none(), "Computer identity changed");
                    if original.owner == owner && original.want && !original.taking {
                        if original.book != before.0 {
                            confirm(db, original)?;
                            answer.confirmed = Some(original.book);
                        } else if !before.2
                            && !own.held_back(db)?
                            && (original.life, owner) > (before.1, own.key)
                        {
                            // Two computers with one book met without a pairing
                            // that could decide it.
                            own.settle(db, Verdict::Yield, &Identity::default(), peer.id)?;
                        }
                    } else {
                        // It does not know yet which book is its own.
                        ensure!(
                            original.taking || !original.want,
                            "Computer identity changed"
                        );
                    }
                    crate::history::facts::clocks::Clock::observe(
                        db,
                        peer.book,
                        received,
                        request.header.time,
                    )?;
                    let quiet = request.page.is_none();
                    if let Some(page) = request.page {
                        ensure!(
                            other
                                .iter()
                                .any(|h| h.book == page.book && h.owner == page.owner),
                            "Unadvertised history"
                        );
                        ensure!(!unwanted.contains(&page.book), "Unwanted history");
                        follow::receive_db(db, page)?;
                    }
                    follow::confirm_db(db, other)?;
                    answer.page = own.step(db, peer.id, other)?;
                    if answer.page.is_none() {
                        answer.waiting = choose(db, peer.id, other, silent, &contacts)?;
                        let (book, _, taking) = standing(db)?;
                        let early = !flows && !taking && keeps_up(other, book);
                        if answer.waiting || early || own.held_back(db)? {
                            omit(other, book);
                        }
                        answer.page = follow::send_db(db, other)?;
                        if answer.page.is_none() && !early {
                            answer.told = Some(Cursor::read(db, &reader)?);
                        }
                    }
                    answer.apart = Some(if quiet && answer.page.is_none() {
                        follow::apart_db(db, other)?
                    } else {
                        vec![]
                    });
                    answer.refused = Some(reader.refused);
                }
                let claim = Claim::read(db)?;
                let held_back = own.held_back(db)?;
                let mut have = follow::have_db(db)?;
                for h in have.iter_mut().filter(|h| !h.taking) {
                    if h.original && held_back
                        || !h.original && h.book != peer.book && near.contains(&h.book)
                    {
                        h.want = false;
                    }
                }
                // A copy of the book that this computer may take over soon.
                let asked = claim.map(|c| c.book).filter(|b| *b != before.0);
                for book in unwanted.into_iter().chain(asked) {
                    omit(&mut have, book);
                }
                answer.have = have;
                answer.book = standing(db)?.0;
                answer.words = choices::read(db, Choice::LiveWords, b"")? == Some(json!(true));
                if standing(db)? != before {
                    // Rows moved between books. Nothing cached about them holds.
                    index.release()?;
                }
                Ok(answer)
            })
            .await?;
        self.choose_words(answer.words);
        let packet = Packet {
            header: Header {
                have: answer.have,
                ..Header::default()
            },
            page: answer.page,
        };
        if let Some(apart) = answer.apart {
            self.drift(id, apart);
        }
        let settled = answer.told.is_some();
        self.line(id, |l| {
            l.cadence.sent(packet.records(answer.book), today());
            if let Some(cursor) = answer.told {
                l.cursor = Some(cursor);
                l.cadence.exchanged(Instant::now());
            }
            if let Some(refused) = answer.refused {
                l.refused = refused;
            }
        });
        if settled {
            // Rows can have been written since the cursor was read.
            self.wake.notify_one();
        }
        if let Some(book) = answer.confirmed
            && self.contacts().owners.insert(id, book) != Some(book)
            && self.folder.local()?.confirm(id, book)?
        {
            self.update().await?;
        }
        if answer.waiting {
            let engine = self.clone();
            tokio::spawn(async move {
                tokio::time::sleep(GRACE).await;
                engine.hurry(Some(id));
            });
        }
        Ok(packet)
    }
}

impl Engine {
    /// The other copy can still send the rows that explain a difference with its next message. The
    /// same difference in two messages is certain.
    fn drift(&self, peer: Id, apart: Vec<(Id, follow::Apart)>) {
        let mut contacts = self.contacts();
        let known = &mut contacts.apart;
        let before = known.clone();
        known.retain(|_, (holder, ..)| *holder != peer);
        for (book, state) in apart {
            let old = before.get(&book);
            let certain = old.is_some_and(|(holder, old, _)| (*holder, *old) == (peer, state));
            known.insert(book, (peer, state, certain));
        }
    }
    /// Neither side had anything to send at the end of an exchange.
    pub(super) fn settle(&self, peer: Id) {
        let mut contacts = self.contacts();
        let known = contacts.apart.values_mut();
        for (.., certain) in known.filter(|(holder, ..)| *holder == peer) {
            *certain = true;
        }
        drop(contacts);
        self.line(peer, |l| l.failures = 0);
    }
}

/// What the writer has for one message.
#[derive(Default)]
struct Answer {
    have: Vec<Have>,
    page: Option<Page>,
    book: Id,
    words: bool,
    confirmed: Option<Id>,
    /// Another holder can still answer with a later state.
    waiting: bool,
    told: Option<Cursor>,
    refused: Option<Vec<Id>>,
    apart: Option<Vec<(Id, follow::Apart)>>,
}
/// The other computer only follows the own book, so new rows can wait for their
/// time. A first copy, a repair or a comparison goes on at once.
fn keeps_up(other: &[Have], book: Id) -> bool {
    other
        .iter()
        .any(|h| h.book == book && !h.original && h.complete && h.ready() && h.missing.is_empty())
}

/// The own book, its generation, and whether it is being taken back.
fn standing(db: &rusqlite::Connection) -> Result<(Id, i64, bool)> {
    Ok(
        db.query_row("SELECT uid,life,role=4 FROM book WHERE id=1", [], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })?,
    )
}
fn omit(list: &mut Vec<Have>, book: Id) {
    if let Some(h) = list.iter_mut().find(|h| h.book == book) {
        h.want = false;
    } else {
        let mut omitted = Have::default();
        omitted.book = book;
        list.push(omitted);
    }
}
/// A new owner always comes with a new generation. The proven key alone is not
/// enough to take the book of a third computer.
fn confirm(db: &rusqlite::Connection, original: &Have) -> Result<()> {
    let newer: bool = db.query_row(
        "SELECT NOT EXISTS(SELECT 1 FROM book WHERE uid=? AND role<4 AND life>=? AND owner<>?)",
        rusqlite::params![original.book, original.life, original.owner],
        |r| r.get(0),
    )?;
    ensure!(newer, "Computer identity changed");
    Ok(())
}
/// Several computers can hold a later state of the own book. True while a
/// higher one can still answer.
fn choose(
    db: &rusqlite::Connection,
    peer: Id,
    other: &[Have],
    silent: bool,
    contacts: &Mutex<Contacts>,
) -> Result<bool> {
    let own = standing(db)?.0;
    let holder = other
        .iter()
        .find(|h| h.book == own && !h.original && h.want && h.ready());
    let Some(holder) = holder else {
        return Ok(false);
    };
    let mut contacts = contacts
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if follow::braked(db)? || !follow::fails_db(db, holder)? {
        if let Some((_, failing)) = &mut contacts.failing {
            failing.remove(&peer);
        }
        return Ok(false);
    }
    let (since, failing) = contacts
        .failing
        .get_or_insert_with(|| (Instant::now(), BTreeMap::new()));
    failing.insert(peer, (holder.life, holder.to));
    let best = failing.values().max() == failing.get(&peer);
    let waiting =
        silent && since.elapsed() < GRACE || !best && since.elapsed() < GRACE.saturating_mul(3);
    if !waiting {
        contacts.failing = None;
    }
    Ok(waiting)
}
