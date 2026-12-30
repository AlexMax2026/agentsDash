//! What each session used since it started, however long ago that was.
use super::{
    super::parts::{Named, Prices},
    threads::Thread,
};
use crate::history::store::read::Snapshot;
use anyhow::Result;
use serde::Serialize;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Default, Serialize)]
pub(super) struct Total {
    pub tokens: i64,
    pub usd: f64,
    /// Responses without a list price.
    pub unpriced: usize,
}
impl Total {
    pub(super) fn add(&mut self, tokens: i64, usd: Option<f64>) {
        self.tokens += tokens;
        self.usd += usd.unwrap_or(0.);
        self.unpriced += usd.is_none() as usize;
    }

    /// Adds everything that one session used itself.
    fn add_session(
        &mut self,
        snapshot: &Snapshot,
        session: u32,
        prices: Option<&Prices>,
    ) -> Result<()> {
        snapshot.session_sums(session, |part| {
            if part.sums.responses > 0 {
                let cost = Named::new(snapshot, prices, part)?.estimate();
                self.tokens += part.sums.total.unwrap_or(0);
                self.usd += cost.map_or(0., |cost| cost.usd());
                self.unpriced += part.sums.responses as usize - cost.map_or(0, |cost| cost.priced);
            }
            Ok(())
        })
    }
}

/// The usage of each listed session with all its subagents. Those that finished long ago are not
/// among the threads.
pub(super) fn totals(
    snapshot: &Snapshot,
    threads: &[Thread],
    roots: &[usize],
    prices: Option<&Prices>,
) -> Result<HashMap<usize, Total>> {
    let listed = || (0..threads.len()).filter(|&i| roots[i] == i);
    // Each session counts once, toward one root.
    let mut counted: HashSet<_> = listed().map(|i| threads[i].session).collect();
    let mut totals = HashMap::new();
    for i in listed() {
        let mut total = Total::default();
        for session in snapshot.family(threads[i].session, &mut counted)? {
            total.add_session(snapshot, session, prices)?;
        }
        totals.insert(i, total);
    }
    Ok(totals)
}
