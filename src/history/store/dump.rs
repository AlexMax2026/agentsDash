//! The events of the store as JSON Lines.
use super::{DAY, Fact, ids::EventId, link::CLASSES, read};
use crate::{activity::adapters::App, infra::paths::Paths};
use anyhow::{Result, bail, ensure};
use serde_json::json;
use std::{
    fmt,
    io::{self, Write},
};

#[derive(Clone, Copy, Debug)]
pub enum Wanted<'a> {
    /// Every event of a UTC day.
    Day(u32),
    Session(App, &'a str),
}

/// Ends a dump whose output has all that it asked for, or has nobody reading it.
#[derive(Debug)]
struct Enough;
impl fmt::Display for Enough {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("Enough events")
    }
}
impl std::error::Error for Enough {}

/// Writes one JSON object per event and line: the event as the adapter parsed it, with `id`,
/// `anchor`, `linked`, `class`, `speed` and `file`. It stops quietly when the pipe closes.
pub fn dump(paths: &Paths, wanted: Wanted, limit: usize, mut out: impl Write) -> Result<()> {
    let snapshot = read::Snapshot::open(&paths.store())?;
    let mut left = limit;
    let mut print = |events: &read::Events, fact: &Fact| -> Result<()> {
        if left == 0 {
            bail!(Enough);
        }
        left -= 1;
        let mut line = serde_json::to_value(events.restore(&snapshot, fact)?)?;
        let anchor = EventId {
            day: fact.anchor.day,
            session: events.session.id,
            seq: fact.anchor.seq,
        };
        let mut models = Vec::new();
        for &profile in fact.linked.as_slice() {
            models.push(snapshot.name(snapshot.profile(profile)?.model)?);
        }
        models.sort_unstable();
        models.dedup();
        line["id"] = events.id(fact)?.into();
        line["anchor"] = anchor.pack()?.into();
        line["linked"] = models.iter().map(|model| &**model).collect();
        line["class"] = CLASSES.get(usize::from(fact.class)).copied().into();
        line["speed"] = fact
            .speed
            .map(|(tokens, ms)| json!({"tokens":tokens,"ms":ms}))
            .into();
        line["file"] = snapshot
            .file(fact.file)?
            .map(|file| file.path.to_string_lossy().into_owned())
            .into();
        match serde_json::to_writer(&mut out, &line)
            .map_err(io::Error::from)
            .and_then(|()| out.write_all(b"\n"))
        {
            Err(error) if error.kind() == io::ErrorKind::BrokenPipe => bail!(Enough),
            result => Ok(result?),
        }
    };
    let result = match wanted {
        Wanted::Day(day) => {
            let start = i64::from(day) * DAY;
            // Times before 1970 belong to the first day.
            let start_of_range = if day == 0 { i64::MIN } else { start };
            snapshot.each_fact(&[[start_of_range, start + DAY]], &mut print)
        }
        Wanted::Session(app, thread) => match snapshot.find(app, thread)? {
            Some(session) => {
                let events = snapshot.events(session, [i64::MIN, i64::MAX])?;
                events
                    .facts
                    .iter()
                    .try_for_each(|fact| print(&events, fact))
            }
            None => bail!("The store has no such session"),
        },
    };
    match result {
        Err(error) if !error.is::<Enough>() => return Err(error),
        _ => {}
    }
    match out.flush() {
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => return Err(error.into()),
        _ => {}
    }
    ensure!(
        snapshot.lost() == 0,
        "{} events could not be read. Run `store verify`.",
        snapshot.lost()
    );
    Ok(())
}
