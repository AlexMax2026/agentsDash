//! Which history this computer goes on with. Both sides of a pairing look at
//! the same facts, and each one decides only about its own book.
use super::*;
use crate::{
    history::follow::{self, Have, Owner, TakeBack},
    history::store::meta,
};
use rusqlite::Connection;

/// Sent only after the one-time code is proven. A pairing message has 8 KiB.
#[derive(Clone, Serialize, Deserialize, Default)]
pub(super) struct Identity {
    #[serde(default)]
    pub hint: Option<Id>,
    pub name: String,
    #[serde(default)]
    pub hostname: bool,
    pub system: String,
    pub book: Id,
    pub port: u16,
    pub addresses: Vec<String>,
    #[serde(default)]
    pub owner: Owner,
    #[serde(default)]
    pub life: i64,
    #[serde(default)]
    pub shared: bool,
    #[serde(default)]
    pub leaving: bool,
    /// The stored value. Only when no computer has one does a pairing set it.
    #[serde(default)]
    pub words: Option<bool>,
    #[serde(default)]
    pub holds: Vec<Held>,
    /// The key of the other computer was removed here, which it cannot know yet.
    #[serde(default)]
    pub refused: Option<link::Removal>,
}
impl Identity {
    pub fn received(value: Value) -> Result<Self> {
        let mut identity: Self = serde_json::from_value(value)?;
        if !identity.hostname {
            identity.name = crate::history::local::UNREPORTED.into();
            for held in &mut identity.holds {
                held.name = crate::history::local::UNREPORTED.into();
            }
        }
        Ok(identity)
    }
}
pub(super) const HELD: usize = 12;

/// A copy of some other computer's history.
#[derive(Clone, Serialize, Deserialize, Default)]
pub(super) struct Held {
    pub book: Id,
    pub owner: Owner,
    pub life: i64,
    pub name: String,
    pub system: String,
    pub hint: Option<Id>,
    pub connected: bool,
    pub seen: Option<i64>,
}

/// Why this computer cannot go on with its book, even with a new key.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Leave {
    /// Another computer was put in its place.
    Successor = 1,
    /// Two installations with one key are in use.
    Copy,
}
impl Leave {
    fn read(db: &Connection) -> Result<Option<Self>> {
        Ok(match meta::int(db, "leave")? {
            Some(1) => Some(Self::Successor),
            Some(2) => Some(Self::Copy),
            _ => None,
        })
    }
    pub fn save(self, db: &Connection) -> Result<()> {
        meta::set_int(db, "leave", self as i64)
    }
}

#[derive(Clone)]
pub(super) struct Side {
    pub book: Id,
    pub key: Owner,
    pub owner: Owner,
    pub life: i64,
    pub shared: bool,
    pub leave: Option<Leave>,
    /// The folder came from another machine.
    pub moved: bool,
    pub hint: Id,
    /// Books that this computer already left on purpose.
    pub former: Vec<Id>,
    /// Books whose computers are connected right here.
    pub near: Vec<Id>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Verdict {
    Keep,
    /// The same book in a new generation. Another computer may know another owner.
    Advance(Option<Owner>, i64),
    /// The book belongs to another computer. This one starts its own.
    Yield,
    /// This machine once wrote that book. It takes it back.
    Take(Id),
    Ask(Id),
}

pub(super) fn leaving(db: &Connection) -> Result<bool> {
    Ok(Leave::read(db)?.is_some())
}
/// The new key was made, and no generation of the book names it yet.
pub(super) fn unsettled(db: &Connection, key: &Owner) -> Result<bool> {
    let owner: Option<Owner> =
        db.query_row("SELECT owner FROM book WHERE id=1", [], |r| r.get(0))?;
    Ok(owner.is_some_and(|owner| owner != *key))
}
impl Side {
    pub fn read(db: &Connection, key: Owner, hint: Id, near: Vec<Id>) -> Result<Self> {
        let (book, owner, life): (Id, Option<Owner>, i64) =
            db.query_row("SELECT uid,owner,life FROM book WHERE id=1", [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?;
        let former = db
            .prepare("SELECT unhex(substr(key,8)) FROM meta WHERE key LIKE 'former:%'")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Self {
            book,
            key,
            owner: owner.unwrap_or(key),
            life,
            shared: follow::shared_db(db)?,
            leave: Leave::read(db)?,
            moved: machine::bound(db)?.is_some_and(|bound| bound != hint),
            hint,
            former,
            near,
        })
    }
}

/// `typed` is the side that entered the code.
pub(super) fn decide(me: &Side, other: &Identity, other_key: Owner, typed: bool) -> Verdict {
    let unsettled = me.owner != me.key;
    if other.book == me.book {
        // The key that the highest generation names keeps the book.
        let names = |key: &Owner| {
            me.life >= other.life && me.owner == *key
                || other.life >= me.life && other.owner == *key
        };
        let keeps = if me.leave.is_some() != other.leaving {
            other.leaving
        } else {
            match (names(&me.key), names(&other_key)) {
                (true, false) => true,
                (false, true) => false,
                _ if me.shared != other.shared => me.shared,
                _ => !typed,
            }
        };
        return match (keeps, unsettled) {
            (false, _) => Verdict::Yield,
            (true, true) => Verdict::Advance(None, other.life),
            (true, false) => Verdict::Keep,
        };
    }
    let connected = |h: &Held| h.connected || me.near.contains(&h.book);
    let held = other.holds.iter().find(|h| h.book == me.book);
    if me.leave == Some(Leave::Copy) {
        return Verdict::Yield;
    }
    let mut own = unsettled.then_some(Verdict::Advance(None, me.life));
    if let Some(h) = held {
        let same = h.hint == Some(me.hint);
        let foreign = h.owner != me.owner
            && h.owner != me.key
            && (h.life > me.life || h.life == me.life && !me.shared);
        if !same && me.leave.is_some() {
            return Verdict::Yield;
        }
        if !same && (foreign || me.moved) {
            return if connected(h) {
                Verdict::Yield
            } else {
                Verdict::Ask(me.book)
            };
        }
        if foreign {
            own = Some(Verdict::Advance(Some(h.owner), h.life));
        }
    } else if me.leave.is_some() {
        return Verdict::Yield;
    } else if me.moved {
        return Verdict::Ask(me.book);
    }
    let others = other
        .holds
        .iter()
        .filter(|h| h.book != me.book && !me.former.contains(&h.book));
    if let Some(h) = others
        .clone()
        .filter(|h| h.hint == Some(me.hint))
        .max_by_key(|h| (!connected(h), h.seen, h.life))
    {
        if !connected(h) {
            return Verdict::Take(h.book);
        }
        // Heard a moment ago, or a second installation with this hardware. Only
        // the user knows which.
        if !me.shared {
            return Verdict::Ask(h.book);
        }
    }
    if let Some(own) = own {
        return own;
    }
    if !me.shared
        && let Some(h) = others
            .filter(|h| h.system == std::env::consts::OS && !connected(h))
            .max_by_key(|h| h.seen)
    {
        return Verdict::Ask(h.book);
    }
    Verdict::Keep
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Eq)]
enum Action {
    Replace,
    Additional(Id),
}
/// A decision that waits for the user, or for the computer that holds the book.
/// Kept with the history, because it decides what may leave this computer.
#[derive(Clone, Serialize, Deserialize, Debug)]
pub(super) struct Claim {
    pub book: Id,
    pub with: Id,
    made: i64,
    name: String,
    seen: Option<i64>,
    owner: Option<Owner>,
    life: i64,
    action: Option<Action>,
}
impl Claim {
    pub fn read(db: &Connection) -> Result<Option<Self>> {
        meta::text(db, "claim")?
            .map(|text| Ok(serde_json::from_str(&text)?))
            .transpose()
    }
    fn save(&self, db: &Connection) -> Result<()> {
        meta::set_text(db, "claim", &serde_json::to_string(self)?)
    }
    /// The pairing did not finish, or its computer was removed before the answer.
    pub fn abandoned(&self, peers: &[Id]) -> bool {
        now().saturating_sub(self.made) > 120_000 && !peers.contains(&self.with)
    }
    pub fn question(&self) -> Option<Value> {
        if self.action.is_some() {
            return None;
        }
        let seen = self
            .seen
            .map(|time| format!(" (last seen {})", date(time)))
            .unwrap_or_default();
        Some(json!({
            "id":"place","title":format!("In place of {}{seen}, or an additional computer?",self.name),
            "detail":format!("Replacing {} continues its history and deactivates its connection key. Adding a computer keeps both histories separate. Local collection continues without sharing until you choose.",self.name),
            "actions":[{"id":"replace","label":format!("In place of {}",self.name)},
                {"id":"additional","label":"An additional computer"}]
        }))
    }
}
pub(super) fn drop_claim(db: &Connection) -> Result<()> {
    db.execute("DELETE FROM meta WHERE key='claim'", [])?;
    Ok(())
}
pub(super) fn date(time: i64) -> String {
    use chrono::TimeZone;
    chrono::Local
        .timestamp_millis_opt(time)
        .single()
        .map(|t| t.format("%-d %b").to_string())
        .unwrap_or_default()
}
#[derive(Clone, Copy)]
pub(super) struct Own {
    pub key: Owner,
    pub hint: Id,
}
impl Own {
    fn book(db: &Connection) -> Result<Id> {
        Ok(db.query_row("SELECT uid FROM book WHERE id=1", [], |r| r.get(0))?)
    }
    fn remember(self, db: &Connection) -> Result<()> {
        if machine::bound(db)?.is_none() {
            machine::remember(db, self.hint)?;
        }
        Ok(())
    }
    pub fn settle(
        self,
        db: &Connection,
        verdict: Verdict,
        other: &Identity,
        with: Id,
    ) -> Result<()> {
        let book = Self::book(db)?;
        let (target, action) = match verdict {
            Verdict::Keep => {
                self.remember(db)?;
                return Ok(());
            }
            Verdict::Advance(previous, life) => {
                follow::advance_db(db, self.key, self.hint, previous, life)?;
                return Ok(());
            }
            Verdict::Yield => (
                book,
                Some(Action::Additional(fastrand::u128(..).to_be_bytes())),
            ),
            Verdict::Take(target) => (target, Some(Action::Replace)),
            Verdict::Ask(target) => (target, None),
        };
        let held = other.holds.iter().find(|h| h.book == target);
        let name = crate::history::local::hostname(db)?;
        let claim = Claim {
            book: target,
            with,
            made: now(),
            name: held.map_or(name, |h| h.name.clone()),
            seen: held.and_then(|h| h.seen),
            owner: held.map(|h| h.owner),
            life: held.map_or(0, |h| h.life),
            action,
        };
        claim.save(db)
    }
    pub fn answer(self, db: &Connection, action: &str, peers: &[Id]) -> Result<()> {
        let mut claim = Claim::read(db)?
            .filter(|c| c.action.is_none())
            .context("This question is no longer pending")?;
        let own = claim.book == Self::book(db)?;
        match action {
            // The holder decides with the next check whether rows come back.
            "replace" if own => {
                follow::advance_db(db, self.key, self.hint, claim.owner, claim.life)
            }
            "replace" => {
                claim.action = Some(Action::Replace);
                claim.save(db)
            }
            "additional" if own => {
                let uid = fastrand::u128(..).to_be_bytes();
                claim.action = Some(Action::Additional(uid));
                claim.save(db)?;
                if peers.contains(&claim.with) {
                    Ok(())
                } else {
                    self.split(db, uid)
                }
            }
            "additional" => drop_claim(db),
            _ => bail!("Unknown answer"),
        }
    }
    /// Goes on with a decision when a holder of the book answers.
    pub fn step(self, db: &Connection, peer: Id, other: &[Have]) -> Result<Option<follow::Page>> {
        self.remember(db)?;
        let Some(claim) = Claim::read(db)? else {
            return Ok(None);
        };
        let Some(action) = claim.action else {
            return Ok(None);
        };
        // An unwanted book is listed without a generation.
        let mut held = other.iter().filter(|h| h.life > 0);
        if let Some(holder) = held.find(|h| h.book == claim.book) {
            if !holder.ready() {
                return Ok(None);
            }
            let action = match action {
                Action::Replace => TakeBack::Replace(self.key),
                Action::Additional(book) => TakeBack::Additional {
                    book,
                    owner: self.key,
                },
            };
            return follow::begin_db(db, holder, action).map(Some);
        }
        if claim.with == peer {
            // It gave its copy away since the pairing.
            match action {
                Action::Replace => drop_claim(db)?,
                Action::Additional(book) => self.split(db, book)?,
            }
        }
        Ok(None)
    }
    fn split(self, db: &Connection, book: Id) -> Result<()> {
        follow::split_db(db, book, self.key)?;
        self.remember(db)
    }
    /// The computer that a decision or a take-back waited for is not paired any
    /// more. With no other one left the next pairing decides again.
    pub fn forsake(self, db: &Connection, others: bool) -> Result<()> {
        follow::release_db(db)?;
        let own = Self::book(db)?;
        match Claim::read(db)? {
            Some(Claim {
                book,
                action: Some(Action::Additional(uid)),
                ..
            }) if book == own => return self.split(db, uid),
            Some(claim) if claim.book == own && others => return Ok(()),
            Some(_) => drop_claim(db)?,
            None => {}
        }
        if others && unsettled(db, &self.key)? {
            self.split(db, fastrand::u128(..).to_be_bytes())?;
        }
        Ok(())
    }
    /// Nothing of the own book leaves before it is clear whose it is.
    pub fn held_back(self, db: &Connection) -> Result<bool> {
        Ok(unsettled(db, &self.key)? || Claim::read(db)?.is_some() || follow::copied(db)?)
    }
}
