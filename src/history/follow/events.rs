//! Places stay local. Recover them by event key, even if a more recent parser
//! moved the event into a different session or block on the source computer.
use super::*;
use crate::{
    activity::adapters::Event,
    history::{
        derive,
        facts::events::{self, Codec, Input},
        store::{
            Fact, Ids, SOURCE_SESSION,
            codec::{Sparse, put},
            dims::Dims,
            merge::{self, Relation, Verdict},
            segment::{core_tag::*, places},
        },
    },
};
use std::collections::{HashMap, HashSet};

fn prefer_new(
    names: &mut derive::session::Names<'_>,
    codec: &mut Codec,
    previous: i64,
    incoming: &Fact,
    born: u64,
    ids: &Ids,
) -> Result<bool> {
    let db = names.db;
    let (key, body): (Vec<u8>, Vec<u8>) = db
        .prepare_cached("SELECT key,body FROM record WHERE id=?")?
        .query_row([previous], |r| Ok((r.get(0)?, r.get(1)?)))?;
    let (session, day) = project::session(&key)?;
    let prev = codec.decode(&body, None, &session, day, &mut Ids::new(), names)?;
    let fact = prev
        .facts
        .iter()
        .find(|f| f.key == incoming.key)
        .context("Missing recovery event")?;
    let prior = prev
        .logs
        .iter()
        .find(|l| l.hash == fact.file.to_le_bytes())
        .map_or(0, |l| l.born);
    let log_dates = if born > 0 && prior > 0 {
        Some((prior.try_into()?, born.try_into()?))
    } else {
        None
    };
    let event = Event {
        time: incoming.time,
        bytes: incoming.bytes,
        usage: incoming.usage.as_deref().cloned().unwrap_or_default(),
        source_session: ids.get(incoming.refs[SOURCE_SESSION]).to_owned(),
        evidence: names.dims.text(db, incoming.evidence)?.to_owned(),
        ..Default::default()
    };
    Ok(merge::merge(
        session.app,
        fact,
        &event,
        Relation::OtherSession { born: log_dates },
    ) != Verdict::Keep)
}

pub(super) fn positions(codec: &mut Codec, rows: &[Fact]) -> Result<Vec<u8>> {
    let (files, pos, line) = places(rows);
    let mut offsets = Sparse::default();
    for (i, f) in rows.iter().enumerate() {
        if let Some(start) = &f.turn_start {
            let p = offsets.at(i);
            put(p, start.line);
            put(p, start.pos);
        }
    }
    codec.zip(&vec![
        (FILE, files),
        (POS, pos),
        (LINE, line),
        (TURN_START, offsets.into_bytes()),
    ])
}

pub(super) fn restore(db: &Connection, old: i64, common: bool) -> Result<()> {
    if !db.query_row(
        "SELECT EXISTS(SELECT 1 FROM record WHERE book IN (1,?) AND kind=1 AND format=1)",
        [old],
        |r| r.get::<_, bool>(0),
    )? {
        return Ok(());
    }
    let (uid, generation): (Id, i64) =
        db.query_row("SELECT uid,life FROM book WHERE id=1", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })?;
    let mut codec = Codec::new()?;
    let mut names = derive::session::Names::new(db);
    let mut dims = Dims::new();
    let mut places = HashMap::new();
    let mut latest = HashMap::new();
    let mut next = HashMap::new();
    let mut taken = HashSet::new();
    let mut q=db.prepare(
        "SELECT r.key,r.body,p.data,r.id,r.life,r.number FROM record r LEFT JOIN place p ON p.id=r.id
         WHERE r.book=? AND r.kind=1 AND r.format=1 AND r.body IS NOT NULL ORDER BY r.life,r.number,r.id")?;
    let mut scan = q.query([old])?;
    while let Some(r) = scan.next()? {
        let (s, day) = project::session(r.get_ref(0)?.as_blob()?)?;
        let Some(place) = r.get_ref(2)?.as_blob_or_null()? else {
            continue;
        };
        let local = codec.decode(
            r.get_ref(1)?.as_blob()?,
            Some(place),
            &s,
            day,
            &mut Ids::new(),
            &mut names,
        )?;
        for f in local.facts {
            places.insert(f.key, (f.file, f.pos, f.line, f.turn_start));
        }
    }
    drop(scan);
    let mut scan = q.query([1])?;
    while let Some(r) = scan.next()? {
        let (s, day) = project::session(r.get_ref(0)?.as_blob()?)?;
        let sid = dims.session(db, s.app, &s.thread)?.id;
        let mut ids = Ids::new();
        let remote = codec.decode(
            r.get_ref(1)?.as_blob()?,
            None,
            &s,
            day,
            &mut ids,
            &mut names,
        )?;
        let version = (
            r.get::<_, i64>(4)?,
            r.get::<_, i64>(5)?,
            r.get::<_, i64>(3)?,
        );
        for f in remote.facts {
            taken.insert((sid, f.seq));
            if let Some(&(_, _, previous)) = latest.get(&f.key)
                && version.0 == generation
            {
                let born = remote
                    .logs
                    .iter()
                    .find(|l| l.hash == f.file.to_le_bytes())
                    .map_or(0, |l| l.born);
                if !prefer_new(&mut names, &mut codec, previous, &f, born, &ids)? {
                    continue;
                }
            }
            latest.insert(f.key, version);
            let seq = next.entry(sid).or_insert(0u32);
            *seq = (*seq).max(f.seq + 1);
        }
    }
    drop(scan);
    let mut retry = HashSet::new();
    let mut scan = q.query([1])?;
    while let Some(r) = scan.next()? {
        let (s, day) = project::session(r.get_ref(0)?.as_blob()?)?;
        let rid: i64 = r.get(3)?;
        let mut ids = Ids::new();
        let mut part = codec.decode(
            r.get_ref(1)?.as_blob()?,
            None,
            &s,
            day,
            &mut ids,
            &mut names,
        )?;
        let before = part.facts.len();
        part.facts
            .retain(|f| latest.get(&f.key).is_some_and(|v| v.2 == rid));
        if before != part.facts.len() {
            let key = r.get_ref(0)?.as_blob()?;
            let mut row = rows::lookup(db, 1, 1, key)?.context("Missing collision record")?;
            if part.facts.is_empty() {
                row.body = None;
                row.withdrawn = true;
                recover::assign(db, &uid, &mut row)?;
                db.execute("DELETE FROM place WHERE id=?", [rid])?;
                continue;
            }
            let logs = part
                .logs
                .iter()
                .map(|l| (i64::from_le_bytes(l.hash), *l))
                .collect();
            let source = derive::Source::with_logs(db, &part.facts, logs)?;
            row.body = Some(
                codec
                    .encode(Input {
                        source: &source,
                        session: &s,
                        ids: &ids,
                        facts: &part.facts,
                        extra: &part.extra,
                        local: false,
                    })?
                    .0,
            );
            recover::assign(db, &uid, &mut row)?;
        }
        for f in &mut part.facts {
            if let Some((file, pos, line, start)) = places.get(&f.key) {
                f.file = *file;
                f.pos = *pos;
                f.line = *line;
                if let (Some(a), Some(b)) = (&mut f.turn_start, start) {
                    a.line = b.line;
                    a.pos = b.pos;
                }
            } else {
                retry.insert((s.app.number(), f.file));
            }
        }
        db.prepare_cached("INSERT OR REPLACE INTO place VALUES(?,?)")?
            .execute(params![rid, positions(&mut codec, &part.facts)?])?;
    }
    drop(scan);
    // A block can grow on both sides after a restore. Keep new events, but
    // leave gaps below the holder's highest arrival for the log reader.
    let highest = next.clone();
    let mut scan = q.query([old])?;
    while let Some(r) = scan.next()? {
        let key = r.get_ref(0)?.as_blob()?;
        let (s, day) = project::session(key)?;
        let Some(place) = r.get_ref(2)?.as_blob_or_null()? else {
            continue;
        };
        let Some(held) = rows::lookup(db, 1, 1, key)? else {
            continue;
        };
        if held.body.is_none() || held.format != 1 {
            continue;
        }
        let mut ids = Ids::new();
        let part = codec.decode(
            r.get_ref(1)?.as_blob()?,
            Some(place),
            &s,
            day,
            &mut ids,
            &mut names,
        )?;
        let sid = dims.session(db, s.app, &s.thread)?.id;
        let seq = next.entry(sid).or_default();
        let mut kept = vec![];
        let mut extra = HashMap::new();
        for mut f in part.facts {
            if latest.contains_key(&f.key) {
                continue;
            }
            // A gap at the holder is a withdrawal. Under a number that another
            // event has there, both files went on separately.
            if common
                && highest.get(&sid).is_some_and(|n| f.seq < *n)
                && !taken.contains(&(sid, f.seq))
            {
                db.execute("UPDATE file SET parser=0 WHERE id=?", [f.file])?;
                continue;
            }
            if let Some(e) = part.extra.get(&f.seq) {
                extra.insert(*seq, *e);
            }
            f.seq = *seq;
            *seq += 1;
            kept.push(f);
        }
        if kept.is_empty() {
            continue;
        }
        let source = derive::Source::new(db, &kept)?;
        let (body, position) = codec.encode(Input {
            source: &source,
            session: &s,
            ids: &ids,
            facts: &kept,
            extra: &extra,
            local: true,
        })?;
        let mut row = held;
        row.key = events::event_key(&s, day, kept[0].seq);
        row.body = Some(body);
        row.withdrawn = false;
        let rid = recover::assign(db, &uid, &mut row)?;
        db.execute(
            "INSERT OR REPLACE INTO place VALUES(?,?)",
            params![rid, position],
        )?;
    }
    drop(scan);
    drop(q);
    if !retry.is_empty() {
        let mut q = db.prepare("SELECT id,app,name FROM file")?;
        let mut scan = q.query([])?;
        while let Some(r) = scan.next()? {
            let name = r.get_ref(2)?.as_str()?;
            let digest = blake3::hash(name.strip_suffix(".zst").unwrap_or(name).as_bytes());
            if retry.contains(&(
                r.get(1)?,
                i64::from_le_bytes(digest.as_bytes()[..8].try_into()?),
            )) {
                db.execute("UPDATE file SET parser=0 WHERE id=?", [r.get::<_, i64>(0)?])?;
            }
        }
    }
    derive::rebuild::build(db)?;
    Ok(())
}
