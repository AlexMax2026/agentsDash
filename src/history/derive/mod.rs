//! Reuse the collector's pure attribution and counting code. Local numbers never
//! enter the event bodies. Rebuild and incremental compaction share this path.
use super::facts::{
    self, Change, Kind,
    events::{self, Catalog, Codec, Extra, Input, Intern, Log},
};
use crate::{
    activity::adapters::App,
    history::store::{
        self, Fact, Ids, Profile, Profiles, Session,
        codec::Reader,
        dims::Dims,
        ids::{self, EventId},
        link, rollup,
        segment::{self, TextTable, core_tag},
        view::View,
    },
};
use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, OptionalExtension, params};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

pub(crate) mod again;
pub(crate) mod books;
mod keys;
mod mixed;
pub(crate) mod rebuild;
mod replica;
pub(crate) use replica::span;
pub(crate) mod session;
pub(crate) use session::{Loaded, Source};

/// Only columns whose values have local meaning. The others stay in the
/// authoritative body and are projected on demand by the read connection.
fn local_columns(codec: &mut Codec, ids: &Ids, day: u32, part: &[Fact]) -> Result<Vec<u8>> {
    use core_tag::*;
    let mut texts = TextTable::new(ids);
    let turns = part
        .iter()
        .map(|f| texts.turn(f.refs[store::TURN]))
        .collect::<Vec<_>>();
    let mut cols = segment::core_columns(day, part, &turns);
    cols.retain(|(tag, _)| {
        matches!(
            *tag,
            LINKED
                | SPEED
                | ANCHOR_SEQ
                | ANCHOR_DAY
                | CLASS
                | TURN_START
                | LABEL
                | SOURCE_TYPE
                | EVIDENCE
                | OWN
        )
    });
    codec.zip(&cols)
}

/// Sums for one session and day: total and grouped by response usage.
fn sums(id: EventId, rows: &[Fact]) -> Result<(Vec<u8>, Vec<u8>)> {
    let mut groups: [rollup::Rows; 8] = Default::default();
    for f in rows {
        let mask = f.usage.as_ref().map_or(0, |u| {
            usize::from(u.read.unwrap_or(0) > 0)
                + 2 * usize::from(u.write.unwrap_or(0) > 0)
                + 4 * usize::from(u.write_1h > 0)
        });
        groups[mask]
            .entry((
                ((f.time % store::DAY) / store::SLOT) as u8,
                f.linked.clone(),
            ))
            .or_default()
            .push(&f.into(), f.time % store::SLOT);
    }
    let mut data = vec![];
    for (mask, counts) in groups.iter().enumerate().filter(|(_, g)| !g.is_empty()) {
        data.push(mask as u8);
        facts::field(&mut data, &rollup::encode(id, counts)?);
    }
    Ok((rollup::encode(id, &rollup::compute(rows))?, data))
}

/// Stores the sums of a day and tells whether they are different now.
fn sum(db: &Connection, book: i64, id: EventId, rows: &[Fact]) -> Result<bool> {
    let packed = id.pack()?;
    if rows.is_empty() {
        let gone = db
            .prepare_cached("DELETE FROM sum WHERE packed=? AND book=?")?
            .execute(params![packed, book])?;
        return Ok(gone > 0);
    }
    let (data, tiers) = sums(id, rows)?;
    let same = db
        .prepare_cached("SELECT 1 FROM sum WHERE packed=? AND book=? AND data=? AND tiers=?")?
        .exists(params![packed, book, data, tiers])?;
    if !same {
        db.prepare_cached("INSERT OR REPLACE INTO sum VALUES(?,?,?,?,?,?)")?
            .execute(params![id.day, id.session, book, data, tiers, packed])?;
    }
    Ok(!same)
}

pub(crate) fn persist(
    db: &Connection,
    codec: &mut Codec,
    loaded: &mut Loaded,
    import: bool,
) -> Result<()> {
    let view = &mut loaded.view;
    let sid = view.session.id;
    let mut dims = Dims::new();
    let count = view.ids.len();
    link::attribute(
        view.session.app,
        view.facts_mut(),
        count,
        &mut dims.profiles(db),
    )?;
    let mut days: BTreeSet<u32> = loaded.versions.keys().map(|&(day, _)| day).collect();
    let mut first = HashMap::<u32, i64>::new();
    for f in view.facts() {
        days.insert(ids::day(f.time)?);
        first.entry(f.own).or_insert(f.time);
    }
    for (&profile, &time) in &first {
        dims.seen(db, profile, time)?;
        db.prepare_cached("INSERT INTO first VALUES(?,1,?) ON CONFLICT(profile,book) DO UPDATE SET time=min(time,excluded.time)")?.execute(params![profile,time])?;
    }
    view.touch_all(days.iter().copied(), BTreeSet::new(), None);
    for day in days {
        let starts = view.cut(day);
        for start in starts {
            let part = view.members(day, start);
            let key = events::event_key(&view.session, day, start);
            let month = facts::Dating::Day.month(day.into())?;
            let mut change = Change {
                kind: Kind::Events,
                key,
                month,
                format: 1,
                body: None,
            };
            let packed = EventId {
                day,
                session: sid,
                seq: start,
            }
            .pack()?;
            if part.is_empty() {
                if let Some(&n) = loaded.versions.get(&(day, start)) {
                    let (id, _) = facts::store_record(db, &change, Some(n))?;
                    db.execute("DELETE FROM place WHERE id=?", [id])?;
                    db.execute("DELETE FROM block WHERE id=?", [id])?;
                }
                continue;
            }
            let (id, number) = if import || loaded.versions.contains_key(&(day, start)) {
                let src = Source::new(db, &part)?;
                let (body, place) = codec.encode(Input {
                    source: &src,
                    session: &view.session,
                    ids: &view.ids,
                    facts: &part,
                    extra: &loaded.extra,
                    local: true,
                })?;
                change.body = Some(body);
                let (id, _) =
                    facts::store_record(db, &change, loaded.versions.get(&(day, start)).copied())?;
                db.prepare_cached("INSERT OR REPLACE INTO place VALUES(?,?)")?
                    .execute(params![id, place])?;
                let n: i64 = db
                    .prepare_cached("SELECT number FROM record WHERE id=?")?
                    .query_row([id], |r| r.get(0))?;
                (id, n)
            } else {
                db.prepare_cached("SELECT id,number FROM record WHERE book=1 AND kind=1 AND key=?")?
                    .query_row([change.key], |r| {
                        Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
                    })?
            };
            let data = local_columns(codec, &view.ids, day, &part)?;
            db.prepare_cached("INSERT OR REPLACE INTO block VALUES(?,?,?,?,1,?,?,?,?,?,?)")?
                .execute(params![
                    id,
                    number,
                    day,
                    sid,
                    start,
                    part[0].time,
                    part.last().unwrap().time,
                    part.len() as i64,
                    data,
                    packed
                ])?;
        }
        sum(
            db,
            1,
            EventId {
                day,
                session: sid,
                seq: 0,
            },
            view.day(day),
        )?;
    }
    let first = view.facts().first().map_or(0, |f| f.time);
    let last = view.facts().last().map_or(0, |f| f.time);
    let outcome = view.facts().last().map_or(0, link::outcome);
    db.prepare_cached("INSERT OR REPLACE INTO part VALUES(?,1,?,?,?)")?
        .execute(params![sid, first, last, outcome])?;
    db.prepare_cached("UPDATE session SET first=?,last=?,outcome=? WHERE id=?")?
        .execute(params![first, last, outcome, sid])?;
    Ok(())
}
