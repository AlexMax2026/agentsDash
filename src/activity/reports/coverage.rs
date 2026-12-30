//! Until when the numbers of a page are complete, and what is wrong with them.
//!
//! ```text
//! statements of each book --+
//! those of the resident ----+-> Coverage -> until, by computer and client --> `scope` of every answer
//! peers, removals, damage --+           `-> notices ------------------------> Settings > Computers
//! state of the connections -+
//! ```
//!
//! A statement says that everything its client wrote before a time is in the book. Only the computer
//! that owns a book makes one. Its clock can differ from this one, so its time is converted first.
use super::words::{self, Notice, SILENT, Who};
use crate::{
    activity::{
        adapters::{APPS, App},
        index::{Count, Health},
    },
    history::{
        self, Folder, READER,
        derive::books,
        facts::{self, Choice, Kind, choices},
        follow,
        local::{Id, Peer, fingerprint},
        personal,
        store::{DAY, meta},
    },
    infra::{net::tls, paths::Paths},
};
use anyhow::{Context, Result};
use rusqlite::{Connection, params};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// The owner sends a new statement within a minute, and one contact can fail.
const CURRENT: i64 = 3 * 60_000;
/// The number of a book that is not in the history.
const NOWHERE: i64 = 0;
const ALONE: &str = "Local only";
const NOTES: usize = 3;

/// What only the resident process knows. The stored statements are up to a minute older.
#[derive(Default, Deserialize)]
#[serde(default)]
pub(crate) struct Resident {
    books: Vec<Newest>,
    peers: Vec<Peered>,
    /// What keeps this computer from collecting or storing.
    problems: Vec<Problem>,
    /// Books of which a copy here goes further than the others.
    ahead: Vec<Id>,
}
#[derive(Deserialize)]
struct Newest {
    book: Id,
    /// Sources with the number and the time of their statement.
    coverage: Vec<(String, (i64, i64))>,
}
#[derive(Deserialize)]
struct Peered {
    book: Id,
    #[serde(default)]
    link: Link,
}
/// The state of one connection, as the resident tells it to the apps too.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Link {
    connected: bool,
    closed: Option<Closed>,
    problems: Vec<Problem>,
    /// Which of the two has to be updated before they can exchange.
    update: Option<Side>,
    direction: Direction,
    tried: Vec<Attempt>,
}
#[derive(Deserialize)]
struct Closed {
    since: i64,
    restarting: bool,
}
#[derive(Deserialize)]
#[serde(tag = "code", rename_all = "camelCase")]
enum Problem {
    Stopped {
        since: i64,
    },
    DiskFull,
    HistoryPaused,
    /// A later app can have more of them.
    #[serde(other)]
    Other,
}
#[derive(Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Side {
    Here,
    There,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Direction {
    state: String,
    out: Option<Way>,
    #[serde(rename = "in")]
    into: Option<Way>,
}
#[derive(Deserialize)]
struct Way {
    works: bool,
    #[serde(default)]
    denied: bool,
}
#[derive(Deserialize)]
struct Attempt {
    address: String,
}
impl Problem {
    fn notice(&self) -> Notice {
        match self {
            Self::Stopped { since } => Notice::Stopped {
                since: Some(*since),
            },
            Self::DiskFull => Notice::Full,
            Self::HistoryPaused | Self::Other => Notice::Failed,
        }
    }
}
impl Link {
    /// What it says about the other computer. Whether that one is silent depends on the time.
    fn notices(&self) -> Vec<Notice> {
        let mut found = Vec::new();
        if self.update == Some(Side::There) {
            found.push(Notice::Update);
        }
        match &self.closed {
            Some(closed) if !closed.restarting => found.push(Notice::Closed {
                since: closed.since,
            }),
            // What it said before it went silent can be over.
            _ if self.connected => found.extend(self.problems.iter().map(Problem::notice)),
            _ => {}
        }
        if self.direction.state == "none" {
            found.push(Notice::Blocked);
        }
        if denied(&self.direction.into) {
            found.push(Notice::Denied);
        }
        found
    }
    /// Addresses that gave no connection since the last contact.
    fn tried(&self) -> usize {
        let addresses: BTreeSet<_> = self.tried.iter().map(|v| &v.address).collect();
        addresses.len()
    }
}
fn denied(way: &Option<Way>) -> bool {
    way.as_ref().is_some_and(|way| way.denied && !way.works)
}
impl Resident {
    /// What it says about this computer.
    fn notices(&self) -> Vec<Notice> {
        let mut found: Vec<_> = self.problems.iter().map(Problem::notice).collect();
        let links = || self.peers.iter().map(|peer| &peer.link);
        if links().any(|link| link.update == Some(Side::Here)) {
            found.push(Notice::Update);
        }
        if links().any(|link| denied(&link.direction.out)) {
            found.push(Notice::Denied);
        }
        found
    }
}

/// What a question says about its reach. Every command uses these names.
#[derive(Default, Deserialize)]
#[serde(default)]
pub(crate) struct Question {
    /// Empty for all computers, "here" for this one, or an identifier.
    computer: String,
    app: String,
    edges: Vec<i64>,
    start: i64,
    end: i64,
}
impl Question {
    /// A question that is no object, like a list of sessions, is about everything.
    pub fn read(text: &str) -> Self {
        serde_json::from_str(text).unwrap_or_default()
    }
    fn range(&self) -> [i64; 2] {
        match (&self.edges[..], self.end) {
            ([first, .., last], _) => [*first, *last],
            (_, 0) => [self.start, i64::MAX],
            (_, end) => [self.start, end],
        }
    }
}

/// How far the history of a computer is complete.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Until {
    /// Nothing can be missing: no logs of these clients, or a computer that was removed.
    Open,
    /// Before the first statement.
    Unknown,
    Time(i64),
}
impl Until {
    pub fn behind(self, now: i64) -> bool {
        match self {
            Self::Open => false,
            Self::Unknown => true,
            Self::Time(until) => now - until > CURRENT,
        }
    }
    /// In the order of what is missing, the most first.
    fn time(self) -> i64 {
        match self {
            Self::Open => i64::MAX,
            Self::Unknown => i64::MIN,
            Self::Time(until) => until,
        }
    }
}

struct Client {
    app: App,
    /// Its last statement on the clock here, and on that of its computer.
    until: i64,
    told: i64,
    logs: bool,
    unreadable: i64,
    status: String,
    reader: i64,
}

pub(crate) struct Known {
    book: i64,
    pub uid: Id,
    pub name: String,
    pub here: bool,
    /// Its numbers are in the reports.
    pub counted: bool,
    /// The end of its history, once it was removed.
    pub end: Option<i64>,
    /// The last message from it, while it is paired.
    pub heard: Option<i64>,
    clients: Vec<Client>,
    notices: Vec<Notice>,
    /// When both copies were last compared and equal.
    compared: Option<i64>,
}
impl Known {
    pub fn id(&self) -> String {
        format!("{:032x}", u128::from_be_bytes(self.uid))
    }
    pub fn who(&self) -> Who<'_> {
        Who {
            name: &self.name,
            here: self.here,
        }
    }
    /// None asks for all clients.
    pub fn until(&self, app: Option<App>) -> Until {
        self.last(app, |client| client.until)
    }
    /// The same on the clock of the computer itself, for `Clock` to correct.
    pub fn told(&self, app: App) -> Until {
        self.last(Some(app), |client| client.told)
    }
    fn last(&self, app: Option<App>, time: impl Fn(&Client) -> i64) -> Until {
        if self.end.is_some() {
            return Until::Open;
        }
        if self.clients.is_empty() {
            return Until::Unknown;
        }
        let asked = |client: &&Client| client.logs && app.is_none_or(|app| client.app == app);
        let times = self.clients.iter().filter(asked).map(time);
        times.min().map_or(Until::Open, Until::Time)
    }
    /// Since when it has been silent for so long that no limit waits for it. `until` is the time that
    /// its use is known to.
    pub fn silent(&self, until: i64, now: i64) -> Option<i64> {
        let last = self.heard.unwrap_or(until).max(until);
        (!self.here && now.saturating_sub(last) >= SILENT).then_some(last)
    }
    /// Why some of what the logs of a client say is not here, whatever the time.
    pub fn trouble(&self, app: App, range: [i64; 2], db: &Connection) -> Result<Option<Notice>> {
        if let Some(damaged) = damaged(db, self.book, Some(app), range)? {
            return Ok(Some(damaged));
        }
        let mut notices = self.notices.iter();
        Ok(notices
            .find(|notice| match notice {
                Notice::Unreadable { app: other, .. } => *other == app.title(),
                Notice::Importing { .. } => true,
                _ => false,
            })
            .cloned())
    }
}

/// All computers whose history is here, this one first and then by identifier.
pub(crate) struct Coverage {
    pub computers: Vec<Known>,
    now: i64,
}

impl Coverage {
    pub fn read(
        source: &history::Snapshot,
        peers: &[Peer],
        resident: Option<&Resident>,
        now: i64,
    ) -> Result<Self> {
        let db = &source.db;
        let counted = books::counted(db)?;
        let rows = db
            .prepare_cached(
                "SELECT id,uid,role,coalesce(owner,zeroblob(32)) FROM book
                 WHERE role BETWEEN 1 AND 4 ORDER BY id<>1,uid",
            )?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<rusqlite::Result<Vec<(i64, Id, i64, [u8; 32])>>>()?;
        // A paired computer that nothing came from yet. Without a way to it there is only this row.
        let strange = |peer: &&Peer| rows.iter().all(|row| row.1 != peer.book);
        let expected = peers.iter().filter(strange);
        let expected: Vec<_> = expected
            .map(|peer| (NOWHERE, peer.book, 3, [0; 32]))
            .collect();
        let mut computers = Vec::new();
        for (book, uid, role, owner) in rows.into_iter().chain(expected) {
            let here = book == 1;
            let peer = peers.iter().find(|peer| peer.book == uid);
            let newest = resident.and_then(|v| v.books.iter().find(|newest| newest.book == uid));
            let mut known = Known {
                book,
                uid,
                name: history::local::computer_name(db, uid, peer, here)?,
                here,
                counted: here || counted.iter().any(|counted| counted.id == book),
                end: if here { None } else { end(db, uid, &owner)? },
                heard: peer.and_then(|peer| peer.received),
                clients: clients(db, book, newest, peer, now)?,
                notices: Vec::new(),
                compared: compared(db, uid)?,
            };
            known.notices = notices(db, &known, role, peer, resident, now)?;
            computers.push(known);
        }
        let mut known = Self { computers, now };
        known.compare_readers();
        Ok(known)
    }

    /// The details that a reader of logs finds depend on its version.
    fn compare_readers(&mut self) {
        let clients = self.computers.iter().flat_map(|known| &known.clients);
        let newest = clients.map(|client| client.reader).max();
        let newest = newest.unwrap_or(READER).max(READER);
        for known in self
            .computers
            .iter_mut()
            .filter(|known| known.end.is_none())
        {
            let readers = known.clients.iter().map(|client| client.reader);
            let oldest = if known.here {
                Some(READER)
            } else {
                readers.min()
            };
            if oldest.is_some_and(|reader| reader < newest) {
                known.notices.push(Notice::Older);
            }
        }
    }

    pub fn find(&self, uid: Id) -> Option<&Known> {
        self.computers.iter().find(|known| known.uid == uid)
    }

    /// Adds `scope` to the answer of a page.
    pub fn describe(&self, db: &Connection, question: &Question, answer: &mut Value) -> Result<()> {
        let lost = match answer.as_object_mut().and_then(|v| v.remove("lostBy")) {
            Some(lost) => serde_json::from_value(lost)?,
            None => Lost::new(),
        };
        answer["scope"] = self.scope(db, question, &lost)?;
        Ok(())
    }

    /// The block that every answer carries. `lost` has the events that could not be read, by computer.
    fn scope(&self, db: &Connection, question: &Question, lost: &Lost) -> Result<Value> {
        let fits = |known: &&Known| match question.computer.as_str() {
            "" => true,
            "here" => known.here,
            id => known.id() == id,
        };
        let app = APPS.into_iter().find(|app| app.label() == question.app);
        let range = question.range();
        // Both computers show the same order.
        let mut chosen: Vec<&Known> = self.computers.iter().filter(fits).collect();
        chosen.sort_by_cached_key(|known| (known.name.to_lowercase(), known.uid));
        // A transfer that has just begun and a computer that was removed change no page.
        let counts = |known: &&Known| known.counted && known.end.is_none();
        let single = self.computers.iter().filter(counts).count() == 1;

        let mut waited: Vec<(Until, &Known)> = (chosen.iter())
            .filter(|known| known.counted)
            .map(|known| (known.until(app), *known))
            .collect();
        waited.sort_by_key(|(until, _)| until.time());
        let first = waited.first().map(|(until, _)| *until);
        let until = match first {
            Some(Until::Time(until)) => Some(until),
            // Only removed computers: their history ends here.
            Some(Until::Open) => chosen.iter().filter_map(|known| known.end).max(),
            _ => None,
        };
        let behind: Vec<_> = waited
            .iter()
            .filter(|(until, _)| until.behind(self.now))
            .collect();
        let removed = first == Some(Until::Open) && until.is_some();
        let finished = removed || until.is_some_and(|until| range[1] <= until);
        // Beside the counted ones a first transfer keeps the numbers of its computer out.
        let arriving = chosen.iter().find(|known| !known.counted);

        let (state, label) = if finished {
            ("complete", "Complete".to_owned())
        } else if let Some((until, known)) = behind.first() {
            let label = match until {
                Until::Time(until) => {
                    let name = match (single, known.lagging(app, self.now)) {
                        (false, _) => Some(known.name.as_str()),
                        (true, name) => name,
                    };
                    words::complete(*until, name, self.now)
                }
                _ => Notice::Importing { percent: None }
                    .short(known.who(), self.now)
                    .unwrap_or_default(),
            };
            ("behind", label)
        } else if waited.is_empty() {
            let notice = arriving.and_then(|known| {
                let notice = known.notices.first()?;
                notice.short(known.who(), self.now)
            });
            ("behind", notice.unwrap_or_default())
        } else if single {
            (
                "current",
                self.computers
                    .iter()
                    .find(|c| c.here)
                    .context("Missing local computer")?
                    .name
                    .clone(),
            )
        } else {
            let label = until.map(|until| words::complete(until, None, self.now));
            ("current", label.unwrap_or_else(|| "Complete".into()))
        };

        let mut notes = Vec::new();
        for known in &chosen {
            let mut all: Vec<Notice> = known.notices.clone();
            if known.counted {
                all.extend(self.damage(db, known, app, range, lost)?);
            }
            for notice in all {
                if let Some(mut note) = notice.describe(known.who(), self.now) {
                    note["computer"] = json!(known.id());
                    notes.push((notice.rank(), note));
                }
            }
        }
        notes.sort_by_key(|(rank, _)| *rank);
        notes.truncate(NOTES);
        let notes: Vec<Value> = notes.into_iter().map(|(_, note)| note).collect();

        let mut tip: Vec<String> = Vec::new();
        for (until, known) in &behind {
            if let Until::Time(until) = until
                && !finished
            {
                let until = words::clock(*until, self.now);
                tip.push(match known.lagging(app, self.now) {
                    Some(client) if single => {
                        format!("Everything of {client} up to {until} is here.")
                    }
                    _ if single => format!("Everything up to {until} is here."),
                    _ => format!("{} has sent everything up to {until}.", known.who().alone()),
                });
            }
        }
        if tip.is_empty() {
            tip.push(label.clone());
            for known in chosen.iter().filter(|known| known.counted) {
                if let Some(at) = known.compared {
                    let at = words::clock(at, self.now);
                    tip.push(format!("Compared with {} at {at}: equal", known.name));
                }
            }
        }
        for note in &notes {
            let text = note["text"].as_str().unwrap_or_default();
            if !tip.iter().any(|line| line == text) {
                tip.push(text.to_owned());
            }
        }

        let counted = chosen.iter().filter(|known| known.counted);
        let computers: Vec<_> = counted
            .map(|known| json!({"id":known.id(),"name":known.name,"here":known.here}))
            .collect();
        let mut scope = json!({"computers":computers,"until":until,"state":state,"label":label,
            "tip":tip.join("\n"),"notes":notes});
        if chosen.is_empty() {
            scope["unknown"] = json!(true);
        }
        Ok(scope)
    }

    /// Whether the numbers of a range miss events of a computer that nobody can read.
    fn damage(
        &self,
        db: &Connection,
        known: &Known,
        app: Option<App>,
        range: [i64; 2],
        lost: &Lost,
    ) -> Result<Option<Notice>> {
        let events = lost.get(&known.id()).copied().unwrap_or(0);
        Ok(match damaged(db, known.book, app, range)? {
            Some(Notice::Damaged {
                days,
                sessions,
                others,
                ..
            }) => Some(Notice::Damaged {
                events,
                days,
                sessions,
                others,
            }),
            _ if events > 0 => Some(Notice::Damaged {
                events,
                days: 0,
                sessions: 0,
                others: 0,
            }),
            _ => None,
        })
    }

    /// What Settings > Computers says about each of them, in the same order everywhere, and one line
    /// for all.
    fn settings(&self, db: &Connection) -> Result<Value> {
        let scope = self.scope(db, &Question::default(), &Lost::new())?;
        let said = scope["notes"].as_array().into_iter().flatten();
        let mut note = said
            .filter(|note| note["settings"] == "computers")
            .map(|note| &note["text"]);
        let summary = match note.next().cloned() {
            Some(note) => note,
            None if self.computers.len() == 1 => json!(ALONE),
            None => scope["label"].clone(),
        };
        let mut rows: Vec<&Known> = self.computers.iter().collect();
        rows.sort_by_cached_key(|known| (known.name.to_lowercase(), known.uid));
        let mut all = Vec::new();
        for known in rows {
            let mut notices = known.notices.clone();
            notices.extend(damaged(db, known.book, None, [i64::MIN, i64::MAX])?);
            notices.sort_by_key(Notice::rank);
            let mut said = Vec::new();
            for notice in &notices {
                let mut row = json!({"text":notice.long(known.who(), self.now)});
                if let Some((id, label)) = notice.action(known.who(), self.now) {
                    row["action"] = json!({"id":id,"label":label});
                }
                said.push(row);
            }
            let until = known.until(None);
            let text = match until {
                Until::Time(until) if known.counted => {
                    let mut text = words::complete(until, None, self.now);
                    if let Some(at) = known.compared {
                        let at = words::clock(at, self.now);
                        text += &format!(". Compared at {at}, equal.");
                    }
                    Some(text)
                }
                _ => None,
            };
            all.push(json!({"id":known.id(),"name":known.name,"here":known.here,
                "counted":known.counted,"text":text,"notices":said}));
        }
        Ok(json!({"summary":summary,"computers":all}))
    }
}

impl Known {
    /// The client that is behind while others are not. None when all of them are.
    fn lagging(&self, app: Option<App>, now: i64) -> Option<&'static str> {
        let logs = |client: &&Client| client.logs && app.is_none_or(|app| client.app == app);
        let asked: Vec<_> = self.clients.iter().filter(logs).collect();
        let behind = |client: &&&Client| now - client.until > CURRENT;
        let late: Vec<_> = asked.iter().filter(behind).collect();
        let first = late.iter().min_by_key(|client| client.until)?;
        (late.len() < asked.len()).then(|| first.app.title())
    }
}

/// Events that could not be read, by the identifier of their computer.
type Lost = BTreeMap<String, i64>;

/// None before there is a history.
fn open(
    paths: &Paths,
    resident: Option<&Resident>,
) -> Result<Option<(history::Snapshot, Coverage)>> {
    let folder = Folder::new(&paths.state)?;
    let Some(source) = folder.snapshot()? else {
        return Ok(None);
    };
    let local = folder.local_snapshot()?;
    let peers = local.map(|local| local.peers()).transpose()?;
    let peers = peers.unwrap_or_default();
    let mut known = Coverage::read(&source, &peers, resident, crate::infra::now())?;
    if personal::left_behind(paths)? {
        let own = known.computers.iter_mut().find(|known| known.here);
        let own = own.context("No local history")?;
        own.notices.push(Notice::LeftBehind);
    }
    Ok(Some((source, known)))
}

/// Adds `scope` to the answer of a page.
pub(crate) fn describe(
    paths: &Paths,
    resident: Option<&Resident>,
    question: &Question,
    answer: &mut Value,
) -> Result<()> {
    match open(paths, resident)? {
        Some((source, known)) => known.describe(&source.db, question, answer),
        None => Ok(()),
    }
}

/// The sentences of Settings > Computers.
pub(crate) fn settings(paths: &Paths, resident: Option<&Resident>) -> Result<Value> {
    match open(paths, resident)? {
        Some((source, known)) => known.settings(&source.db),
        None => Ok(json!({"summary":ALONE,"computers":[]})),
    }
}

/// Whether the history of this computer has what the logs of a client say until a time.
pub(crate) fn reaches(db: &Connection, app: App, time: i64) -> Result<bool> {
    let clients = clients(db, 1, None, None, i64::MAX)?;
    let client = clients.iter().find(|client| client.app == app);
    Ok(client.is_some_and(|client| !client.logs || client.until >= time))
}

/// Where the history of a removed computer ends. A key that another one replaced has no end,
/// and one that no longer owns the book says nothing about it.
fn end(db: &Connection, uid: Id, owner: &[u8; 32]) -> Result<Option<i64>> {
    for subject in [fingerprint(&tls::public_key(owner)), uid] {
        let Some(removed) = choices::read(db, Choice::Removed, &subject)? else {
            continue;
        };
        let book: Id = serde_json::from_value(removed["book"].clone())?;
        if let Some(until) = removed["until"].as_i64()
            && book == uid
        {
            return Ok(Some(match until {
                0 => follow::end_db(db, uid)?.unwrap_or(0),
                until => until,
            }));
        }
    }
    Ok(None)
}

fn clients(
    db: &Connection,
    book: i64,
    newest: Option<&Newest>,
    peer: Option<&Peer>,
    now: i64,
) -> Result<Vec<Client>> {
    // What to add to a time of that computer for one of this computer.
    let difference = peer.and_then(|peer| peer.difference).unwrap_or(0);
    let mut query = db.prepare_cached("SELECT body FROM coverage WHERE book=? AND source=?")?;
    let mut found = Vec::new();
    for app in APPS {
        let mut rows = query.query(params![book, app.label()])?;
        let Some(row) = rows.next()? else {
            continue;
        };
        let (time, health, count, reader): (i64, Health, Count, i64) =
            serde_json::from_slice(row.get_ref(0)?.as_blob()?)?;
        let sources = newest.iter().flat_map(|newest| &newest.coverage);
        let later = sources
            .filter(|(source, _)| source == app.label())
            .map(|(_, (_, time))| *time);
        let time = later.chain([time]).max().unwrap_or(time);
        found.push(Client {
            app,
            until: time.saturating_add(difference).min(now),
            told: time,
            logs: count.discovered > 0,
            unreadable: health.failures,
            status: health.status,
            reader,
        });
    }
    Ok(found)
}

fn compared(db: &Connection, uid: Id) -> Result<Option<i64>> {
    if !db.table_exists(None, "follow_compared")? {
        return Ok(None);
    }
    let state = follow::state_db(db, uid)?;
    Ok(state
        .filter(|state| state["equal"] == true)
        .and_then(|state| state["at"].as_i64()))
}

/// Everything that can be said about a computer whatever a page asks.
fn notices(
    db: &Connection,
    known: &Known,
    role: i64,
    peer: Option<&Peer>,
    resident: Option<&Resident>,
    now: i64,
) -> Result<Vec<Notice>> {
    let mut found = Vec::new();
    if known.end.is_some() {
        return Ok(found);
    }
    if known.here {
        found.extend(resident.map(Resident::notices).unwrap_or_default());
        if let Some(at) = meta::int(db, "salvaged")? {
            found.push(Notice::Salvaged {
                at,
                kept: meta::int(db, "salvaged_rows")?.unwrap_or(0),
                returned: meta::int(db, "salvaged_back")?.is_some(),
            });
        }
        if let Some(percent) = importing(db, known)? {
            found.push(Notice::Importing {
                percent: Some(percent),
            });
        }
        if role == 4 && !found.iter().any(|v| matches!(v, Notice::Returning { .. })) {
            found.push(Notice::Returning {
                from: None,
                percent: None,
            });
        }
        let quiet = known.until(None).behind(now) && !known.clients.is_empty();
        if quiet && resident.is_none() {
            found.push(Notice::Idle);
        }
    } else {
        let links = resident.iter().flat_map(|v| &v.peers);
        let link = links.map(|peer| (peer.book, &peer.link));
        let link = link.filter(|(book, _)| *book == known.uid);
        let link = link.map(|(_, link)| link).next();
        found.extend(link.map(Link::notices).unwrap_or_default());
        if resident.is_some_and(|v| v.ahead.contains(&known.uid)) {
            found.push(Notice::Ahead);
        }
        if known.book == NOWHERE {
            // Nothing is on its way.
        } else if !known.counted {
            let (received, total) = arrived(db, known.book)?;
            found.push(Notice::Arriving { received, total });
        } else if known.clients.is_empty() {
            found.push(Notice::Importing { percent: None });
        }
        let connected = link.is_some_and(|link| link.connected);
        let heard = peer.map(|peer| peer.received.unwrap_or(peer.paired));
        if let Some(since) = heard.filter(|heard| now - heard > CURRENT)
            && !connected
        {
            // After a week the button that removes it comes with this sentence only.
            let old = now - since >= SILENT;
            let told = |notice: &Notice| {
                matches!(notice, Notice::Closed { .. }) || matches!(notice, Notice::Blocked) && !old
            };
            if !found.iter().any(told) {
                let tried = link.map_or(0, Link::tried);
                found.push(Notice::Silent { since, tried });
            }
        }
        if let Some(difference) = peer.and_then(|peer| peer.difference)
            && difference.unsigned_abs() > 30_000
        {
            found.push(Notice::Clocks { difference });
        }
        let kinds = unknown(db, known.book)?;
        if kinds > 0 {
            found.push(Notice::Unknown { kinds });
        }
    }
    for client in known.clients.iter().filter(|v| v.unreadable > 0) {
        let reason = Some(client.status.clone());
        found.push(Notice::Unreadable {
            app: client.app.title().into(),
            logs: client.unreadable,
            reason: reason.filter(|status| !status.is_empty() && status != "Ready"),
        });
    }
    Ok(found)
}

/// How much of the logs of this computer is read, before the first statement about them.
fn importing(db: &Connection, known: &Known) -> Result<Option<i64>> {
    let (mut read, mut all) = (0, 0);
    for app in APPS {
        if known.clients.iter().any(|client| client.app == app) {
            continue;
        }
        if let Some(count) = meta::text(db, &format!("count:{}", app.label()))? {
            let count: Count = serde_json::from_str(&count)?;
            read += count.indexed;
            all += count.discovered;
        }
    }
    Ok((all > read).then(|| read * 100 / all))
}

/// The bytes of a copy that is not complete yet, and those that it will have.
fn arrived(db: &Connection, book: i64) -> Result<(i64, i64)> {
    let received = db
        .prepare_cached("SELECT coalesce(sum(length(body)),0) FROM record WHERE book=?")?
        .query_row([book], |r| r.get(0))?;
    let left = if db.table_exists(None, "follow_state")? {
        db.prepare_cached("SELECT coalesce(max(remaining),0) FROM follow_state WHERE book=?")?
            .query_row([book], |r| r.get(0))?
    } else {
        0
    };
    Ok((received, received + left))
}

fn unknown(db: &Connection, book: i64) -> Result<i64> {
    let mut query = db.prepare_cached("SELECT DISTINCT kind FROM proof WHERE book=?")?;
    let kinds = query.query_map([book], |r| r.get(0))?;
    let mut kinds = kinds.collect::<rusqlite::Result<BTreeSet<i64>>>()?;
    kinds.retain(|&kind| Kind::try_from(kind).is_err());
    kinds.extend(books::unread(db, book)?);
    Ok(kinds.len() as i64)
}

/// The days of sessions in a range that no copy here can show.
fn damaged(
    db: &Connection,
    book: i64,
    app: Option<App>,
    [start, end]: [i64; 2],
) -> Result<Option<Notice>> {
    let whole = [start, end] == [i64::MIN, i64::MAX];
    // Beyond every date there is no month, and then none is left out.
    let month = |time: i64, none: i64| facts::Dating::Timestamp.month(time).unwrap_or(none);
    let months = month(start, i64::MIN)..=month(end.saturating_sub(1), i64::MAX);
    let mut query = db.prepare_cached("SELECT key,kind,month FROM missing WHERE book=?")?;
    let mut rows = query.query([book])?;
    let mut found = BTreeSet::new();
    let mut others = 0;
    while let Some(row) = rows.next()? {
        if row.get::<_, i64>(1)? != Kind::Events as i64 {
            let month: i64 = row.get(2)?;
            // What belongs to no time is only told where everything is.
            others += i64::from(whole || month > 0 && months.contains(&month));
            continue;
        }
        // A key is checked before its row is taken in, so an odd one is only damaged itself.
        let Ok((client, thread, day, _)) = facts::events::parse_key(row.get_ref(0)?.as_blob()?)
        else {
            continue;
        };
        let begun = i64::from(day) * DAY;
        if begun < end
            && begun.saturating_add(DAY) > start
            && app.is_none_or(|app| app.number() == client)
        {
            found.insert((client, thread.to_owned(), day));
        }
    }
    let sessions: BTreeSet<_> = found.iter().map(|(app, thread, _)| (app, thread)).collect();
    Ok(
        (!found.is_empty() || others > 0).then_some(Notice::Damaged {
            events: 0,
            days: found.len() as i64,
            sessions: sessions.len() as i64,
            others,
        }),
    )
}
