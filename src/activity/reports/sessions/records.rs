//! Lists of requests. A page is chosen by time first, so only its own rows are read in full. An
//! export goes back day by day and writes as it reads.
use super::super::{
    Scope, build,
    requests::{Found, Key, Requests},
};
use crate::{
    history::store::{
        DAY, REQUEST, RESPONSE, TURN,
        ids::EventId,
        read::{Events, Labels, Reach, Snapshot},
    },
    infra::paths::Paths,
};
use anyhow::Result;
use serde_json::{Value, json};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BinaryHeap, HashMap},
    io::Write,
};

const PAGE: usize = 60;

/// Newest first. Event numbers embed session numbers that differ across computers, so pages over
/// all books order same-timestamp requests by their session order instead.
fn order(snapshot: &Snapshot, keys: &mut [Key]) -> Result<()> {
    keys.sort_unstable_by(|a, b| b.cmp(a));
    if !snapshot.has_books() {
        return Ok(());
    }
    for same in keys.chunk_by_mut(|a, b| a.0 == b.0).filter(|v| v.len() > 1) {
        let mut named = Vec::with_capacity(same.len());
        for key in same.iter() {
            let id = EventId::unpack(key.1)?;
            let session = snapshot.session(id.session)?;
            named.push((
                session.app.label(),
                session.thread.clone(),
                Reverse(id.seq),
                *key,
            ));
        }
        named.sort_unstable();
        for (place, (.., key)) in same.iter_mut().zip(named) {
            *place = key;
        }
    }
    Ok(())
}

pub(in crate::activity::reports) fn page(
    snapshot: &Snapshot,
    requests: &Requests,
    mut keys: Vec<Key>,
    offset: usize,
    labels: Option<&Labels>,
) -> Result<Value> {
    if offset >= keys.len() {
        return Ok(json!([]));
    }
    order(snapshot, &mut keys)?;
    let mut sessions = BTreeMap::<u32, Vec<Key>>::new();
    let mut places = HashMap::new();
    for key in keys.into_iter().skip(offset).take(PAGE) {
        let session = EventId::unpack(key.1)?.session;
        sessions.entry(session).or_default().push(key);
        places.insert(key.1, places.len());
    }
    let mut rows = Vec::new();
    requests.visit_only(snapshot, sessions.keys().copied().collect(), |found| {
        rows.extend(describe(
            snapshot,
            found,
            sessions[&found.session].clone(),
            labels,
        )?);
        Ok(())
    })?;
    rows.sort_by_key(|row| places.get(&row.id).copied());
    Ok(rows.into_iter().map(|row| row.value).collect())
}

/// Sort key of a request in an export: (time, computer, key).
type Ordered = (i64, [u8; 16], u64);
struct Request {
    id: i64,
    order: Ordered,
    value: Value,
}

fn describe(
    snapshot: &Snapshot,
    found: &Found,
    mut keys: Vec<Key>,
    labels: Option<&Labels>,
) -> Result<Vec<Request>> {
    keys.sort_unstable_by_key(|(_, id)| *id);
    let stats = found.stats(&keys)?;
    let ids: Vec<i64> = keys.iter().map(|(_, id)| *id).collect();
    let mut rows = Vec::with_capacity(keys.len());
    snapshot.each_event(&ids, |events: &Events, fact| {
        let id = events.id(fact)?;
        let Ok(place) = ids.binary_search(&id) else {
            return Ok(());
        };
        let own = snapshot.profile(fact.own)?;
        let mut value=json!({"id":id,"time":fact.time,"app":events.session.app.label(),
                "project":&*snapshot.name(own.project)?,"thread":events.session.thread,
                "turn":events.text(fact.refs[TURN]),"model":&*snapshot.name(own.model)?,
                "request":events.text(fact.refs[REQUEST]),"response":events.text(fact.refs[RESPONSE]),
                "kind":fact.kind.label(),"stats":stats[place].value()});
        let order=if let Some(labels)=labels {
            let uid=snapshot.event_book(id)?;
            let label=match uid{Some(uid)=>labels.label(uid)?,None=>labels.own()?};
            value["computer"]=label["name"].clone();
            value["computerId"]=label["id"].clone();
            value["id"]=json!(crate::history::store::ids::key_text(fact.key));
            (fact.time,uid.unwrap_or_default(),fact.key)
        }else{(keys[place].0,[0;16],id as u64)};
        rows.push(Request { id, order, value });
        Ok(())
    })?;
    Ok(rows)
}

/// Writes every request as one JSON array, newest first. Holds the requests of a session that spans
/// days until their day comes, and nothing else.
fn write(
    snapshot: &Snapshot,
    requests: &Requests,
    labels: Option<&Labels>,
    out: &mut impl Write,
) -> Result<()> {
    let mut waiting = BinaryHeap::<(Ordered, Vec<u8>)>::new();
    let mut first = true;
    let mut flush = |waiting: &mut BinaryHeap<(Ordered, Vec<u8>)>, from: i64| -> Result<()> {
        while waiting.peek().is_some_and(|((time, ..), _)| *time >= from) {
            let Some((_, row)) = waiting.pop() else { break };
            if !first {
                out.write_all(b",")?;
            }
            first = false;
            out.write_all(&row)?;
        }
        Ok(())
    };
    let newest = requests.newest_days(snapshot)?;
    for sessions in newest.chunk_by(|a, b| a.0 == b.0) {
        requests.visit_only(
            snapshot,
            sessions.iter().map(|(_, s)| *s).collect(),
            |found| {
                for row in describe(snapshot, found, found.keys()?, labels)? {
                    waiting.push((row.order, serde_json::to_vec(&row.value)?));
                }
                Ok(())
            },
        )?;
        // The sessions that follow ended before this day.
        flush(&mut waiting, i64::from(sessions[0].0) * DAY)?;
    }
    flush(&mut waiting, i64::MIN)
}

/// Each request names its computer.
pub fn export(
    paths: &Paths,
    s: &Scope,
    active: bool,
    enrich: impl FnOnce(&mut Value) -> Result<()>,
    mut out: impl Write,
) -> Result<()> {
    let snapshot = Snapshot::for_page(paths, &s.computer)?;
    let mut result = build(&snapshot, paths, s, active, true)?;
    enrich(&mut result)?;
    result["version"] = json!(3);
    result["source"] = json!("Session metadata from selected computers · logical content bytes");
    let labels = Labels::new(&snapshot, &Reach::new(paths, &s.computer)?)?;
    // Preserve serde_json's object ordering while substituting just the array.
    result["records"] = Value::Null;
    out.write_all(b"{")?;
    for (i, (key, value)) in result.as_object().unwrap().iter().enumerate() {
        if i > 0 {
            out.write_all(b",")?;
        }
        serde_json::to_writer(&mut out, key)?;
        out.write_all(b":")?;
        if key == "records" {
            out.write_all(b"[")?;
            let requests =
                Requests::new(&snapshot, s, &s.edges, super::super::chosen(&snapshot, s)?)?;
            write(&snapshot, &requests, Some(&labels), &mut out)?;
            out.write_all(b"]")?;
        } else {
            serde_json::to_writer(&mut out, value)?;
        }
    }
    if snapshot.lost() > 0 {
        // Reading the requests can find damage that the totals did not touch.
        write!(out, ",\"lost\":{}", snapshot.lost())?;
    }
    out.write_all(b"}\n")?;
    out.flush()?;
    Ok(())
}
