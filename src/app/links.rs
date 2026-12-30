//! Which response in the transcripts belongs to an exchange that the gateway recorded.
//!
//! ```text
//! flows without a key -> stretches of time -> events of the store -> the only response that fits
//! ```
//!
//! The gateway never adds usage of its own. It keeps the key of the event, which stays the same when
//! a log is read again or its event moves to another session.
use crate::{
    activity::adapters::{APPS, App, claude_response_key},
    gateway::admin::{EventIds, Link},
    history::store::{
        Fact, Kind, REQUEST, RESPONSE, ids,
        read::{Events, Snapshot},
    },
    infra::{now, paths::Paths},
};
use anyhow::Result;
use rusqlite::{Connection, params};

const BATCH: usize = 64;
/// How far the time in the transcript may be from the exchange.
const NEAR: i64 = 60_000;
/// The same for agy, where the time is part of the evidence.
const CLOSE: i64 = 5_000;
/// A finished exchange of the last day that still waits for its response. The parameter is now.
const WAITS: &str = "key IS NULL AND elapsed>0 AND ts>?1-86400000
    AND iif(app='agy',signature,response)!=''";

pub(super) fn event_key(paths: &Paths, id: i64) -> Result<Option<i64>> {
    let event = Snapshot::open(&paths.store())?.event(id)?;
    Ok(event.map(|event| event.fact.key as i64))
}

pub(super) fn event_ids(paths: &Paths, links: &[Link]) -> Result<EventIds> {
    let wanted = links
        .iter()
        .map(|link| {
            let range = around(link.start, link.elapsed, NEAR);
            Ok((u64::try_from(link.key)?, range))
        })
        .collect::<Result<Vec<_>>>()?;
    let numbers = Snapshot::open(&paths.store())?.numbers(&wanted)?;
    Ok(numbers
        .into_iter()
        .map(|(key, id)| (key as i64, id))
        .collect())
}

/// A range that includes both the exchange and `margin` on each side. Its end is excluded.
fn around(start: i64, elapsed: i64, margin: i64) -> [i64; 2] {
    [start - margin, start + elapsed + margin + 1]
}

struct Waiting {
    id: i64,
    /// None for one that this version does not know.
    app: Option<App>,
    /// What the provider called the response, empty for agy.
    response: String,
    start: i64,
    elapsed: i64,
    /// Empty when the client did not name one.
    session: String,
    input: Option<i64>,
    output: Option<i64>,
    /// Of the reply, only for agy.
    signature: String,
}

struct Candidate {
    key: u64,
    session: String,
    project: String,
}

impl Waiting {
    fn range(&self) -> [i64; 2] {
        let margin = if self.app == Some(App::Agy) {
            CLOSE
        } else {
            NEAR
        };
        around(self.start, self.elapsed, margin)
    }

    /// Whether this event, at any time, can be the response.
    fn fits(&self, snapshot: &Snapshot, events: &Events, fact: &Fact) -> Result<bool> {
        let (Some(usage), session) = (&fact.usage, &events.session) else {
            return Ok(false);
        };
        if Some(session.app) != self.app {
            return Ok(false);
        }
        if session.app == App::Agy {
            return Ok(self.input.is_some()
                && self.output.is_some()
                && (usage.input, usage.output) == (self.input, self.output)
                && (self.session.is_empty() || session.thread == self.session));
        }
        let response = events.text(fact.refs[RESPONSE]);
        let named = response == self.response
            || session.app != App::Codex && events.text(fact.refs[REQUEST]) == self.response
            // Claude Code reports the message ID, which only the key contains.
            || session.app == App::Claude
                && ids::key(&claude_response_key(response, &self.response)) == fact.key;
        Ok(named
            && (self.session.is_empty()
                || session.thread == self.session
                || *snapshot.name(session.parent)? == *self.session))
    }
}

/// Links finished exchanges to the responses in the transcripts, where exactly one fits. Returns
/// whether some still wait for theirs, due now or later.
pub fn resolve(paths: &Paths, db: &Connection) -> Result<bool> {
    let due = due(db)?;
    if !due.is_empty() {
        link_due(paths, db, due)?;
    }
    let sql =
        format!("SELECT EXISTS(SELECT 1 FROM measurements JOIN flows ON id=flow WHERE {WAITS})");
    Ok(db.query_row(&sql, [now()], |r| r.get(0))?)
}

fn link_due(paths: &Paths, db: &Connection, waiting: Vec<Waiting>) -> Result<()> {
    // Before the flows are put off, because this can fail.
    let snapshot = Snapshot::open(&paths.store())?;
    let waiting = put_off(db, waiting)?;
    let candidates = candidates(&snapshot, &waiting)?;
    let tx = db.unchecked_transaction()?;
    for (flow, candidates) in waiting.iter().zip(candidates) {
        link(&tx, flow, candidates)?;
    }
    tx.commit()?;
    Ok(())
}

fn due(db: &Connection) -> Result<Vec<Waiting>> {
    let mut statement = db.prepare(&format!(
        "SELECT id,app,response,ts,elapsed,session,input,output,signature
         FROM measurements JOIN flows ON id=flow
         WHERE due<=?1 AND {WAITS} ORDER BY due LIMIT {BATCH}"
    ))?;
    let mut rows = statement.query([now()])?;
    let mut waiting = Vec::new();
    while let Some(row) = rows.next()? {
        let label: String = row.get(1)?;
        waiting.push(Waiting {
            id: row.get(0)?,
            app: APPS.into_iter().find(|app| app.label() == label),
            response: row.get(2)?,
            start: row.get(3)?,
            elapsed: row.get(4)?,
            session: row.get(5)?,
            input: row.get(6)?,
            output: row.get(7)?,
            signature: row.get(8)?,
        });
    }
    Ok(waiting)
}

/// Sets when each flow is due again, and leaves out those that another process took meanwhile.
fn put_off(db: &Connection, waiting: Vec<Waiting>) -> Result<Vec<Waiting>> {
    let tx = db.unchecked_transaction()?;
    let mut statement =
        tx.prepare("UPDATE measurements SET due=?1+?2 WHERE flow=?3 AND due<=?1")?;
    let mut taken = Vec::with_capacity(waiting.len());
    for flow in waiting {
        let now = now();
        let retry = if now - flow.start < 60_000 {
            1_500
        } else {
            300_000
        };
        if statement.execute([now, retry, flow.id])? > 0 {
            taken.push(flow);
        }
    }
    drop(statement);
    tx.commit()?;
    Ok(taken)
}

fn candidates(snapshot: &Snapshot, waiting: &[Waiting]) -> Result<Vec<Vec<Candidate>>> {
    let ranges: Vec<_> = waiting.iter().map(Waiting::range).collect();
    let mut found: Vec<Vec<Candidate>> = waiting.iter().map(|_| Vec::new()).collect();
    snapshot.each_fact(&stretches(ranges.clone()), |events, fact| {
        if fact.kind != Kind::Usage {
            return Ok(());
        }
        for ((flow, [start, end]), found) in waiting.iter().zip(&ranges).zip(&mut found) {
            if (*start..*end).contains(&fact.time) && flow.fits(snapshot, events, fact)? {
                let project = snapshot.profile(fact.own)?.project;
                found.push(Candidate {
                    key: fact.key,
                    session: events.session.thread.clone(),
                    project: snapshot.name(project)?.to_string(),
                });
            }
        }
        Ok(())
    })?;
    Ok(found)
}

fn stretches(mut ranges: Vec<[i64; 2]>) -> Vec<[i64; 2]> {
    ranges.sort_unstable();
    ranges.dedup_by(|next, last| {
        let joined = next[0] <= last[1];
        if joined {
            last[1] = last[1].max(next[1]);
        }
        joined
    });
    ranges
}

/// agy omits provider IDs, so its unique match of reply, usage and time is always labelled as
/// inferred.
fn link(db: &Connection, flow: &Waiting, mut candidates: Vec<Candidate>) -> Result<()> {
    let mut label = "Response ID";
    if flow.app == Some(App::Agy) {
        label = "Inferred · reply, tokens and time";
        let mut matched = Vec::new();
        for candidate in candidates {
            if is_only_flow(db, flow, candidate.key)? {
                matched.push(candidate);
            }
        }
        candidates = matched;
    }
    if let [candidate] = candidates.as_slice() {
        db.execute(
            "UPDATE flows SET key=?,session=?,project=?,link=? WHERE id=?",
            params![
                candidate.key as i64,
                candidate.session,
                candidate.project,
                label,
                flow.id
            ],
        )?;
    }
    Ok(())
}

/// Whether the reply in the transcript is the one that this flow carried, and no other flow could
/// have carried it.
fn is_only_flow(db: &Connection, flow: &Waiting, key: u64) -> Result<bool> {
    let [start, end] = flow.range();
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM hints WHERE uid=?1 AND signature=?2) AND NOT EXISTS(
         SELECT 1 FROM flows JOIN measurements ON flow=id WHERE app='agy' AND id!=?3 AND
         (key=?4 OR (ts>=?5 AND ts<?6 AND signature=?2 AND input=?7 AND output=?8)))",
        params![
            ids::key_text(key),
            flow.signature,
            flow.id,
            key as i64,
            start,
            end,
            flow.input,
            flow.output
        ],
        |r| r.get(0),
    )?)
}
