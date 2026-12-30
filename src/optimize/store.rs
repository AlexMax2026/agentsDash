//! Where Resources keeps its settings, its last scan and the inventory of Xcode: rows of here.sqlite3.
//! Only the resident process works on them, so locks in memory keep two of its operations apart.
use crate::{
    history::{Folder, personal},
    infra::paths::Paths,
};
use anyhow::{Context, Result};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Serialize, de::DeserializeOwned};
use std::sync::{Mutex, MutexGuard, PoisonError, TryLockError};

// The keys of the rows. The previous version had files of these names.
pub(super) const SETTINGS: &str = "resources.json";
pub(super) const SCAN: &str = "resources-scan.json";
#[cfg(target_os = "macos")]
pub(super) const XCODE: &str = "resources-xcode.json";

/// What only one operation does at a time. Whoever needs two takes them in this order.
#[derive(Clone, Copy)]
pub(super) enum Gate {
    Storage,
    Scan,
    Action,
    State,
}

#[derive(Default)]
pub(super) struct Locks([Mutex<()>; 4]);

pub(super) type Held<'a> = MutexGuard<'a, ()>;

pub(super) struct Store<'a> {
    paths: &'a Paths,
    locks: &'a Locks,
}

impl<'a> Store<'a> {
    pub fn new(paths: &'a Paths, locks: &'a Locks) -> Self {
        Self { paths, locks }
    }

    pub fn lock(&self, gate: Gate) -> Held<'a> {
        let lock = &self.locks.0[gate as usize];
        lock.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn try_lock(&self, gate: Gate) -> Option<Held<'a>> {
        match self.locks.0[gate as usize].try_lock() {
            Ok(lock) => Some(lock),
            Err(TryLockError::Poisoned(lock)) => Some(lock.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        }
    }

    /// None before anything was stored.
    fn rows(&self, write: bool) -> Result<Option<Connection>> {
        personal::here(self.paths)?;
        Folder::new(&self.paths.state)?.local_db(write)
    }

    pub fn read<T: DeserializeOwned>(&self, name: &str) -> Result<Option<T>> {
        let Some(here) = self.rows(false)? else {
            return Ok(None);
        };
        let row = "SELECT data FROM resource WHERE key=? AND time=0";
        let data: Option<Vec<u8>> = here.query_row(row, [name], |r| r.get(0)).optional()?;
        let value = data.map(|data| serde_json::from_slice(&data)).transpose();
        value.with_context(|| format!("Could not read {name}"))
    }

    pub fn write(&self, name: &str, value: &impl Serialize) -> Result<()> {
        let here = self.rows(true)?.context("Missing settings")?;
        here.execute(
            "INSERT INTO resource VALUES(?,0,?)
             ON CONFLICT(key,time) DO UPDATE SET data=excluded.data",
            params![name, serde_json::to_vec(value)?],
        )?;
        Ok(())
    }
}
