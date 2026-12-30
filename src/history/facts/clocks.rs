//! The lower book ID owns the timeline. Never rewrite a stored observation.
use crate::history::local::Id;
use anyhow::{Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Default, Debug, Clone)]
pub(crate) struct Clock {
    time: i64,
    periods: Vec<(i64, i64)>,
}

fn source(book: Id) -> String {
    format!("clocks/{:032x}", u128::from_be_bytes(book))
}

impl Clock {
    pub fn load(db: &Connection, origin: Id, other: Id) -> Result<Self> {
        let value: Option<Vec<u8>> = db
            .prepare_cached(
                "SELECT c.body FROM coverage c JOIN book b ON b.id=c.book
            WHERE b.uid=? AND b.role IN(1,2,4) AND c.source=? AND c.format=1",
            )?
            .query_row(params![origin, source(other)], |r| r.get(0))
            .optional()?;
        let clock: Self = value
            .map(|bytes| serde_json::from_slice(&bytes))
            .transpose()?
            .unwrap_or_default();
        ensure!(
            clock.periods.len() <= 100 && clock.periods.windows(2).all(|w| w[0].0 <= w[1].0),
            "Invalid clock intervals"
        );
        Ok(clock)
    }
    pub fn shift(&self, at: i64) -> i64 {
        let offset = self
            .periods
            .iter()
            .rev()
            .find(|(start, _)| *start <= at)
            .or_else(|| self.periods.first())
            .map_or(0, |&(_, d)| d);
        if offset.unsigned_abs() > 30_000 {
            offset
        } else {
            0
        }
    }
    pub fn adjusted(&self, at: i64) -> i64 {
        at.saturating_add(self.shift(at))
    }
    pub fn observe(db: &Connection, other: Id, local_at: i64, remote_at: i64) -> Result<()> {
        let (uid, head): (Id, i64) = db
            .prepare_cached("SELECT uid,head FROM book WHERE id=1")?
            .query_row([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        if uid >= other || remote_at <= 0 {
            return Ok(());
        }
        let difference = local_at.saturating_sub(remote_at);
        let mut clock = Self::load(db, uid, other)?;
        if clock
            .periods
            .last()
            .is_some_and(|&(_, last)| last.abs_diff(difference) <= 5_000)
        {
            return Ok(());
        }
        if clock.periods.is_empty() && difference.unsigned_abs() <= 30_000 {
            return Ok(());
        }
        // A corrected system clock can move backwards. A new interval
        // supersedes any part of the old timeline at the same wall time.
        clock.periods.retain(|&(start, _)| start < remote_at);
        clock.periods.push((remote_at, difference));
        if clock.periods.len() > 100 {
            clock.periods.remove(0);
        }
        clock.time = local_at.max(clock.time.saturating_add(1));
        db.prepare_cached("INSERT OR REPLACE INTO coverage VALUES(1,?,?,1,?)")?
            .execute(params![source(other), head, serde_json::to_vec(&clock)?])?;
        Ok(())
    }
}
