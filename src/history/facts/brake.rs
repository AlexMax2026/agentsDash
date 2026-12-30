//! Only keys that leave the whole book count. A move in the same batch cancels out.
use crate::history::store::{DAY, meta};
use anyhow::Result;

#[derive(Debug)]
pub(crate) struct Paused {
    pub count: i64,
    pub digest: String,
}
impl std::fmt::Display for Paused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "History paused before removing {} events in 24 hours",
            self.count
        )
    }
}
impl std::error::Error for Paused {}
use rusqlite::{Connection, params};
use std::collections::HashSet;
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Cause {
    Normal,
    Conversion,
    Calibration,
    ReaderUpgrade,
    Recovery,
    Reduction,
}
#[derive(Default)]
pub struct Removals {
    gone: HashSet<u64>,
    added: HashSet<u64>,
}
impl Removals {
    pub fn remove(&mut self, k: u64) {
        self.gone.insert(k);
    }
    pub fn retain(&mut self, k: u64) {
        self.added.insert(k);
    }
    pub fn check(&self, db: &Connection, at: i64, total: i64, cause: Cause) -> Result<()> {
        if cause != Cause::Normal || self.gone.is_empty() {
            return Ok(());
        }
        let ready: bool = db.query_row("SELECT value FROM meta WHERE key='imported'", [], |r| {
            r.get(0)
        })?;
        if !ready {
            return Ok(());
        }
        db.execute("DELETE FROM removals WHERE at<=?", [at.saturating_sub(DAY)])?;
        let mut insert = db.prepare_cached("INSERT OR IGNORE INTO removals VALUES(?,?)")?;
        let mut removed = 0;
        for k in self.gone.difference(&self.added) {
            removed += insert.execute(params![at, k.to_le_bytes()])?;
        }
        if removed == 0 {
            return Ok(());
        }
        let n: i64 = db.query_row("SELECT count(DISTINCT event) FROM removals", [], |r| {
            r.get(0)
        })?;
        if n > 1000 && n.saturating_mul(20) > total {
            let mut keys: Vec<_> = self.gone.difference(&self.added).copied().collect();
            keys.sort_unstable();
            let mut hash = blake3::Hasher::new();
            for key in keys {
                hash.update(&key.to_le_bytes());
            }
            let digest = hash.finalize().to_hex().to_string();
            // Consume the approval in this same transaction. If the source
            // changed while a question was open, it needs a new decision.
            if meta::text(db, "approved_removals")?.as_ref() == Some(&digest) {
                db.execute("DELETE FROM meta WHERE key='approved_removals'", [])?;
                db.execute("DELETE FROM removals", [])?;
            } else {
                return Err(Paused { count: n, digest }.into());
            }
        }
        Ok(())
    }
}
