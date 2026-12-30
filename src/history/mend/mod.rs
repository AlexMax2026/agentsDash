//! How a damaged history becomes whole again without a restart. The resident's writer does it
//! between its other tasks, one session or one slice at a time.
//!
//! ```text
//! page, exchange, backup, weekly check --> what was damaged --> mend
//! mend NOW --> records: backup, or named in `missing` --> derived rows of the session again
//!                 |                                            |
//!                 | still missing, others may have it          +--> DONE
//!                 v
//!              WAIT --> a good row came: NOW      nobody has it --> logs again: READ --> DONE
//! ```
//!
//! `mend` keeps the state, so a restart goes on. A repair that did not help is tried a few times a
//! day and never in a loop.
mod records;

use super::{
    Folder, backup,
    derive::again::{self, Firsts, Gaps},
    facts::{self, Change, Damaged, Kind, damage},
};
use crate::{
    activity::{adapters::App, index::Indexer},
    history::store::{
        DAY,
        codec::{Reader, put},
        meta,
    },
    infra::now,
};
use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

const NOW: i64 = 1;
/// Another computer can still have a good copy.
const WAIT: i64 = 2;
/// The logs of the session are read again.
const READ: i64 = 3;
/// Nothing more to do. The row only counts the attempts.
const DONE: i64 = 4;
/// How long the others have for an answer. Two exchanges fit into it.
const PATIENCE: i64 = 120_000;
/// Repairs of one session, record or index in a day.
const TRIES: i64 = 3;
/// Failed tasks in a row before the writer gives up.
const STRIKES: u32 = 10;
const SLICE: Duration = Duration::from_millis(30);
const WEEK: i64 = 7 * DAY;

/// Has a session looked at again, because the exchange brought a row of it.
pub(crate) fn arrived(db: &Connection, session: u32) -> Result<()> {
    if db.table_exists(None, "mend")? {
        db.prepare_cached(
            "INSERT INTO mend(subject,step,since,tries,first) VALUES(?1,?2,?3,0,?3)
             ON CONFLICT(subject) DO UPDATE SET step=?2,tries=0",
        )?
        .execute(params![session, NOW, now()])?;
    }
    Ok(())
}

struct Sweep {
    stage: Stage,
    /// The last record or session that is done.
    at: i64,
    /// Where the book ended when it began.
    head: i64,
    firsts: Firsts,
}
enum Stage {
    /// Only for damaged indexes. Until they are whole no log is read.
    Keys(Gaps),
    Records,
    Sessions,
}

pub(crate) struct Mender {
    folder: Folder,
    notes: PathBuf,
    /// How many own rows were missing at the last look.
    missing: i64,
    sweep: Option<Sweep>,
    /// Logs of sessions whose damage is being repaired.
    held: Vec<(App, PathBuf)>,
    strikes: u32,
}
#[derive(Default)]
pub(crate) struct Outcome {
    /// Pages and other computers get other answers now.
    pub changed: bool,
    /// Logs that have to be looked through again.
    pub scan: bool,
}

impl Mender {
    pub fn new(folder: &Folder) -> Self {
        Self {
            folder: folder.clone(),
            notes: folder.repairs(),
            missing: 0,
            sweep: None,
            held: Vec::new(),
            strikes: 0,
        }
    }

    /// Whether logs have to wait, because nobody can say which events are known.
    pub fn blocks(&self) -> bool {
        let sweep = self.sweep.as_ref();
        sweep.is_some_and(|sweep| matches!(sweep.stage, Stage::Keys(_)))
    }
    pub fn holds(&self) -> bool {
        !self.held.is_empty()
    }

    /// Takes the error of a task. False when it is no damage or when repairs did not help.
    pub fn caught(&mut self, db: &Connection, error: &anyhow::Error) -> Result<bool> {
        let Some(what) = damage::found(error) else {
            return Ok(false);
        };
        self.strikes += 1;
        Ok(self.strikes < STRIKES && report(db, what)?)
    }
    /// The same for a log. It waits while its session is being repaired.
    pub fn hold(
        &mut self,
        db: &Connection,
        error: &anyhow::Error,
        log: (App, &Path),
    ) -> Result<bool> {
        let Some(what @ Damaged::Session(_)) = damage::found(error) else {
            return Ok(false);
        };
        let waits = step_of(db, what)? == Some(WAIT);
        if waits && !self.held.iter().any(|(_, path)| path == log.1) {
            self.held.push((log.0, log.1.to_owned()));
        }
        Ok(waits)
    }
    pub fn fine(&mut self) {
        self.strikes = 0;
    }

    pub fn busy(&self, db: &Connection) -> Result<bool> {
        Ok(self.sweep.is_some()
            || self.notes.try_exists()?
            || self.missing != missing(db)?
            || db
                .prepare_cached(
                    "SELECT 1 FROM mend WHERE step=? OR step=? AND NOT since BETWEEN ? AND ?",
                )?
                .exists([NOW, WAIT, now() - PATIENCE, now()])?)
    }
    /// The weekly look at everything, which finds what no page has met.
    pub fn check(&mut self, db: &Connection) -> Result<()> {
        let time = now();
        let last = meta::int(db, "examined")?;
        if last.is_some_and(|last| (0..WEEK).contains(&(time - last))) || self.sweep.is_some() {
            return Ok(());
        }
        meta::set_int(db, "examined", time)?;
        if last.is_some() {
            self.begin(db, Stage::Records)?;
            // Only this reads an index as a whole.
            if !Gaps::find(db)?.is_empty() {
                report(db, Damaged::Keys)?;
            }
        }
        Ok(())
    }
    fn begin(&mut self, db: &Connection, stage: Stage) -> Result<()> {
        self.sweep = Some(Sweep {
            stage,
            at: 0,
            head: db.query_row("SELECT head FROM book WHERE id=1", [], |r| r.get(0))?,
            firsts: Firsts::default(),
        });
        Ok(())
    }

    /// One small piece of work. Damage that it meets itself is only the next thing to repair.
    pub fn step(&mut self, index: &mut Indexer) -> Result<Outcome> {
        let mut subject = None;
        let error = match self.work(index, &mut subject) {
            Err(error) => error,
            done => return done,
        };
        let Some(what) = damage::found(&error) else {
            return Err(error);
        };
        index.writer.rollback()?;
        index.release()?;
        let db = &index.writer.db;
        // Without its cause the repair cannot help. It waits, or ends for today.
        let goes_on = Some(what) != subject && report(db, what)?;
        if let Some(subject) = subject.filter(|_| !goes_on) {
            finish(db, subject, DONE, None)?;
            if subject == Damaged::Keys {
                self.sweep = None;
            }
        }
        Ok(Outcome::default())
    }
    fn work(&mut self, index: &mut Indexer, subject: &mut Option<Damaged>) -> Result<Outcome> {
        let db = &index.writer.db;
        for what in damage::collect(&self.notes)? {
            report(db, what)?;
        }
        let missing = missing(db)?;
        if missing != self.missing {
            for what in records::missing(db)? {
                if step_of(db, what)?.is_none() {
                    report(db, what)?;
                }
            }
            self.missing = missing;
        }
        db.prepare_cached("UPDATE mend SET step=? WHERE step=? AND NOT since BETWEEN ? AND ?")?
            .execute([NOW, WAIT, now() - PATIENCE, now()])?;
        if self.blocks() {
            *subject = Some(Damaged::Keys);
            return self.gather(index);
        }
        // The indexes first, because the rest needs them. Then records, which can name a session.
        let next: Option<i64> = db
            .prepare_cached(
                "SELECT subject FROM mend WHERE step=? ORDER BY subject<>0,subject LIMIT 1",
            )?
            .query_row([NOW], |r| r.get(0))
            .optional()?;
        *subject = next.map(Damaged::from);
        match *subject {
            Some(Damaged::Keys) => {
                let gaps = Gaps::find(db)?;
                if gaps.is_empty() {
                    finish(db, Damaged::Keys, DONE, None)?;
                } else {
                    self.begin(db, Stage::Keys(gaps))?;
                }
                Ok(Outcome::default())
            }
            Some(what @ Damaged::Row(id)) => {
                let backup = self.backup();
                let tx = db.unchecked_transaction()?;
                let found = records::single(&tx, backup.as_ref(), id)?;
                if let records::Single::Of(session) = found {
                    report(&tx, Damaged::Session(session))?;
                }
                if matches!(found, records::Single::Changed) {
                    again::bump(&tx, Default::default())?;
                }
                finish(&tx, what, DONE, None)?;
                tx.commit()?;
                Ok(Outcome {
                    changed: matches!(found, records::Single::Changed),
                    ..Default::default()
                })
            }
            Some(Damaged::Session(id)) => self.session(index, id),
            None => self.sweep(index),
        }
    }

    /// Without it, for example while its disk is unplugged, the other ways are left.
    fn backup(&self) -> Option<Connection> {
        let place = backup::location(&self.folder).ok()?;
        place.archive(false).ok()
    }

    fn session(&mut self, index: &mut Indexer, id: u32) -> Result<Outcome> {
        let backup = self.backup();
        let what = Damaged::Session(id);
        let writer = &mut index.writer;
        let journal = &mut writer.journal;
        let tx = writer.db.unchecked_transaction()?;
        if !tx
            .prepare_cached("SELECT 1 FROM session WHERE id=?")?
            .exists([id])?
        {
            finish(&tx, what, DONE, None)?;
            tx.commit()?;
            return Ok(Outcome::default());
        }
        let codec = &mut journal.codec;
        let again = records::inspect(&tx, backup.as_ref(), codec, id)?;
        let keys = records::keys(&tx, codec, id)?;
        let owners = journal.owned(&tx, &keys)?;
        let elsewhere = keys.iter().zip(owners);
        let elsewhere = elsewhere.filter(|(_, owner)| owner.is_some_and(|owner| owner != id));
        let elsewhere: HashSet<u64> = elsewhere.map(|(key, _)| *key).collect();
        let fresh = again::session(
            &tx,
            &journal.owners,
            &mut journal.codec,
            id,
            &elsewhere,
            true,
        )?;

        // The index has to name exactly the events that are there. One that it names alone would
        // never be read from a log again.
        let known = journal.held(&tx, id)?;
        let facts = fresh.own.iter().flat_map(|view| view.facts());
        let present: HashSet<u64> = facts.map(|fact| fact.key).collect();
        let mut changes: Vec<_> = (present.iter())
            .filter(|key| !known.contains(key))
            .map(|&key| (key, Some(id)))
            .collect();
        let mut lost: Vec<u64> = known.difference(&present).copied().collect();
        lost.sort_unstable();
        let gaps = !records::gaps(&tx, id)?.is_empty();
        let since: i64 =
            tx.query_row("SELECT since FROM mend WHERE subject=?", [id], |r| r.get(0))?;
        let others = "SELECT 1 FROM book WHERE role IN(2,3)";
        let step = if gaps
            && (0..PATIENCE).contains(&(now() - since))
            && tx.prepare_cached(others)?.exists([])?
        {
            if again {
                records::reread(&tx, &mut journal.codec, id)?;
            }
            WAIT
        } else if again || !lost.is_empty() {
            changes.extend(lost.iter().map(|&key| (key, None)));
            records::reread(&tx, &mut journal.codec, id)?;
            READ
        } else {
            DONE
        };
        changes.sort_unstable();
        journal.correct(&tx, &changes)?;
        finish(&tx, what, step, (step == READ).then_some(&lost))?;
        tx.commit()?;
        // The writer still has the session as it was.
        index.release()?;
        Ok(Outcome {
            changed: fresh.changed || step == WAIT,
            scan: again || step == READ || step != WAIT && self.release(),
        })
    }
    /// Lets the logs go on that had to wait. True when there were some.
    fn release(&mut self) -> bool {
        !std::mem::take(&mut self.held).is_empty()
    }

    /// The logs were looked through. A damaged row is no longer needed when all of its events came
    /// back in new ones. True when something changed.
    pub fn read(&mut self, index: &mut Indexer) -> Result<bool> {
        let writer = &mut index.writer;
        let waiting = writer
            .db
            .prepare_cached("SELECT subject,keys FROM mend WHERE step=?")?
            .query_map([READ], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<Vec<(u32, Option<Vec<u8>>)>>>()?;
        if waiting.is_empty() {
            return Ok(false);
        }
        let journal = &writer.journal;
        let mut changed = false;
        let tx = writer.db.unchecked_transaction()?;
        for (id, keys) in waiting {
            let keys = unpack(&keys.unwrap_or_default())?;
            let back = !keys.is_empty() && journal.owned(&tx, &keys)?.iter().all(Option::is_some);
            for (key, month) in records::gaps(&tx, id)?.into_iter().filter(|_| back) {
                let withdrawn = Change {
                    kind: Kind::Events,
                    key,
                    month,
                    format: 1,
                    body: None,
                };
                let (row, _) = facts::store_record(&tx, &withdrawn, None)?;
                tx.execute("DELETE FROM place WHERE id=?", [row])?;
                changed = true;
            }
            finish(&tx, Damaged::Session(id), DONE, None)?;
        }
        tx.commit()?;
        Ok(changed)
    }
    /// Whether logs that a repair needs were not looked through yet.
    pub fn unread(&self, db: &Connection) -> Result<bool> {
        Ok(db
            .prepare_cached("SELECT 1 FROM mend WHERE step=?")?
            .exists([READ])?)
    }

    /// Collects the keys of a few sessions for the damaged parts of the indexes.
    fn gather(&mut self, index: &mut Indexer) -> Result<Outcome> {
        let Some(sweep) = &mut self.sweep else {
            return Ok(Outcome::default());
        };
        let Stage::Keys(gaps) = &sweep.stage else {
            return Ok(Outcome::default());
        };
        let writer = &mut index.writer;
        let journal = &mut writer.journal;
        let begun = Instant::now();
        let tx = writer.db.unchecked_transaction()?;
        while let Some(id) = after(&tx, "session", sweep.at)? {
            let found = gaps.gather(&tx, &mut journal.codec, id.try_into()?);
            if let Err(error) = found {
                // Its damaged records are set aside, and it is mended as soon as the index is whole.
                let Some(Damaged::Session(id)) = damage::found(&error) else {
                    return Err(error);
                };
                report(&tx, Damaged::Session(id))?;
                records::inspect(&tx, None, &mut journal.codec, id)?;
                let _ = gaps.gather(&tx, &mut journal.codec, id);
            }
            sweep.at = id;
            if begun.elapsed() >= SLICE {
                tx.commit()?;
                return Ok(Outcome::default());
            }
        }
        gaps.fill(&tx)?;
        finish(&tx, Damaged::Keys, DONE, None)?;
        tx.commit()?;
        self.sweep = None;
        Ok(Outcome {
            scan: true,
            changed: false,
        })
    }

    fn sweep(&mut self, index: &mut Indexer) -> Result<Outcome> {
        let Some(sweep) = &mut self.sweep else {
            return Ok(Outcome::default());
        };
        let begun = Instant::now();
        let writer = &mut index.writer;
        let db = &writer.db;
        if matches!(sweep.stage, Stage::Records) {
            let sql = format!(
                "SELECT r.id,CASE WHEN EXISTS(SELECT 1 FROM missing m
                   WHERE m.book=r.book AND m.kind=r.kind AND m.key=r.key) THEN 1 ELSE {} END
                 FROM record r JOIN book b ON b.id=r.book WHERE r.id>? ORDER BY r.id",
                facts::SOUND
            );
            let mut query = db.prepare_cached(&sql)?;
            let mut rows = query.query([sweep.at])?;
            let mut damaged = Vec::new();
            let mut last = None;
            while let Some(row) = rows.next()? {
                let id: i64 = row.get(0)?;
                if !row.get::<_, bool>(1)? {
                    damaged.push(id);
                }
                last = Some(id);
                if begun.elapsed() >= SLICE {
                    break;
                }
            }
            drop(rows);
            match last {
                Some(last) => sweep.at = last,
                None => (sweep.stage, sweep.at) = (Stage::Sessions, 0),
            }
            for id in damaged {
                report(db, Damaged::Row(id))?;
            }
            return Ok(Outcome::default());
        }
        let journal = &mut writer.journal;
        let mut changed = false;
        while let Some(id) = after(db, "session", sweep.at)? {
            sweep.at = id;
            let id = id.try_into()?;
            let tx = db.unchecked_transaction()?;
            let none = HashSet::new();
            match again::session(&tx, &journal.owners, &mut journal.codec, id, &none, false) {
                Ok(fresh) => {
                    if let Some(view) = &fresh.own {
                        sweep.firsts.add(view);
                    }
                    if fresh.changed {
                        tx.commit()?;
                        changed = true;
                    }
                }
                Err(error) => {
                    drop(tx);
                    let what = damage::found(&error).ok_or(error)?;
                    report(db, what)?;
                }
            }
            if begun.elapsed() >= SLICE {
                return Ok(Outcome {
                    changed,
                    scan: false,
                });
            }
        }
        // Sessions that went on meanwhile count as they are now.
        let tx = db.unchecked_transaction()?;
        for id in since(&tx, sweep.head)? {
            let header = super::derive::session::header(&tx, id)?;
            let loaded = super::derive::session::load(&tx, header, &mut journal.codec)?;
            sweep.firsts.add(&loaded.view);
        }
        if sweep.firsts.check(&tx)? {
            again::bump(&tx, Default::default())?;
            changed = true;
        }
        tx.commit()?;
        self.sweep = None;
        index.release()?;
        Ok(Outcome {
            changed,
            scan: false,
        })
    }
}

fn missing(db: &Connection) -> Result<i64> {
    Ok(db
        .prepare_cached("SELECT count(*) FROM missing WHERE book=1")?
        .query_row([], |r| r.get(0))?)
}
fn step_of(db: &Connection, what: Damaged) -> Result<Option<i64>> {
    Ok(db
        .prepare_cached("SELECT step FROM mend WHERE subject=?")?
        .query_row([i64::from(what)], |r| r.get(0))
        .optional()?)
}
/// Asks for a repair. False when it was tried often enough for today.
fn report(db: &Connection, what: Damaged) -> Result<bool> {
    let time = now();
    let known: Option<(i64, i64, i64)> = db
        .prepare_cached("SELECT step,first,tries FROM mend WHERE subject=?")?
        .query_row([i64::from(what)], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .optional()?;
    let tries = match known {
        Some((step, ..)) if step != DONE => return Ok(true),
        Some((_, first, tries)) if (0..DAY).contains(&(time - first)) => tries,
        _ => 0,
    };
    if tries >= TRIES {
        return Ok(false);
    }
    let first = known.filter(|_| tries > 0).map_or(time, |known| known.1);
    db.prepare_cached(
        "INSERT OR REPLACE INTO mend(subject,step,since,tries,first) VALUES(?,?,?,?,?)",
    )?
    .execute([i64::from(what), NOW, time, tries + 1, first])?;
    Ok(true)
}
fn finish(db: &Connection, what: Damaged, step: i64, keys: Option<&Vec<u64>>) -> Result<()> {
    let keys = keys.map(|keys| pack(keys));
    db.prepare_cached("UPDATE mend SET step=?,keys=? WHERE subject=?")?
        .execute(params![step, keys, i64::from(what)])?;
    Ok(())
}
fn pack(keys: &[u64]) -> Vec<u8> {
    let mut data = Vec::new();
    for &key in keys {
        put(&mut data, key);
    }
    data
}
fn unpack(data: &[u8]) -> Result<Vec<u64>> {
    let mut reader = Reader::new(data);
    let mut keys = Vec::new();
    while !reader.is_empty() {
        keys.push(reader.unsigned());
    }
    facts::end(&reader)?;
    Ok(keys)
}
fn after(db: &Connection, table: &str, id: i64) -> Result<Option<i64>> {
    Ok(db
        .prepare_cached(&format!("SELECT min(id) FROM {table} WHERE id>?"))?
        .query_row([id], |r| r.get(0))?)
}
fn since(db: &Connection, head: i64) -> Result<HashSet<u32>> {
    let mut found = db
        .prepare("SELECT DISTINCT session FROM pending WHERE book=1")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<HashSet<u32>>>()?;
    let mut query = db.prepare(
        "SELECT DISTINCT b.session FROM block b JOIN record r ON r.id=b.id
         WHERE r.book=1 AND r.number>?",
    )?;
    for id in query.query_map([head], |r| r.get(0))? {
        found.insert(id?);
    }
    Ok(found)
}
