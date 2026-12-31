//! The sessions of other computers in a report of this one. The computer of a session says what it
//! does now. Its events, which are here too, say what it did.
use super::{
    Known, Step, id,
    logs::About,
    record::Record,
    state::State,
    threads::Thread,
    together::{Computer, Now, correction},
};
use crate::{
    history::Folder,
    history::store::read::{Labels, Reach, Snapshot},
    infra::paths::Paths,
};
use anyhow::{Context, Result};
use serde::Serialize;
use std::collections::HashMap;

/// A copy of a history says once a minute how far it goes. Until then nothing is missing.
const LAG: i64 = 2 * 60_000;

/// Every computer whose history a page counts, with what the resident process knows of its sessions.
pub(super) struct Everyone {
    pub now: Now,
    /// By the number of the root thread, the computer that says more about the session than the logs
    /// of this one.
    theirs: HashMap<usize, Theirs>,
}
struct Theirs {
    computer: usize,
    record: Option<Record>,
}

pub(super) struct Told<'a> {
    pub computer: &'a Computer,
    pub record: Option<&'a Record>,
    pub state: State,
    pub step: Option<Step>,
    /// Nothing is known of the session after this moment.
    pub seen: i64,
}

impl Everyone {
    pub(super) fn new(known: &Known, snapshot: &Snapshot, reach: &Reach) -> Result<Self> {
        let mut now = known.now.clone().unwrap_or_default();
        if !now.computers.iter().any(|computer| computer.here) {
            let label = Labels::new(snapshot, reach)?.own()?.clone();
            let text = |key: &str| label[key].as_str().unwrap_or_default().to_owned();
            let own = Computer {
                id: text("id"),
                name: text("name"),
                here: true,
                state: "current".into(),
                ..Computer::default()
            };
            now.computers.insert(0, own);
        }
        for other in reach.computers().iter().filter(|other| !other.here) {
            if !now.computers.iter().any(|computer| computer.id == other.id) {
                now.computers.push(Computer {
                    id: other.id.clone(),
                    name: other.name.clone(),
                    state: other.state.into(),
                    updated: other.updated,
                    stale: true,
                    ..Computer::default()
                });
            }
        }
        now.settle(&known.marks);
        Ok(Self {
            now,
            theirs: HashMap::new(),
        })
    }

    /// Skip local logs for remotely active sessions, even when partial history is available.
    pub(super) fn claim(
        &mut self,
        snapshot: &Snapshot,
        threads: &mut [Thread],
        roots: &[usize],
    ) -> Result<()> {
        let mut told = HashMap::new();
        for (at, computer) in self.now.computers.iter().enumerate() {
            for record in computer.sessions.iter().filter(|_| !computer.here) {
                told.insert(record.id(), (at, record));
            }
        }
        for i in (0..threads.len()).filter(|&i| roots[i] == i) {
            let t = &threads[i];
            let found = told.get(&id(t)).copied();
            let later = |(at, record): &(usize, &Record)| {
                let computer = &self.now.computers[*at];
                !computer.stale && record.last + computer.correction() > t.track.last
            };
            let found = found.filter(|found| !t.here || later(found));
            let theirs = match found {
                Some((computer, record)) => Theirs {
                    computer,
                    record: Some(record.clone()),
                },
                None if t.here => continue,
                None => {
                    let (uid, _) = snapshot
                        .home(t.session)?
                        .context("A session without a home")?;
                    let uid = format!("{:032x}", u128::from_be_bytes(uid));
                    let mut computers = self.now.computers.iter();
                    let computer = computers.position(|computer| computer.id == uid);
                    Theirs {
                        computer: computer.context("A session of an unknown computer")?,
                        record: None,
                    }
                }
            };
            self.theirs.insert(i, theirs);
        }
        for (t, root) in threads.iter_mut().zip(roots) {
            t.here = !self.theirs.contains_key(root);
        }
        Ok(())
    }

    /// Names these sessions and their subagents, and ends what no record says is still running. An
    /// event does not tell that nothing follows it.
    pub(super) fn describe(
        &self,
        snapshot: &Snapshot,
        threads: &mut [Thread],
        roots: &[usize],
        about: &mut [About],
    ) -> Result<()> {
        for (i, (t, about)) in threads.iter_mut().zip(about).enumerate() {
            let Some(theirs) = self.theirs.get(&roots[i]) else {
                continue;
            };
            (about.name, about.branch) = snapshot.names_of(t.session)?;
            let last = t.track.last;
            let computer = &self.now.computers[theirs.computer];
            let Some(record) = theirs.record.as_ref().filter(|_| !computer.stale) else {
                t.track.close(last);
                continue;
            };
            if roots[i] == i {
                match record.turn {
                    Some((_, None)) => (),
                    Some((_, Some(end))) => t.track.close(end),
                    None => t.track.close(last),
                }
                continue;
            }
            match record.agents.iter().find(|agent| agent.id == t.id) {
                Some(agent) if about.name.is_empty() => about.name.clone_from(&agent.name),
                Some(_) => (),
                // It can be one of those that the record only counts.
                None if record.running() > record.agents.len() => (),
                None => t.track.close(last),
            }
        }
        Ok(())
    }

    pub(super) fn told(&self, i: usize, outcome: u8, last: i64, seen: i64) -> Option<Told<'_>> {
        let theirs = self.theirs.get(&i)?;
        let computer = &self.now.computers[theirs.computer];
        let record = theirs.record.as_ref();
        let state = match record {
            Some(record) => record.state(),
            None => State::ended(outcome, last),
        };
        Some(Told {
            computer,
            record,
            step: state.doing().filter(|_| !computer.stale),
            state,
            seen: computer
                .seen()
                .map_or(seen, |until| until.max(last).min(seen)),
        })
    }

    /// Sessions of other computers whose first events have not arrived yet.
    pub(super) fn ahead<'a>(
        &'a self,
        threads: &[Thread],
        since: i64,
    ) -> Vec<(&'a Computer, &'a Record)> {
        let known: Vec<_> = threads.iter().map(id).collect();
        let others = self
            .now
            .others()
            .flat_map(|c| c.sessions.iter().map(move |r| (c, r)));
        others
            .filter(|(computer, record)| record.last + computer.correction() >= since)
            .filter(|(_, record)| !known.contains(&record.id()))
            .collect()
    }
}

#[derive(Serialize)]
pub(crate) struct Behind {
    id: String,
    name: String,
    /// The moment up to which its events are here, by the clock of this computer.
    until: i64,
}
/// All-computer views keep reporting the local stream while pointing out delayed peers.
pub(crate) fn behind(paths: &Paths, snapshot: &Snapshot, seen: i64) -> Result<Vec<Behind>> {
    Ok(live_coverage(paths, snapshot, &Reach::new(paths, "")?, seen)?.1)
}

/// A single peer has no local stream to fill the gap after its last synced minute.
pub(crate) fn live_coverage(
    paths: &Paths,
    snapshot: &Snapshot,
    reach: &Reach,
    seen: i64,
) -> Result<(i64, Vec<Behind>)> {
    let local = Folder::new(&paths.state)?.local_snapshot()?;
    let peers = local
        .map(|local| local.peers())
        .transpose()?
        .unwrap_or_default();
    let mut found = Vec::new();
    let mut through = if reach.here() { seen } else { 0 };
    for (book, end) in snapshot.ends()? {
        let id = format!("{:032x}", u128::from_be_bytes(book));
        let Some(computer) = reach.computers().iter().find(|c| !c.here && c.id == id) else {
            continue;
        };
        let peer = peers.iter().find(|peer| peer.book == book);
        if reach.here() && peer.is_none() {
            continue;
        }
        let shift = peer.and_then(|peer| peer.difference).unwrap_or(0);
        let until = end + correction(shift);
        if !reach.here() {
            through = until;
        }
        if seen - until > LAG {
            found.push(Behind {
                id,
                name: computer.name.clone(),
                until,
            });
        }
    }
    Ok((through, found))
}
