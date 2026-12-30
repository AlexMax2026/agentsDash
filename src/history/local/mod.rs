//! Machine-local settings, trust decisions and bounded connection history.
use super::Folder;
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize, de::DeserializeOwned};

pub type Id = [u8; 16];
pub(crate) const UNREPORTED: &str = "—";

// Before the first hostname announcement, old peer rows can contain manual
// labels. Clear only that column, preserving pairing keys and contact history.
fn prepare_hostnames(db: &Connection) -> Result<()> {
    if db.execute(
        "INSERT OR IGNORE INTO setting VALUES('hostnames', ?)",
        [b"true"],
    )? > 0
    {
        db.execute("UPDATE peer SET name=?", [UNREPORTED])?;
    }
    Ok(())
}

pub(crate) fn valid_name(name: &str) -> bool {
    !name.trim().is_empty() && name.len() <= 255 && !name.contains(char::is_control)
}

/// Synthetic hosts in the unit tests share a kernel but have independent histories.
pub(crate) fn hostname(_db: &Connection) -> Result<String> {
    Ok(crate::infra::platform::hostname()?)
}

/// The direct peer announces its hostname even before history arrives. For a
/// relayed or removed computer only the owner's published record is available.
pub(crate) fn computer_name(
    db: &Connection,
    uid: Id,
    peer: Option<&Peer>,
    here: bool,
) -> Result<String> {
    if here {
        return hostname(db);
    }
    if let Some(peer) = peer {
        return Ok(peer.name.clone());
    }
    Ok(super::facts::choices::published_name(db, &uid)?.unwrap_or_else(|| UNREPORTED.into()))
}

/// The name of a connection key in every table and decision.
pub fn fingerprint(public: &[u8]) -> Id {
    blake3::hash(public).as_bytes()[..16].try_into().unwrap()
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Peer {
    pub id: Id,
    pub public: Vec<u8>,
    pub book: Id,
    pub name: String,
    pub system: String,
    pub addresses: Vec<String>,
    pub port: u16,
    pub paired: i64,
    pub last_address: Option<String>,
    pub caller: Option<bool>,
    pub received: Option<i64>,
    pub difference: Option<i64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Contact {
    pub peer: Id,
    pub began: i64,
    pub ended: i64,
    pub caller: bool,
    pub address: String,
    pub rows_in: i64,
    pub rows_out: i64,
    pub bytes_in: i64,
    pub bytes_out: i64,
    pub difference: Option<i64>,
    pub result: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Machine {
    pub hint: Option<Id>,
    pub system: String,
}
fn hex(id: &Id) -> String {
    format!("{:032x}", u128::from_be_bytes(*id))
}

pub struct Local {
    db: Connection,
}

impl Folder {
    pub fn local(&self) -> Result<Local> {
        Ok(Local {
            db: self.local_db(true)?.context("No local settings")?,
        })
    }
    pub fn local_snapshot(&self) -> Result<Option<Local>> {
        Ok(self.local_db(false)?.map(|db| Local { db }))
    }
}

/// For several settings that change together, in a transaction.
pub(crate) fn put<T: Serialize>(db: &Connection, key: &str, value: &T) -> Result<()> {
    db.prepare_cached(
        "INSERT INTO setting VALUES(?,?) ON CONFLICT(key)
        DO UPDATE SET value=excluded.value WHERE value IS NOT excluded.value",
    )?
    .execute(params![key, serde_json::to_vec(value)?])?;
    Ok(())
}

impl Local {
    /// To write. It begins with the lock, because one that has read before cannot get it any more once
    /// another connection has written.
    pub(crate) fn transaction(&mut self) -> Result<rusqlite::Transaction<'_>> {
        let lock = rusqlite::TransactionBehavior::Immediate;
        Ok(self.db.transaction_with_behavior(lock)?)
    }
    pub fn get<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        let bytes: Option<Vec<u8>> = self
            .db
            .prepare_cached("SELECT value FROM setting WHERE key=?")?
            .query_row([key], |r| r.get(0))
            .optional()?;
        Ok(bytes.map(|b| serde_json::from_slice(&b)).transpose()?)
    }
    pub fn set<T: Serialize>(&self, key: &str, value: &T) -> Result<()> {
        put(&self.db, key, value)
    }
    /// When the price page of each provider was asked for.
    pub(crate) fn asked(&self) -> Result<Vec<(String, i64)>> {
        let mut q = self.db.prepare("SELECT provider,time FROM asked")?;
        let rows = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub(crate) fn ask(&mut self, pages: &[(&str, i64)]) -> Result<()> {
        let tx = self.db.transaction()?;
        for (provider, time) in pages {
            tx.execute(
                "INSERT OR REPLACE INTO asked VALUES(?,?)",
                params![provider, time],
            )?;
        }
        Ok(tx.commit()?)
    }
    pub fn clear(&self, key: &str) -> Result<()> {
        self.db.execute("DELETE FROM setting WHERE key=?", [key])?;
        Ok(())
    }
    pub fn peers(&self) -> Result<Vec<Peer>> {
        let mut statement = self.db.prepare(
            "SELECT id,public,book,
            CASE WHEN EXISTS(SELECT 1 FROM setting WHERE key='hostnames') THEN name ELSE ? END,
            system,addresses,port,paired,last_address,caller,received,difference
            FROM peer ORDER BY paired,id",
        )?;
        let mut rows = statement.query([UNREPORTED])?;
        let mut list = Vec::new();
        while let Some(r) = rows.next()? {
            let p = Peer {
                id: r.get(0)?,
                public: r.get(1)?,
                book: r.get(2)?,
                name: r.get(3)?,
                system: r.get(4)?,
                addresses: serde_json::from_str(r.get_ref(5)?.as_str()?)?,
                port: r.get(6)?,
                paired: r.get(7)?,
                last_address: r.get(8)?,
                caller: r.get(9)?,
                received: r.get(10)?,
                difference: r.get(11)?,
            };
            p.validate()?;
            list.push(p);
        }
        Ok(list)
    }
    /// The caller has already authenticated both ends of the same TLS stream.
    pub fn pair(&mut self, peer: &Peer) -> Result<()> {
        peer.validate()?;
        let tx = self.db.transaction()?;
        prepare_hostnames(&tx)?;
        tx.execute("INSERT INTO peer(id,public,book,name,system,addresses,port,paired)
            VALUES(?,?,?,?,?,?,?,?) ON CONFLICT(id) DO UPDATE SET
            book=excluded.book,name=excluded.name,system=excluded.system,addresses=excluded.addresses,
            port=excluded.port,paired=excluded.paired,last_address=NULL,caller=NULL,received=NULL,difference=NULL
            WHERE peer.public=excluded.public",
            params![peer.id,peer.public,peer.book,peer.name,peer.system,serde_json::to_string(&peer.addresses)?,peer.port,peer.paired])?;
        ensure!(tx.changes() == 1, "The local public key does not match");
        tx.execute("DELETE FROM unwanted WHERE book=?", [peer.book])?;
        tx.commit()?;
        Ok(())
    }
    /// What a computer said about its machine while pairing. It outlives the
    /// pairing, because a reinstalled computer comes back with another key.
    pub fn describe(&self, peer: Id, machine: &Machine) -> Result<()> {
        self.set(&format!("machine/{}", hex(&peer)), machine)
    }
    pub fn machine(&self, book: Id) -> Result<Option<Machine>> {
        self.get(&format!("owner/{}", hex(&book)))
    }
    /// The computer with this key owns `book` now. An older entry of the
    /// same computer gives way. True when something changed.
    pub fn confirm(&mut self, id: Id, book: Id) -> Result<bool> {
        let machine: Option<Machine> = self.get(&format!("machine/{}", hex(&id)))?;
        if let Some(machine) = machine
            && self.machine(book)?.as_ref() != Some(&machine)
        {
            self.set(&format!("owner/{}", hex(&book)), &machine)?;
        }
        let tx = self.db.transaction()?;
        let old = tx.execute("DELETE FROM peer WHERE book=? AND id<>?", params![book, id])?;
        let new = tx.execute(
            "UPDATE peer SET book=?1 WHERE id=?2 AND book<>?1",
            params![book, id],
        )?;
        tx.commit()?;
        Ok(old + new > 0)
    }
    /// The connection key is replaced. No computer knows the new one yet.
    pub fn disconnect(&self) -> Result<()> {
        self.db.execute("DELETE FROM peer", [])?;
        Ok(())
    }
    /// `unwanted`: its history is not taken from anybody any more. The removal is a
    /// shared choice, so the exchange can have taken the computer off the list first.
    pub fn remove(&mut self, id: Id, unwanted: Option<Id>) -> Result<()> {
        let tx = self.db.transaction()?;
        if let Some(book) = unwanted {
            tx.execute("INSERT OR IGNORE INTO unwanted VALUES(?)", [book])?;
        }
        tx.execute("DELETE FROM peer WHERE id=?", [id])?;
        tx.commit()?;
        Ok(())
    }
    pub fn unwanted(&self) -> Result<Vec<Id>> {
        let mut q = self.db.prepare("SELECT book FROM unwanted ORDER BY book")?;
        Ok(q.query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    }
    /// What the computer says about itself on every connection. True when
    /// something changed.
    pub fn readdress(&mut self, peer: &Peer) -> Result<bool> {
        peer.validate()?;
        let addresses = serde_json::to_string(&peer.addresses)?;
        let tx = self.db.transaction()?;
        prepare_hostnames(&tx)?;
        let changed = tx.execute(
            "UPDATE peer SET addresses=?1,port=?2,name=?3,system=?4 WHERE id=?5
             AND (addresses<>?1 OR port<>?2 OR name<>?3 OR system<>?4)",
            params![addresses, peer.port, peer.name, peer.system, peer.id],
        )? > 0;
        tx.commit()?;
        Ok(changed)
    }
    /// A connection that stays open is one row, which `row` names again after the
    /// first time. `reached`: the other computer answered.
    pub fn record(&mut self, row: Option<i64>, c: &Contact, reached: bool) -> Result<i64> {
        let tx = self.db.transaction()?;
        ensure!(
            c.result.len() <= 128 && c.address.len() <= 128,
            "Invalid connection summary"
        );
        if reached {
            tx.execute(
                "UPDATE peer SET last_address=coalesce(nullif(?,''),last_address),
                caller=?,received=?,difference=coalesce(?,difference) WHERE id=?",
                params![c.address, c.caller, c.ended, c.difference, c.peer],
            )?;
        }
        tx.execute(
            "INSERT OR REPLACE INTO contact VALUES(?,?,?,?,?,?,?,?,?,?,?,?)",
            params![
                row,
                c.peer,
                c.began,
                c.ended,
                c.caller,
                c.address,
                c.rows_in,
                c.rows_out,
                c.bytes_in,
                c.bytes_out,
                c.difference,
                c.result
            ],
        )?;
        let row = tx.last_insert_rowid();
        tx.execute("DELETE FROM contact WHERE id <= (SELECT id FROM contact ORDER BY id DESC LIMIT 1 OFFSET 200)",[])?;
        tx.commit()?;
        Ok(row)
    }
    pub fn contacts(&self, peer: Id) -> Result<Vec<Contact>> {
        let mut q=self.db.prepare("SELECT began,ended,caller,address,rows_in,rows_out,bytes_in,bytes_out,difference,result
            FROM contact WHERE peer=? ORDER BY id DESC LIMIT 200")?;
        Ok(q.query_map([peer], |r| {
            Ok(Contact {
                peer,
                began: r.get(0)?,
                ended: r.get(1)?,
                caller: r.get(2)?,
                address: r.get(3)?,
                rows_in: r.get(4)?,
                rows_out: r.get(5)?,
                bytes_in: r.get(6)?,
                bytes_out: r.get(7)?,
                difference: r.get(8)?,
                result: r.get(9)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
    }
}

impl Peer {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.public.len() == 44 && self.id == fingerprint(&self.public),
            "Incorrect computer fingerprint"
        );
        ensure!(
            (17460..=17475).contains(&self.port)
                && self.addresses.len() <= 16
                && self
                    .addresses
                    .iter()
                    .all(|ip| ip.parse::<std::net::Ipv4Addr>().is_ok()
                        || ip
                            .strip_suffix(".local")
                            .is_some_and(|host| !host.is_empty()
                                && host.len() <= 63
                                && host.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))),
            "Invalid computer addresses"
        );
        ensure!(
            valid_name(&self.name) && !self.system.is_empty() && self.system.len() <= 64,
            "Invalid computer name"
        );
        Ok(())
    }
}
