//! The library and the usage of every computer. Nothing here schedules or repeats a job.
use super::{
    records::{self, Expired, Key, Measure, Want, field, hex},
    *,
};
use crate::history::facts::{Change, Fields, Kind};
use std::collections::HashMap;

/// How far an evaluation got. When two books hold the same run (e.g., after
/// copying a folder), the further one counts.
fn progress(change: &Change) -> Result<(u32, i64, i64)> {
    if change.kind == Kind::Evaluation && change.format == 2 {
        let usage: Vec<Expired> = serde_json::from_slice(change.body.as_deref().unwrap_or(b"[]"))?;
        return Ok((
            2,
            usage.iter().map(|(_, _, requests, ..)| requests).sum(),
            0,
        ));
    }
    if change.kind != Kind::Evaluation || change.format != 1 {
        return Ok((change.format, 0, 0));
    }
    let fields = Fields::decode(change.body.as_deref().unwrap_or_default())?;
    let number = |tag| records::number(&fields, tag).map(|n| n.unwrap_or(0));
    Ok((1, number(field::COUNT)?, number(field::FINISHED)?))
}

struct Item {
    book: i64,
    uid: Key,
    key: Key,
    change: Change,
}

fn once(folder: &Folder, selected: impl Fn(i64, &Key) -> bool) -> Result<Vec<Item>> {
    // First what is saved here, because the history gets it before it is removed there.
    let here = folder.local_db(false)?;
    let Some(history) = folder.snapshot()? else {
        return Ok(Vec::new());
    };
    let mut best = HashMap::<(Kind, Key), ((u32, i64, i64), Item)>::new();
    // The smaller book comes first, and keeps a draw.
    for (book, uid, change) in records::all(&history.db, here.as_ref(), "b.role IN(1,2,4)")? {
        if !selected(book, &uid) {
            continue;
        }
        let key: Key = change.key.as_slice().try_into()?;
        let progress = progress(&change)?;
        let item = Item {
            book,
            uid,
            key,
            change,
        };
        match best.entry((item.change.kind, key)) {
            std::collections::hash_map::Entry::Occupied(mut held) => {
                if progress > held.get().0 {
                    held.insert((progress, item));
                }
            }
            std::collections::hash_map::Entry::Vacant(free) => {
                free.insert((progress, item));
            }
        }
    }
    let mut all: Vec<_> = best.into_values().map(|(_, item)| item).collect();
    all.sort_by_key(|item| (item.uid, item.key));
    Ok(all)
}

pub(crate) fn usage(
    paths: &Paths,
    start: i64,
    end: i64,
    model: &str,
    computer: &str,
) -> Result<Option<Value>> {
    let db = crate::history::memory()?;
    db.execute_batch(USAGE_SUMS)?;
    db.execute_batch("CREATE TABLE samples(ts,tokens,sent,received,usd); BEGIN")?;
    let selected = |book, uid: &Key| {
        computer.is_empty() || computer == "here" && book == 1 || hex(uid) == computer
    };
    for item in once(&Folder::new(&paths.state)?, selected)? {
        let body = item.change.body.unwrap_or_default();
        match (item.change.kind, item.change.format) {
            (Kind::Reference, _) => (),
            (_, 1) => {
                let fields = Fields::decode(&body)?;
                let name = records::text(&fields, field::MODEL)?.unwrap_or_default();
                if records::number(&fields, field::PAID)? != Some(1)
                    || !model.is_empty() && name != model
                {
                    continue;
                }
                let measures: Option<Vec<Measure>> = records::parsed(&fields, field::MEASURES)?;
                for m in measures.unwrap_or_default() {
                    db.prepare_cached("INSERT INTO samples VALUES(?,?,?,?,?)")?
                        .execute(params![m.ts, m.tokens, m.sent, m.received, m.usd])?;
                }
            }
            (_, 2) => {
                for row in serde_json::from_slice::<Vec<Expired>>(&body)? {
                    db.prepare_cached("INSERT INTO usage_sums VALUES(?,?,?,?,?,?,?,?,?,?) ON CONFLICT DO UPDATE SET requests=requests+excluded.requests,tokens=tokens+excluded.tokens,sent=sent+excluded.sent,received=received+excluded.received,usd=usd+excluded.usd,missing=missing+excluded.missing,unpriced=unpriced+excluded.unpriced,wire_missing=wire_missing+excluded.wire_missing")?
                        .execute(row)?;
                }
            }
            _ => bail!("Update required to read evaluation usage"),
        }
    }
    db.execute_batch("COMMIT; PRAGMA query_only=ON")?;
    let sql = format!(
        "WITH used AS (SELECT tokens,sent,received,usd FROM samples WHERE ts>=?1 AND ts<?2),
         totals(requests,tokens,sent,received,usd,missing,unpriced,wire_missing) AS (
           SELECT {TOTALS} FROM used UNION ALL
           SELECT requests,tokens,sent,received,usd,missing,unpriced,wire_missing
             FROM usage_sums WHERE {} AND (?3='' OR model=?3))
         SELECT sum(requests),sum(tokens),sum(sent),sum(received),
           CASE WHEN sum(unpriced)<sum(requests) THEN sum(usd) END,
           sum(missing),sum(unpriced),sum(wire_missing) FROM totals",
        slots_within()
    );
    let used = db.query_row(&sql, params![start, end, model], |r| {
        let number = |column| r.get::<_, i64>(column);
        Ok(
            json!({"requests":number(0)?,"tokens":number(1)?,"sent":number(2)?,"received":number(3)?,
            "cost":r.get::<_, Option<f64>>(4)?,"missing":number(5)?,"unpriced":number(6)?,
            "wireMissing":number(7)?}),
        )
    })?;
    Ok((used["requests"] != 0).then_some(used))
}

struct Owners<'a> {
    history: &'a Connection,
    peers: Vec<crate::history::local::Peer>,
}
impl<'a> Owners<'a> {
    fn new(folder: &Folder, history: &'a Connection) -> Result<Self> {
        let here = folder.local_snapshot()?;
        let peers = here.map(|here| here.peers()).transpose()?;
        Ok(Self {
            history,
            peers: peers.unwrap_or_default(),
        })
    }
    fn name(&self, uid: &Key) -> Result<String> {
        let peer = self.peers.iter().find(|peer| peer.book == *uid);
        crate::history::local::computer_name(self.history, *uid, peer, false)
    }
    /// Marks a run of another computer. Its number here is negative, so that nothing takes it for one
    /// that a job or the scheduler knows.
    fn mark(&self, run: &mut Value, uid: &Key, key: &Key) -> Result<()> {
        let peer = self.peers.iter().find(|peer| peer.book == *uid);
        run["id"] = json!(-1 - (u128::from_be_bytes(*key) & ((1 << 52) - 1)) as i64);
        run["sharedId"] = json!(hex(key));
        run["origin"] = json!({"id":hex(uid),"name":self.name(uid)?,"here":false});
        run["asOf"] = json!(peer.and_then(|peer| peer.received));
        run["job"] = json!(0);
        run["parent"] = json!(0);
        Ok(())
    }
}

pub(super) fn list(paths: &Paths, q: &Value) -> Result<Value> {
    let folder = Folder::new(&paths.state)?;
    let ledger = records::load(paths, Want::All)?;
    let offset = q["offset"].as_i64().unwrap_or_default().max(0);
    ensure!(offset <= 1_000_000, "Invalid evaluation page");
    let mut local = if q.is_null() { json!({}) } else { q.clone() };
    local["offset"] = json!(0);
    let items = once(&folder, |_, _| true)?;
    // A copy of this folder can have taken a round further than this computer.
    let elsewhere = items.iter().filter(|item| item.book != 1);
    let elsewhere = elsewhere.filter(|item| item.change.kind == Kind::Evaluation);
    let elsewhere: Vec<_> = elsewhere.collect();
    let further = records::numbers_of(&ledger, elsewhere.iter().map(|item| &item.key))?;
    let limit = offset + 100 + i64::try_from(further.len())?;
    let mut result = library::list(&ledger, &local, limit)?;
    let mut runs = result["runs"].take();
    let rows = runs.as_array_mut().context("Missing runs")?;
    rows.retain(|row| row["id"].as_i64().is_none_or(|id| !further.contains(&id)));

    let history = folder.snapshot()?.context("History is unavailable")?;
    let owners = Owners::new(&folder, &history.db)?;
    let start = q["start"].as_i64().unwrap_or_default();
    let end = q["end"].as_i64().unwrap_or(i64::MAX);
    let search = q["search"].as_str().unwrap_or("").to_lowercase();
    for item in elsewhere.iter().filter(|item| item.change.format == 1) {
        let fields = Fields::decode(item.change.body.as_deref().unwrap_or_default())?;
        let Some(mut run) = records::parsed::<Value>(&fields, field::SUMMARY)? else {
            continue;
        };
        let Some(at) = run["started"].as_i64() else {
            continue;
        };
        let found = search.is_empty()
            || ["entry", "provider", "model"].iter().any(|field| {
                let text = run["config"][*field].as_str();
                text.is_some_and(|text| text.to_lowercase().contains(&search))
            });
        if found && (start..end).contains(&at) {
            owners.mark(&mut run, &item.uid, &item.key)?;
            rows.push(run);
        }
    }
    rows.sort_by_key(|row| std::cmp::Reverse((row["started"].as_i64(), row["id"].as_i64())));
    let page = std::mem::take(rows).into_iter();
    result["runs"] = page.skip(offset as usize).take(100).collect();

    let mut shared = Vec::new();
    let mut last = None;
    for item in items.iter().filter(|item| item.book != 1) {
        if last.replace(item.book) == Some(item.book) {
            continue;
        }
        let theirs = records::shared(&history.db, item.book)?;
        let origin = json!({"id":hex(&item.uid),"name":owners.name(&item.uid)?,"here":false});
        for mut reference in library::baselines(&theirs)? {
            reference["origin"] = origin.clone();
            shared.push(reference);
        }
    }
    if !shared.is_empty() {
        result["sharedBaselines"] = json!(shared);
    }
    Ok(result)
}

/// One run of another computer with its scores and reports. Answers and mutations
/// belong to the computer that ran it.
pub(super) fn shared(paths: &Paths, q: &Value, export: bool) -> Result<Value> {
    let id = q["sharedId"].as_str().context("Select a record.")?;
    let folder = Folder::new(&paths.state)?;
    let item = once(&folder, |_, _| true)?;
    let item = item.into_iter().find(|item| {
        hex(&item.key) == id && item.change.kind == Kind::Evaluation && item.change.format == 1
    });
    let item = item.context("Run not found.")?;
    let history = folder.snapshot()?.context("History is unavailable")?;
    let theirs = records::shared(&history.db, item.book)?;
    let number = records::numbers_of(&theirs, [&item.key])?.pop_first();
    let mut q = q.clone();
    q["id"] = json!(number.context("Run not found.")?);
    let mut detail = library::detail(&theirs, &q, export)?;
    if item.book != 1 {
        Owners::new(&folder, &history.db)?.mark(&mut detail["run"], &item.uid, &item.key)?;
    }
    Ok(detail)
}

